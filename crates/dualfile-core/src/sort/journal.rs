//! One durable intent per copy. Listing is read-only. Cleanup requires an inactive intent.
use super::{run::linux::open_directory, transfer::Stamp};
use crate::filekind::{Location, MountTable};
use rustix::fs::{flock, openat, statat, unlinkat, AtFlags, FlockOperation, Mode, OFlags};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct InterruptedMove {
    #[serde(skip_deserializing, skip_serializing_if = "String::is_empty")]
    pub id: String,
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

#[derive(Serialize, Deserialize)]
struct Record {
    #[serde(flatten)]
    entry: InterruptedMove,
    // Legacy records can be discarded explicitly, but cannot prove a retry.
    #[serde(default)]
    source_stamp: Option<Stamp>,
    #[serde(default)]
    temporary_id: Option<TempId>,
}

/// Inode and birth time of the temporary file. An inode alone is reused at once on ext4; the
/// device number may change at every boot and does not count.
type TempId = (u64, i64, u32);
fn temp_id(file: impl rustix::fd::AsFd) -> Option<TempId> {
    use rustix::fs::{statx, StatxFlags};
    let flags = StatxFlags::INO | StatxFlags::BTIME;
    let meta = statx(file, "", AtFlags::EMPTY_PATH, flags).ok()?;
    StatxFlags::from_bits_retain(meta.stx_mask)
        .contains(flags)
        .then_some((meta.stx_ino, meta.stx_btime.tv_sec, meta.stx_btime.tv_nsec))
}

fn ids() -> impl Iterator<Item = String> {
    directory()
        .and_then(fs::read_dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name();
            Some(name.to_str()?.strip_suffix(".json")?.to_owned())
        })
}

pub fn interrupted_moves() -> Vec<InterruptedMove> {
    let mounts = MountTable::current();
    ids()
        .filter_map(|id| {
            let (_, record) = Intent::load(&id).ok()?;
            let mut entry = record.entry;
            entry.id = id;
            entry.both = [&entry.source, &entry.target].iter().all(|p| {
                mounts
                    .as_ref()
                    .is_some_and(|table| table.location(p) == Location::Local)
                    && crate::scan_fs::metadata(p).is_ok()
            });
            Some(entry)
        })
        .collect()
}

fn private_directory(directory: &File) -> io::Result<()> {
    let meta = directory.metadata()?;
    if !meta.is_dir()
        || meta.uid() != rustix::process::geteuid().as_raw()
        || meta.mode() & 0o077 != 0
    {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(())
}

/// Drops the entry. A temporary file that cannot be proven to be ours stays; its path is returned.
pub fn discard_interrupted_move(id: &str) -> io::Result<Option<PathBuf>> {
    let (intent, record) = Intent::load(id)?;
    let entry = &record.entry;
    let parent = entry.target.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let mounts = MountTable::current().ok_or(io::ErrorKind::PermissionDenied)?;
    if mounts.location(parent) != Location::Local {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let dir = File::from(open_directory(parent).map_err(|_| io::ErrorKind::PermissionDenied)?);
    intent.cleanup(&record, &dir, true)
}

pub(super) fn complete_retries(source: &Path, target: &Path, stamp: Stamp, dir: &File) {
    for id in ids() {
        let Ok((intent, record)) = Intent::load(&id) else {
            continue;
        };
        if record.entry.source == source
            && record.entry.target == target
            && record.source_stamp == Some(stamp)
        {
            // A cleanup failure must leave the record available for manual recovery.
            let _ = intent.cleanup(&record, dir, false);
        }
    }
}

// Pin each component and sync new directory entries before relying on them.
fn open_state(dir: &Path) -> io::Result<File> {
    use rustix::fs::{mkdirat, CWD};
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
    temp: String,
}
/// Name of a new temporary file; it carries the id of its entry.
pub(super) fn new_temp() -> io::Result<String> {
    let mut bytes = [0; 16];
    File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(format!("{TEMP_PREFIX}{:032x}", u128::from_le_bytes(bytes)))
}
const TEMP_PREFIX: &str = ".dualfile-part-";
impl Intent {
    /// `file` is the still empty temporary file `temp`, so the entry can identify it.
    pub fn begin(
        source: &Path,
        target: &Path,
        stamp: Stamp,
        temp: String,
        file: &File,
    ) -> io::Result<Self> {
        let id = temp
            .strip_prefix(TEMP_PREFIX)
            .ok_or(io::ErrorKind::InvalidInput)?;
        let temporary_id = temp_id(file);
        let dir = directory()?;
        let directory = open_state(&dir)?;
        private_directory(&directory)?;
        let name = format!("{id}.json");
        let record = Record {
            source_stamp: Some(stamp),
            temporary_id,
            entry: InterruptedMove {
                id: String::new(),
                both: false,
                source: source.into(),
                target: target.into(),
                temporary: target.with_file_name(&temp),
            },
        };
        let data = serde_json::to_vec(&record)?;
        let mut file = File::from(openat(
            &directory,
            name.as_str(),
            OFlags::CREATE | OFlags::EXCL | OFlags::WRONLY | OFlags::CLOEXEC,
            Mode::RUSR | Mode::WUSR,
        )?);
        flock(&file, FlockOperation::NonBlockingLockExclusive)?;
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
    fn load(id: &str) -> io::Result<(Self, Record)> {
        if id.len() != 32
            || !id
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let directory =
            File::from(open_directory(&directory()?).map_err(|_| io::ErrorKind::PermissionDenied)?);
        private_directory(&directory)?;
        let name = format!("{id}.json");
        let file = File::from(openat(
            &directory,
            name.as_str(),
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::empty(),
        )?);
        let meta = file.metadata()?;
        if !meta.is_file()
            || meta.uid() != rustix::process::geteuid().as_raw()
            || meta.nlink() != 1
            || meta.mode() & 0o077 != 0
            || meta.len() > 128 * 1024
        {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        flock(&file, FlockOperation::NonBlockingLockExclusive)?;
        let record = serde_json::from_reader((&file).take(128 * 1024))?;
        Ok((
            Self {
                directory,
                file,
                name,
                temp: format!("{TEMP_PREFIX}{id}"),
            },
            record,
        ))
    }

    fn cleanup(self, record: &Record, dir: &File, explicit: bool) -> io::Result<Option<PathBuf>> {
        let entry = &record.entry;
        let name = self.temp.as_str();
        if !entry.source.is_absolute()
            || !entry.target.is_absolute()
            || entry.target.file_name().is_none()
            || entry.temporary != entry.target.with_file_name(name)
            || [&entry.source, &entry.target]
                .iter()
                .any(|p| p.file_name() == Some(name.as_ref()))
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let kept = match openat(
            dir,
            name,
            OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        ) {
            Ok(file) => {
                let file = File::from(file);
                let meta = file.metadata()?;
                let ours = record.temporary_id.is_some()
                    && record.temporary_id == temp_id(&file)
                    && meta.uid() == rustix::process::geteuid().as_raw()
                    && meta.nlink() == 1
                    && (meta.is_symlink() || (meta.is_file() && meta.mode() & 0o7777 == 0o600));
                if ours {
                    unlinkat(dir, name, AtFlags::empty())?;
                    dir.sync_all()?;
                    None
                } else if explicit {
                    Some(entry.temporary.clone())
                } else {
                    return Err(io::ErrorKind::PermissionDenied.into());
                }
            }
            Err(rustix::io::Errno::NOENT) => None,
            Err(error) => return Err(error.into()),
        };
        self.finish()?;
        Ok(kept)
    }

    pub fn finish(self) -> io::Result<()> {
        let current = statat(
            &self.directory,
            self.name.as_str(),
            AtFlags::SYMLINK_NOFOLLOW,
        )?;
        let own = rustix::fs::fstat(&self.file)?;
        if own.st_dev != current.st_dev || own.st_ino != current.st_ino {
            return Err(io::ErrorKind::InvalidData.into());
        }
        unlinkat(&self.directory, self.name.as_str(), AtFlags::empty())?;
        self.directory.sync_all()
    }
}
