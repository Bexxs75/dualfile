//! One durable intent per copy. Recovery is deliberately read-only.
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct InterruptedMove {
    #[serde(default)]
    both: bool,
    source: PathBuf,
    target: PathBuf,
    temporary: PathBuf,
}

#[cfg(test)]
thread_local! {pub(super) static TEST_STATE: std::cell::RefCell<Option<PathBuf>> = const {std::cell::RefCell::new(None)};}

fn directory() -> io::Result<PathBuf> {
    #[cfg(test)]
    if let Some(path) = TEST_STATE.with_borrow(Clone::clone) {
        return Ok(path);
    }
    let base = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .map(|p| p.join(".local/state"))
        })
        .ok_or(io::ErrorKind::NotFound)?;
    Ok(base.join("dualfile/moves"))
}

pub fn interrupted_moves() -> Vec<InterruptedMove> {
    let Ok(dir) = directory().and_then(fs::read_dir) else {
        return vec![];
    };
    let mounts = crate::filekind::MountTable::current();
    dir.flatten()
        .filter(|e| e.path().extension().is_some_and(|ext| ext == "json"))
        .filter_map(|e| {
            serde_json::from_reader(crate::scan_fs::open_file(&e.path()).ok()?.take(128 * 1024))
                .ok()
        })
        .map(|mut entry: InterruptedMove| {
            entry.both = [&entry.source, &entry.target].iter().all(|p| {
                mounts
                    .as_ref()
                    .is_some_and(|table| table.location(p) == crate::filekind::Location::Local)
                    && crate::scan_fs::metadata(p).is_ok()
            });
            entry
        })
        .collect()
}

// Pin each component and sync new directory entries before relying on them.
fn open_state(dir: &Path) -> io::Result<File> {
    use rustix::fs::{mkdirat, openat, Mode, OFlags, CWD};
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::DIRECTORY | OFlags::CLOEXEC;
    let mut fd = File::from(openat(CWD, "/", flags, Mode::empty())?);
    for part in dir.components() {
        let name = match part {
            std::path::Component::RootDir => continue,
            std::path::Component::Normal(name) => name,
            _ => return Err(io::ErrorKind::InvalidInput.into()),
        };
        let next = match openat(&fd, name, flags, Mode::empty()) {
            Ok(next) => next,
            Err(rustix::io::Errno::NOENT) => {
                match mkdirat(&fd, name, Mode::RWXU) {
                    Ok(()) | Err(rustix::io::Errno::EXIST) => (),
                    Err(error) => return Err(error.into()),
                }
                fd.sync_all()?;
                openat(&fd, name, flags, Mode::empty())?
            }
            Err(error) => return Err(error.into()),
        };
        fd = File::from(next);
    }
    Ok(fd)
}

pub(super) struct Intent {
    directory: File,
    file: File,
    name: String,
    pub temp: String,
}
impl Intent {
    pub fn begin(source: &Path, target: &Path) -> io::Result<Self> {
        let dir = directory()?;
        let directory = open_state(&dir)?;
        let meta = directory.metadata()?;
        if !meta.is_dir()
            || meta.uid() != rustix::process::geteuid().as_raw()
            || meta.mode() & 0o077 != 0
        {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let mut bytes = [0; 16];
        File::open("/dev/urandom")?.read_exact(&mut bytes)?;
        let id = format!("{:032x}", u128::from_le_bytes(bytes));
        let name = format!("{id}.json");
        let temp = format!(".dualfile-part-{id}");
        let record = InterruptedMove {
            both: false,
            source: source.into(),
            target: target.into(),
            temporary: target.with_file_name(&temp),
        };
        let data = serde_json::to_vec(&record)?;
        use rustix::fs::{openat, Mode, OFlags};
        let mut file = File::from(openat(
            &directory,
            name.as_str(),
            OFlags::CREATE | OFlags::EXCL | OFlags::WRONLY | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
        )?);
        file.write_all(&data)?;
        file.sync_all()?;
        directory.sync_all()?;
        Ok(Self {
            directory,
            file,
            name,
            temp,
        })
    }
    pub fn finish(self) {
        use rustix::fs::{fstat, statat, unlinkat, AtFlags};
        let Ok(current) = statat(
            &self.directory,
            self.name.as_str(),
            AtFlags::SYMLINK_NOFOLLOW,
        ) else {
            return;
        };
        if fstat(&self.file)
            .is_ok_and(|own| own.st_dev == current.st_dev && own.st_ino == current.st_ino)
            && unlinkat(&self.directory, self.name.as_str(), AtFlags::empty()).is_ok()
        {
            let _ = self.directory.sync_all();
        }
    }
}
