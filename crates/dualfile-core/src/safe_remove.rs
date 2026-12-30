//! Removes the source of a move only while source and copy still are what the copy saw.
//! Too little proof keeps the source. Nothing is renamed on the way: a crash must never leave
//! the only current version under a hidden name.
use crate::error::{from_io, Error, Result};
use crate::ops::JobHandle;
use crate::vfs::{EntryKind, Scheme, VPath, Vfs};
use rustix::fd::{AsFd, BorrowedFd, OwnedFd};
use rustix::fs::{self as sys, AtFlags, FileType, Mode, OFlags, CWD};
use std::ffi::OsString;
use std::fs::File;
use std::io::Read;
use std::os::unix::ffi::OsStringExt;
use std::path::Path;
use std::time::SystemTime;

#[cfg(test)]
type Hook = std::rc::Rc<dyn Fn(&VPath)>;
#[cfg(test)]
#[derive(Clone, Default)]
pub(crate) struct Hooks {
    /// Runs immediately before the last check of an entry.
    pub before_check: Option<Hook>,
    /// Runs with the target when its content is published, before its attributes are set.
    pub published: Option<Hook>,
    /// Runs with the source of a file before its first byte is read.
    pub reading: Option<Hook>,
    pub unreliable: bool,
    /// `statx` names no mount, as on an old kernel or behind a filter.
    pub no_mount_id: bool,
    pub sync_fails: bool,
    /// A side answers from its own cache, so a new name may stay unseen (as on FUSE).
    pub cached_view: bool,
    /// Carried over instead of the mode of the source, which a test cannot make unreadable
    /// for its own user and still read.
    pub mode: Option<u32>,
}
#[cfg(test)]
thread_local! {pub(crate) static HOOKS: std::cell::RefCell<Hooks> = Default::default();}

/// Identity and state of a local file, read through its handle where possible.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Id {
    dev: u64,
    ino: u64,
    kind: EntryKind,
    size: u64,
    modified: (i64, i64),
    changed: (i64, i64),
    links: u64,
    mode: u32,
}
impl Id {
    #[allow(clippy::unnecessary_cast)] // The field types differ between x86-64 and arm64.
    fn new(stat: &sys::Stat) -> Self {
        Self {
            dev: stat.st_dev as u64,
            ino: stat.st_ino as u64,
            kind: match FileType::from_raw_mode(stat.st_mode as _) {
                FileType::Directory => EntryKind::Dir,
                FileType::Symlink => EntryKind::Symlink,
                _ => EntryKind::File,
            },
            size: stat.st_size as u64,
            modified: (stat.st_mtime as i64, stat.st_mtime_nsec as i64),
            changed: (stat.st_ctime as i64, stat.st_ctime_nsec as i64),
            links: stat.st_nlink as u64,
            mode: stat.st_mode as u32 & 0o7777,
        }
    }
    pub(crate) fn of(handle: impl AsFd) -> Option<Self> {
        sys::fstat(handle).ok().map(|stat| Self::new(&stat))
    }
    /// The same content as before a chmod or a rename, which only change the ctime.
    pub(crate) fn same_content(&self, other: &Self) -> bool {
        (self.dev, self.ino, self.size, self.modified)
            == (other.dev, other.ino, other.size, other.modified)
    }
    /// Timestamps advance in kernel ticks (up to 10 ms). A file changed just before it was read
    /// can change again without a new ctime, so its content has to be compared.
    pub(crate) fn settled(&self) -> bool {
        let changed = std::time::Duration::new(
            self.changed.0.try_into().unwrap_or(0),
            self.changed.1.try_into().unwrap_or(0),
        );
        (SystemTime::UNIX_EPOCH + changed + std::time::Duration::from_millis(20))
            < SystemTime::now()
    }
    /// Whether the clock that stamps files has moved past the last change of this one, so that
    /// every later change shows in the ctime. `wait`: give it the few milliseconds it may take.
    pub(crate) fn past_its_tick(&self, wait: bool) -> bool {
        use rustix::time::{clock_gettime, ClockId};
        let start = std::time::Instant::now();
        loop {
            let now = clock_gettime(ClockId::RealtimeCoarse);
            if (now.tv_sec, now.tv_nsec) > self.changed {
                return true;
            }
            if !wait || start.elapsed() > std::time::Duration::from_millis(50) {
                return false;
            }
            std::thread::sleep(std::time::Duration::from_micros(250));
        }
    }
    /// Whether the owner may open the file for reading.
    pub(crate) fn owner_reads(&self) -> bool {
        self.mode & 0o400 != 0
    }
    pub(crate) fn inode(&self) -> (u64, u64) {
        (self.dev, self.ino)
    }
    pub(crate) fn size(&self) -> u64 {
        self.size
    }
    fn same_inode(&self, other: &Self) -> bool {
        (self.dev, self.ino) == (other.dev, other.ino)
    }
}

/// Reads an open file from its start without moving its position.
pub(crate) struct FromStart<'a>(&'a File, u64);
impl<'a> FromStart<'a> {
    pub(crate) fn new(file: &'a File) -> Self {
        Self(file, 0)
    }
}
impl Read for FromStart<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = std::os::unix::fs::FileExt::read_at(self.0, buf, self.1)?;
        self.1 += n as u64;
        Ok(n)
    }
}

/// One side of a finished copy.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Seen {
    Local(Id),
    Link(Id, OsString),
    Remote {
        kind: EntryKind,
        size: u64,
        modified: Option<SystemTime>,
        link: Option<String>,
    },
    /// A server file with a revision that a conditional delete can name.
    Revision(String),
}

impl Seen {
    pub(crate) fn is_dir(&self) -> bool {
        matches!(
            self,
            Self::Local(Id {
                kind: EntryKind::Dir,
                ..
            }) | Self::Remote {
                kind: EntryKind::Dir,
                ..
            }
        )
    }
    pub(crate) fn mode(&self) -> Option<u32> {
        match self {
            Self::Local(id) => Some(id.mode),
            _ => None,
        }
    }
    pub(crate) fn link_text(&self) -> Option<&std::ffi::OsStr> {
        match self {
            Self::Link(_, target) => Some(target),
            Self::Remote { link, .. } => link.as_deref().map(std::ffi::OsStr::new),
            Self::Local(_) | Self::Revision(_) => None,
        }
    }
}

/// What a copy read and wrote. Exists only if both sides stayed unchanged meanwhile.
#[derive(Clone, Debug)]
pub struct Proof {
    pub(crate) source: Seen,
    pub(crate) target: Seen,
    /// Whether the ctime of the source would reveal any later change.
    pub(crate) settled: bool,
    /// Size and time do not tie the target to this copy, so its content has to be compared.
    pub(crate) unproven: bool,
    pub(crate) target_path: VPath,
}

/// Whether inode and ctime reliably reveal every change. Elsewhere (FAT, FUSE, network mounts,
/// unknown) only the content counts.
fn reliable(dir: BorrowedFd<'_>) -> bool {
    #[cfg(test)]
    if HOOKS.with_borrow(|hooks| hooks.unreliable) {
        return false;
    }
    const EXT: u64 = 0xEF53;
    const XFS: u64 = 0x5846_5342;
    const BTRFS: u64 = 0x9123_683E;
    const F2FS: u64 = 0xF2F5_2010;
    const ZFS: u64 = 0x2FC1_2FC1;
    const TMPFS: u64 = 0x0102_1994;
    const NFS: u64 = 0x6969;
    sys::fstatfs(dir).is_ok_and(|fs| {
        // The type is a 32-bit magic number, sign-extended on some targets.
        matches!(
            fs.f_type as u64 & 0xFFFF_FFFF,
            EXT | XFS | BTRFS | F2FS | ZFS | TMPFS | NFS
        )
    })
}

fn io<'a>(op: &'static str, path: &'a VPath) -> impl Fn(rustix::io::Errno) -> Error + 'a {
    move |error| from_io(op, path.path(), error.into())
}

pub(crate) fn look_at(dir: BorrowedFd<'_>, name: &Path, shown: &VPath) -> Result<Seen> {
    let id = sys::statat(dir, name, AtFlags::SYMLINK_NOFOLLOW)
        .map(|stat| Id::new(&stat))
        .map_err(io("Datei-Information lesen", shown))?;
    if id.kind != EntryKind::Symlink {
        return Ok(Seen::Local(id));
    }
    let target = sys::readlinkat(dir, name, Vec::new()).map_err(io("Linkziel lesen", shown))?;
    Ok(Seen::Link(id, OsString::from_vec(target.into_bytes())))
}

pub(crate) fn look(vfs: &dyn Vfs, path: &VPath) -> Result<Seen> {
    if vfs.is_local() {
        return look_at(CWD, path.path(), path);
    }
    let entry = vfs.stat_fresh(path)?;
    Ok(Seen::Remote {
        kind: entry.kind,
        // Removing children changes these on a folder.
        size: if entry.kind == EntryKind::File {
            entry.size
        } else {
            0
        },
        modified: entry.modified.filter(|_| entry.kind == EntryKind::File),
        link: match entry.kind {
            EntryKind::Symlink => Some(vfs.read_link(path)?),
            _ => None,
        },
    })
}

/// SFTP and many SMB servers keep whole seconds only.
pub(crate) fn whole_seconds(time: SystemTime) -> Option<SystemTime> {
    let since = time.duration_since(SystemTime::UNIX_EPOCH).ok()?;
    Some(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(since.as_secs()))
}

/// Like `look`, for a file whose removal the server itself can make conditional.
pub(crate) fn look_source(vfs: &dyn Vfs, path: &VPath) -> Result<Seen> {
    match vfs.revision(path)? {
        Some(revision) => Ok(Seen::Revision(revision)),
        None => look(vfs, path),
    }
}

enum Match {
    Yes,
    /// Metadata cannot tell; both files have to be read.
    Compare,
    No,
}
fn compare(was: &Seen, now: &Seen, reliable: bool, settled: bool) -> Match {
    let yes = |same| if same { Match::Yes } else { Match::No };
    match (was, now) {
        (Seen::Local(was), Seen::Local(now)) if was.kind == now.kind => {
            if was.kind == EntryKind::Dir {
                // `rmdir` itself refuses a folder with content.
                yes(!reliable || was.same_inode(now))
            } else if was.size != now.size || (reliable && !was.same_content(now)) {
                Match::No
            } else if !reliable || !settled || was.links != 1 || now.links != 1 {
                // Removing one hard link changes the ctime of the others.
                Match::Compare
            } else {
                yes(was.changed == now.changed)
            }
        }
        (Seen::Link(was_id, was), Seen::Link(now_id, now)) => {
            yes(was == now && (!reliable || was_id.same_inode(now_id)))
        }
        (Seen::Remote { .. }, Seen::Remote { .. }) | (Seen::Revision(_), Seen::Revision(_)) => {
            yes(was == now)
        }
        _ => Match::No,
    }
}

/// Opens the folder that holds `path`, below the source's own parent without following links.
fn open_parent(root: BorrowedFd<'_>, base: &Path, path: &VPath) -> Result<OwnedFd> {
    let flags = OFlags::PATH | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let relative = path
        .path()
        .parent()
        .and_then(|parent| parent.strip_prefix(base).ok())
        .ok_or_else(|| Error::SourceRetained(path.path().into()))?;
    let mut dir = sys::openat(root, ".", flags, Mode::empty())
        .map_err(io("Quellordner sicher öffnen", path))?;
    for name in relative {
        dir = sys::openat(&dir, name, flags, Mode::empty())
            .map_err(io("Quellordner sicher öffnen", path))?;
    }
    Ok(dir)
}

pub(crate) fn same_bytes(
    a: &mut dyn Read,
    b: &mut dyn Read,
    path: &VPath,
    job: &JobHandle,
) -> Result<bool> {
    let fail = |error| from_io("Datei vergleichen", path.path(), error);
    let (mut left, mut right) = (vec![0; 1 << 18], vec![0; 1 << 18]);
    loop {
        if job.checkpoint() {
            return Err(Error::Cancelled);
        }
        let n = a.read(&mut left).map_err(fail)?;
        if n == 0 {
            return Ok(b.read(&mut right[..1]).map_err(fail)? == 0);
        }
        match b.read_exact(&mut right[..n]) {
            Ok(()) if left[..n] == right[..n] => {}
            Ok(()) => return Ok(false),
            Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(false),
            Err(error) => return Err(fail(error)),
        }
    }
}

fn open_file(dir: BorrowedFd<'_>, name: &Path, shown: &VPath) -> Result<File> {
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    sys::openat(dir, name, flags, Mode::empty())
        .map(File::from)
        .map_err(io("Datei öffnen", shown))
}

struct Sides<'a> {
    sv: &'a dyn Vfs,
    dv: &'a dyn Vfs,
    /// The parent of the moved item and its path; local sources only.
    root: Option<(OwnedFd, &'a Path)>,
}

impl Sides<'_> {
    fn check_target(&self, proof: &Proof) -> Result<Match> {
        let path = &proof.target_path;
        let now = look(self.dv, path)?;
        let trusted = self.dv.is_local()
            && path.path().parent().is_some_and(|parent| {
                sys::open(
                    parent,
                    OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC,
                    Mode::empty(),
                )
                .is_ok_and(|dir| reliable(dir.as_fd()))
            });
        // The copy read the target only after the tick of its own last change had passed.
        Ok(match compare(&proof.target, &now, trusted, true) {
            Match::Yes if proof.unproven => Match::Compare,
            matched => matched,
        })
    }

    /// Checks one entry (`remove`: reads the files if metadata cannot tell, then deletes).
    fn entry(
        &self,
        path: &VPath,
        proof: Option<&Proof>,
        remove: bool,
        job: &JobHandle,
    ) -> Result<()> {
        let retained = || Error::SourceRetained(path.path().into());
        let proof = proof.ok_or_else(retained)?;
        let target = self.check_target(proof)?;
        let Some((root, base)) = &self.root else {
            let look_again = || match &proof.source {
                Seen::Revision(_) => look_source(self.sv, path),
                _ => look(self.sv, path),
            };
            let source = compare(&proof.source, &look_again()?, false, true);
            let mut same = !matches!((&source, &target), (Match::No, _) | (_, Match::No));
            if remove && same && matches!(target, Match::Compare) {
                same = self.same_files(proof, &mut *self.sv.open_read(path)?, path, job)?
                    && look_again()? == proof.source;
            }
            if !same {
                return Err(retained());
            }
            return match &proof.source {
                _ if !remove => Ok(()),
                Seen::Revision(revision) => self.sv.remove_unchanged(path, revision),
                // Without a condition WebDAV would delete whatever is there now.
                _ if path.scheme() == Scheme::Webdav => Err(retained()),
                _ => self.sv.remove_permanent(path),
            };
        };
        let name = Path::new(path.path().file_name().ok_or_else(retained)?);
        let dir = open_parent(root.as_fd(), base, path)?;
        let source = look_at(dir.as_fd(), name, path)?;
        let matched = compare(&proof.source, &source, reliable(dir.as_fd()), proof.settled);
        match (&matched, &target) {
            (Match::No, _) | (_, Match::No) => return Err(retained()),
            (Match::Compare, _) | (_, Match::Compare) if remove => {
                let mut file = open_file(dir.as_fd(), name, path)?;
                if !self.same_files(proof, &mut file, path, job)?
                    || look_at(dir.as_fd(), name, path)? != source
                {
                    return Err(retained());
                }
            }
            _ => {}
        }
        if !remove {
            return Ok(());
        }
        let flags = match source {
            Seen::Local(id) if id.kind == EntryKind::Dir => AtFlags::REMOVEDIR,
            _ => AtFlags::empty(),
        };
        sys::unlinkat(&dir, name, flags).map_err(|error| match error {
            rustix::io::Errno::NOTEMPTY | rustix::io::Errno::EXIST => {
                Error::DirectoryNotEmpty(path.path().into())
            }
            error => from_io("Datei löschen", path.path(), error.into()),
        })
    }

    /// Reads source and target completely; the target must not change meanwhile.
    fn same_files(
        &self,
        proof: &Proof,
        source: &mut dyn Read,
        path: &VPath,
        job: &JobHandle,
    ) -> Result<bool> {
        let target = &proof.target_path;
        let state = || Ok::<_, Error>((look(self.dv, target)?, self.dv.change_tag(target)?));
        let before = state()?;
        let mut reader: Box<dyn Read> = if self.dv.is_local() {
            Box::new(open_file(CWD, target.path(), target)?)
        } else {
            self.dv.open_read(target)?
        };
        Ok(same_bytes(source, &mut *reader, path, job)? && state()? == before)
    }
}

/// Makes the names of the copies durable before their only other version goes away.
fn sync_targets<'a>(targets: impl Iterator<Item = &'a VPath>) -> bool {
    let parents: std::collections::HashSet<_> =
        targets.filter_map(|path| path.path().parent()).collect();
    parents.into_iter().all(|parent| {
        #[cfg(test)]
        if HOOKS.with_borrow(|hooks| hooks.sync_fails) {
            return false;
        }
        File::open(parent).is_ok_and(|dir| dir.sync_all().is_ok() || sys::syncfs(&dir).is_ok())
    })
}

/// Removal of the sources of one moved item: all proofs are checked once, then each entry
/// again immediately before it goes.
pub(crate) struct Removal<'a>(Sides<'a>);

impl<'a> Removal<'a> {
    /// `root` is the moved item itself; links above it are legitimate and followed.
    pub(crate) fn prepare(
        sv: &'a dyn Vfs,
        dv: &'a dyn Vfs,
        root: &'a VPath,
        items: &[(&VPath, Option<&Proof>)],
        job: &JobHandle,
    ) -> std::result::Result<Self, (VPath, Error)> {
        let fail = |path: &VPath, error| (path.clone(), error);
        let base = root.path().parent().unwrap_or(root.path());
        let opened = if sv.is_local() {
            let flags = OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC;
            let dir = sys::open(base, flags, Mode::empty())
                .map_err(|error| fail(root, io("Quellordner sicher öffnen", root)(error)))?;
            Some((dir, base))
        } else {
            None
        };
        let sides = Sides {
            sv,
            dv,
            root: opened,
        };
        if dv.is_local()
            && !sync_targets(items.iter().filter_map(|(_, p)| Some(&(*p)?.target_path)))
        {
            return Err(fail(root, Error::SourceRetained(root.path().into())));
        }
        for (path, proof) in items {
            if job.checkpoint() {
                return Err(fail(path, Error::Cancelled));
            }
            sides
                .entry(path, *proof, false, job)
                .map_err(|error| fail(path, error))?;
        }
        Ok(Self(sides))
    }

    pub(crate) fn remove(
        &self,
        path: &VPath,
        proof: Option<&Proof>,
        job: &JobHandle,
    ) -> Result<()> {
        #[cfg(test)]
        if let Some(hook) = HOOKS.with_borrow(|hooks| hooks.before_check.clone()) {
            hook(path);
        }
        self.0.entry(path, proof, true, job)
    }
}

/// Whether `path` still names the open file.
pub(crate) fn names(path: &Path, file: impl AsFd) -> bool {
    sys::statat(CWD, path, AtFlags::SYMLINK_NOFOLLOW)
        .ok()
        .zip(sys::fstat(file).ok())
        .is_some_and(|(a, b)| Id::new(&a).same_inode(&Id::new(&b)))
}
/// Removes a helper file only while its name still leads to the open handle.
pub(crate) fn remove_own(path: &Path, file: impl AsFd) -> std::io::Result<()> {
    if !names(path, file) {
        return Err(std::io::Error::other(
            "Die Hilfsdatei wurde inzwischen ausgetauscht",
        ));
    }
    std::fs::remove_file(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::{self, transfer::Plan, MoveStrategy, OpReport, VerifyMode};
    use crate::vfs::LocalVfs;
    use std::fs;
    use std::path::PathBuf;

    struct Moving {
        _tmp: tempfile::TempDir,
        tree: PathBuf,
        out: PathBuf,
    }
    impl Moving {
        fn new() -> Self {
            let tmp = tempfile::tempdir().unwrap();
            let (tree, out) = (tmp.path().join("in/tree"), tmp.path().join("out"));
            fs::create_dir_all(&tree).unwrap();
            fs::create_dir(&out).unwrap();
            fs::write(tree.join("a"), "alpha").unwrap();
            Self {
                _tmp: tmp,
                tree,
                out,
            }
        }
        fn run(&self, reviewed: bool, hooks: Hooks) -> OpReport {
            let source = VPath::local(&self.tree).unwrap();
            let out = VPath::local(&self.out).unwrap();
            let job = JobHandle::silent();
            HOOKS.set(hooks);
            let report = if reviewed {
                let roots = [
                    crate::exclude::ScanRoot::local(self.tree.parent().unwrap()),
                    crate::exclude::ScanRoot::local(&self.out),
                ];
                Plan::new(
                    &LocalVfs,
                    &LocalVfs,
                    &[source],
                    out,
                    true,
                    VerifyMode::Off,
                    crate::names::NameProfile::Standard,
                    (&Default::default(), roots),
                )
                .run(&LocalVfs, &LocalVfs, &Default::default(), &job)
            } else {
                let strategy = MoveStrategy::ForceCopy;
                ops::move_with_strategy(&LocalVfs, &[source], &LocalVfs, &out, None, &job, strategy)
            };
            HOOKS.set(Hooks::default());
            report
        }
    }
    fn at_a(action: impl Fn() + 'static) -> Hooks {
        Hooks {
            before_check: Some(std::rc::Rc::new(move |path| {
                if path.path().ends_with("a") {
                    action()
                }
            })),
            ..Default::default()
        }
    }
    fn assert_retained(report: &OpReport, reviewed: bool) {
        assert!(report.done.is_empty(), "{:?}", report.done);
        if reviewed {
            assert_eq!(report.warnings[0].1, "sourceRetained");
        } else {
            assert!(matches!(report.failed[0].1, Error::SourceRetained(_)));
        }
    }

    #[test]
    fn unchanged_trees_are_moved_completely() {
        for reviewed in [false, true] {
            for unreliable in [false, true] {
                let m = Moving::new();
                fs::hard_link(m.tree.join("a"), m.tree.join("b")).unwrap();
                fs::create_dir(m.tree.join("sub")).unwrap();
                std::os::unix::fs::symlink("nowhere", m.tree.join("sub/link")).unwrap();
                let report = m.run(
                    reviewed,
                    Hooks {
                        unreliable,
                        ..Default::default()
                    },
                );
                assert!(report.failed.is_empty(), "{:?}", report.failed);
                assert_eq!(report.done, [VPath::local(&m.tree).unwrap()]);
                assert!(!m.tree.exists());
                assert_eq!(fs::read(m.out.join("tree/b")).unwrap(), b"alpha");
            }
        }
    }

    #[test]
    fn a_source_replaced_before_removal_stays() {
        for reviewed in [false, true] {
            let m = Moving::new();
            let source = m.tree.join("a");
            let report = m.run(
                reviewed,
                at_a(move || {
                    fs::rename(&source, source.with_file_name("old")).unwrap();
                    fs::write(&source, "alpha").unwrap();
                }),
            );
            assert_retained(&report, reviewed);
            assert!(m.tree.join("a").exists());
        }
    }

    #[test]
    fn a_target_changed_before_removal_keeps_the_source() {
        let replace: fn(&Path) = |path| {
            // Same text, maybe the same inode again: only a later ctime tells.
            std::thread::sleep(std::time::Duration::from_millis(20));
            fs::remove_file(path).unwrap();
            fs::write(path, "alpha").unwrap();
        };
        let truncate: fn(&Path) = |path| fs::write(path, "").unwrap();
        // Same size and the old modification time: only the ctime tells.
        let overwrite: fn(&Path) = |path| {
            let modified = fs::metadata(path).unwrap().modified().unwrap();
            std::thread::sleep(std::time::Duration::from_millis(20));
            fs::write(path, "omega").unwrap();
            let file = File::options().write(true).open(path).unwrap();
            file.set_modified(modified).unwrap();
        };
        for reviewed in [false, true] {
            for change in [replace, truncate, overwrite] {
                let m = Moving::new();
                let target = m.out.join("tree/a");
                let report = m.run(reviewed, at_a(move || change(&target)));
                assert_retained(&report, reviewed);
                assert_eq!(fs::read(m.tree.join("a")).unwrap(), b"alpha");
            }
        }
    }

    #[test]
    fn without_reliable_metadata_the_content_decides() {
        for reviewed in [false, true] {
            let m = Moving::new();
            let target = m.out.join("tree/a");
            let mut hooks = at_a(move || fs::write(&target, "omega").unwrap());
            hooks.unreliable = true;
            let report = m.run(reviewed, hooks);
            assert_retained(&report, reviewed);
            assert_eq!(fs::read(m.tree.join("a")).unwrap(), b"alpha");
        }
    }

    #[test]
    fn a_target_that_cannot_be_synced_keeps_the_source() {
        for reviewed in [false, true] {
            let m = Moving::new();
            let report = m.run(
                reviewed,
                Hooks {
                    sync_fails: true,
                    ..Default::default()
                },
            );
            assert_retained(&report, reviewed);
            assert!(m.tree.join("a").exists());
        }
    }

    #[test]
    fn a_target_overwritten_while_its_attributes_are_set_keeps_the_source() {
        for reviewed in [false, true] {
            let m = Moving::new();
            // Old enough that its content is not compared anyway.
            std::thread::sleep(std::time::Duration::from_millis(30));
            let report = m.run(
                reviewed,
                Hooks {
                    published: Some(std::rc::Rc::new(|target| {
                        std::thread::sleep(std::time::Duration::from_millis(20));
                        fs::write(target.path(), "omega").unwrap();
                    })),
                    ..Default::default()
                },
            );
            assert!(report.done.is_empty(), "{:?}", report.done);
            assert!(matches!(report.failed[0].1, Error::VerifyFailed));
            assert_eq!(fs::read(m.tree.join("a")).unwrap(), b"alpha");
        }
    }

    #[test]
    fn a_target_overwritten_with_its_old_size_and_time_keeps_the_source() {
        for reviewed in [false, true] {
            let m = Moving::new();
            // Old enough that its content is not compared anyway.
            std::thread::sleep(std::time::Duration::from_millis(30));
            let report = m.run(
                reviewed,
                Hooks {
                    published: Some(std::rc::Rc::new(|target| {
                        let time = fs::metadata(target.path()).unwrap().modified().unwrap();
                        fs::write(target.path(), "omega").unwrap();
                        let file = File::options().write(true).open(target.path()).unwrap();
                        file.set_modified(time).unwrap();
                    })),
                    ..Default::default()
                },
            );
            assert!(report.done.is_empty(), "{:?}", report.done);
            assert!(matches!(report.failed[0].1, Error::VerifyFailed));
            assert_eq!(fs::read(m.tree.join("a")).unwrap(), b"alpha");
        }
    }

    #[test]
    fn a_small_file_its_new_owner_may_not_read_is_still_moved() {
        use std::os::unix::fs::PermissionsExt;
        for reviewed in [false, true] {
            let m = Moving::new();
            // Old enough that its content is not compared anyway.
            std::thread::sleep(std::time::Duration::from_millis(30));
            let report = m.run(
                reviewed,
                Hooks {
                    mode: Some(0o040),
                    ..Default::default()
                },
            );
            assert!(report.failed.is_empty(), "{:?}", report.failed);
            assert!(!m.tree.join("a").exists());
            let moved = fs::metadata(m.out.join("tree/a")).unwrap();
            assert_eq!(moved.permissions().mode() & 0o777, 0o040);
        }
    }

    #[test]
    fn a_copy_whose_name_leads_elsewhere_is_not_reported_as_made() {
        let m = Moving::new();
        let (source, out) = (m.tree.join("a"), VPath::local(&m.out).unwrap());
        HOOKS.set(Hooks {
            published: Some(std::rc::Rc::new(|target| {
                fs::remove_file(target.path()).unwrap();
                fs::write(target.path(), "else!").unwrap();
            })),
            ..Default::default()
        });
        let sources = [VPath::local(&source).unwrap()];
        let job = JobHandle::silent().with_verify(VerifyMode::Sha256);
        let report = ops::copy(&LocalVfs, &sources, &LocalVfs, &out, None, &job);
        HOOKS.set(Hooks::default());
        assert!(report.done.is_empty() && report.created.is_empty());
        assert!(matches!(report.failed[0].1, Error::ChangedSincePlan(_)));
        assert_eq!(fs::read(m.out.join("a")).unwrap(), b"else!");
    }

    #[test]
    fn a_source_changed_just_before_the_copy_is_compared_later() {
        use crate::ops::{ProgressEvent, ProgressSink};
        struct Slow(std::sync::Mutex<Option<std::time::Instant>>);
        impl ProgressSink for Slow {
            fn event(&self, event: ProgressEvent) {
                let mut first = self.0.lock().unwrap();
                // The second one reports the copy being read again.
                if matches!(event, ProgressEvent::BytesCopied { .. }) && first.is_none() {
                    *first = Some(std::time::Instant::now());
                    drop(first);
                    std::thread::sleep(std::time::Duration::from_millis(40));
                }
            }
        }
        for _ in 0..50 {
            let m = Moving::new();
            let sink = std::sync::Arc::new(Slow(Default::default()));
            let source = VPath::local(m.tree.join("a")).unwrap();
            let out = VPath::local(&m.out).unwrap();
            let start = std::time::Instant::now();
            fs::write(source.path(), "alpha").unwrap();
            let job = JobHandle::new(sink.clone()).for_moving();
            let sources = std::slice::from_ref(&source);
            let report = ops::copy(&LocalVfs, sources, &LocalVfs, &out, None, &job);
            // On a busy machine the file may already be old enough.
            if sink.0.lock().unwrap().unwrap() - start < std::time::Duration::from_millis(10) {
                assert!(!report.proofs[&source].settled);
                return;
            }
        }
        panic!("machine too slow for this test");
    }

    #[test]
    fn a_review_reports_what_was_moved_before_it_stopped() {
        let m = Moving::new();
        fs::write(m.tree.join("b"), "beta").unwrap();
        let target = m.out.join("tree/b");
        let report = m.run(
            true,
            Hooks {
                before_check: Some(std::rc::Rc::new(move |path| {
                    if path.path().ends_with("b") {
                        fs::write(&target, "").unwrap();
                    }
                })),
                ..Default::default()
            },
        );
        let (tree, a) = (&m.tree, m.tree.join("a"));
        assert!(!a.exists() && tree.join("b").exists());
        assert_eq!(report.done, [VPath::local(&a).unwrap()]);
        assert_eq!(report.created.len(), 1);
        assert_eq!(report.skipped, [VPath::local(tree).unwrap()]);
        assert!(report
            .warnings
            .iter()
            .any(|(_, code)| code == "partlyMoved"));
        // The copy of what stayed is named, so that undo can say it leaves that one.
        assert_eq!(
            report.kept_copies,
            [(
                VPath::local(m.tree.join("b")).unwrap(),
                VPath::local(m.out.join("tree/b")).unwrap()
            )]
        );
        // The files that did move can be moved back.
        let journal = crate::undo::UndoJournal::new();
        let (dirs, removed) = (report.created_dirs, report.removed_source_dirs);
        let id = journal
            .record_move_with_dirs(&report.created, false, dirs, removed)
            .unwrap()
            .unwrap();
        let undone = journal.undo(id, &LocalVfs, &JobHandle::silent()).unwrap();
        assert!(undone.failed.is_empty());
        assert_eq!(fs::read(&a).unwrap(), b"alpha");
    }
}
