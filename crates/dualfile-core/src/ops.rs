pub mod transfer;
use crate::error::{Error, Result};
use crate::names::{
    check_batch, keep_both_name, name_issue, validate_name, NameIssue, NameProfile,
};
use crate::poison::{CondvarExt, MutexExt};
use crate::resume::SourceIdentity;
use crate::safe_remove::{look, look_at, look_source, whole_seconds, Id, Proof, Removal, Seen};
use crate::vfs::{Entry, EntryKind, ReplaceMode, Scheme, VPath, Vfs, WriteFinish, WriteMode};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};

#[derive(Clone, Debug)]
pub enum ProgressEvent {
    ScanProgress {
        entries: u64,
        bytes: u64,
    },
    NameScanProgress(u64),
    BytesCopied {
        path: VPath,
        bytes: u64,
        total_bytes: u64,
    },
    ItemDone(VPath),
    ItemFailed(VPath),
    ItemSkipped(VPath),
}
pub trait ProgressSink: Send + Sync {
    fn event(&self, event: ProgressEvent);
}
struct Silent;
impl ProgressSink for Silent {
    fn event(&self, _: ProgressEvent) {}
}
pub(crate) trait JobControl: Send + Sync {
    fn cancel(&self);
    fn is_cancelled(&self) -> bool;
    fn pause(&self);
    fn resume(&self);
    fn is_paused(&self) -> bool;
    fn checkpoint(&self) -> bool;
}
#[derive(Default)]
struct LocalControl {
    cancelled: AtomicBool,
    paused: Mutex<bool>,
    changed: Condvar,
}
impl JobControl for LocalControl {
    fn cancel(&self) {
        let _guard = self.paused.lock_unpoisoned();
        self.cancelled.store(true, Ordering::SeqCst);
        self.changed.notify_all();
    }
    fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }
    fn pause(&self) {
        *self.paused.lock_unpoisoned() = true;
    }
    fn resume(&self) {
        *self.paused.lock_unpoisoned() = false;
        self.changed.notify_all();
    }
    fn is_paused(&self) -> bool {
        *self.paused.lock_unpoisoned()
    }
    fn checkpoint(&self) -> bool {
        let mut paused = self.paused.lock_unpoisoned();
        while *paused && !self.is_cancelled() {
            paused = self.changed.wait_unpoisoned(paused);
        }
        self.is_cancelled()
    }
}
/// Shared only by the handles of one managed job. Progress events are insufficient:
/// a move can report copied bytes/items before it removes anything, and fast
/// renames, trash and delete can succeed without emitting any progress at all.
#[derive(Default)]
struct JobChanges {
    done: Vec<VPath>,
    changed: std::collections::HashSet<VPath>,
}

#[derive(Clone)]
pub struct JobHandle {
    changes: Option<Arc<Mutex<JobChanges>>>,
    control: Arc<dyn JobControl>,
    sink: Arc<dyn ProgressSink>,
    verify: VerifyMode,
    error_resolver: Option<Arc<dyn ErrorResolver>>,
    reviewed: Option<NameProfile>,
    /// The one existing file a reviewed plan may replace; every other one stays.
    replacing: Option<(VPath, transfer::Stamp)>,
    search_ids: Option<Arc<HashMap<VPath, String>>>,
    checked_names: Option<Arc<HashMap<VPath, Vec<SourceChild>>>>,
    /// The sources are deleted afterwards: collect proofs and never trust a resumed prefix.
    moving: bool,
    /// An undo brings an entry back: also the entry itself must not be a mount by now.
    restoring: bool,
    /// Pairs of folders already tested for being one folder reached in two ways.
    aliases: Arc<Mutex<Aliases>>,
}
impl JobHandle {
    pub fn new(sink: Arc<dyn ProgressSink>) -> Self {
        Self::controlled(sink, Arc::new(LocalControl::default()))
    }
    pub(crate) fn controlled(sink: Arc<dyn ProgressSink>, control: Arc<dyn JobControl>) -> Self {
        Self {
            changes: None,
            control,
            sink,
            verify: VerifyMode::Off,
            error_resolver: None,
            reviewed: None,
            replacing: None,
            search_ids: None,
            checked_names: None,
            moving: false,
            restoring: false,
            aliases: Arc::default(),
        }
    }
    pub(crate) fn track_changes(&mut self) {
        self.changes = Some(Arc::default());
    }

    pub(crate) fn without_tracking(&self) -> Self {
        Self {
            changes: None,
            ..self.clone()
        }
    }

    /// A published destination may need inspection even before verification or
    /// source removal succeeds. Never use these paths as evidence for undo.
    pub fn record_change(&self, path: &VPath) {
        if let Some(changes) = &self.changes {
            changes.lock_unpoisoned().changed.insert(path.clone());
        }
    }

    pub(crate) fn forget_change(&self, path: &VPath) {
        if let Some(changes) = &self.changes {
            changes.lock_unpoisoned().changed.remove(path);
        }
    }

    pub(crate) fn record_done(&self, path: &VPath) {
        if let Some(changes) = &self.changes {
            changes.lock_unpoisoned().done.push(path.clone());
        }
    }

    pub(crate) fn interrupted_report(&self) -> OpReport {
        let changes = self
            .changes
            .as_ref()
            .map(|c| std::mem::take(&mut *c.lock_unpoisoned()))
            .unwrap_or_default();
        let mut paths: Vec<_> = changes.changed.into_iter().collect();
        paths.sort_by(|a, b| a.path().cmp(b.path()));
        OpReport {
            done: changes.done,
            panic_changes: Some(paths),
            ..OpReport::default()
        }
    }

    /// Reads every copy back and compares its checksum.
    pub fn with_verify(&self, verify: VerifyMode) -> Self {
        let mut job = self.clone();
        job.verify = verify;
        job
    }
    pub fn with_error_resolver(&self, resolver: Option<Arc<dyn ErrorResolver>>) -> Self {
        let mut job = self.clone();
        job.error_resolver = resolver;
        job
    }
    pub fn with_search_ids(mut self, paths: &[VPath], ids: Vec<String>) -> Self {
        self.search_ids = Some(Arc::new(paths.iter().cloned().zip(ids).collect()));
        self
    }
    pub fn with_checked_names(&self, scan: NameScan) -> Self {
        let mut job = self.clone();
        job.checked_names = Some(Arc::new(scan.dirs));
        job
    }

    pub fn silent() -> Self {
        Self::new(Arc::new(Silent))
    }
    pub fn cancel(&self) {
        self.control.cancel();
    }
    pub fn is_cancelled(&self) -> bool {
        self.control.is_cancelled()
    }
    pub fn pause(&self) {
        self.control.pause();
    }
    pub fn resume(&self) {
        self.control.resume();
    }
    pub fn is_paused(&self) -> bool {
        self.control.is_paused()
    }
    /// Wait at a cooperative boundary; returns true when cancelled.
    pub fn checkpoint(&self) -> bool {
        self.control.checkpoint()
    }
    /// Absolute counters for read-only scans using this job's existing progress sink.
    pub fn scan_progress(&self, entries: u64, bytes: u64) {
        self.emit(ProgressEvent::ScanProgress { entries, bytes });
    }
    #[cfg(test)]
    pub(crate) fn for_moving(mut self) -> Self {
        self.moving = true;
        self
    }
    pub(crate) fn emit(&self, event: ProgressEvent) {
        self.sink.event(event);
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VerifyMode {
    Off,
    Sha256,
}
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum VerifyPolicy {
    Never,
    #[default]
    Auto,
    Always,
}

pub fn should_verify(dest: &VPath, policy: VerifyPolicy) -> bool {
    match policy {
        VerifyPolicy::Never => false,
        VerifyPolicy::Always => true,
        VerifyPolicy::Auto if dest.scheme() != Scheme::Local => true,
        VerifyPolicy::Auto => removable(dest.path()),
    }
}

#[cfg(target_os = "linux")]
fn removable(path: &std::path::Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    // Resolve the nearest existing ancestor for a not-yet-created destination.
    let mut existing = None;
    for ancestor in path.ancestors() {
        match std::fs::metadata(ancestor) {
            Ok(meta) => {
                existing = Some(meta);
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return false,
        }
    }
    let Some(meta) = existing else {
        return false;
    };
    let dev = meta.dev();
    let device = format!(
        "/sys/dev/block/{}:{}",
        rustix::fs::major(dev),
        rustix::fs::minor(dev)
    );
    let Ok(device) = std::fs::canonicalize(device) else {
        return false;
    };
    for ancestor in device.ancestors() {
        if let Ok(flag) = std::fs::read_to_string(ancestor.join("removable")) {
            return flag.trim() == "1";
        }
    }
    false
}
#[cfg(not(target_os = "linux"))]
fn removable(_: &std::path::Path) -> bool {
    false
}

/// Copy with an explicit checksum policy; existing `copy` callers use Off.
pub fn copy_verified(
    sv: &dyn Vfs,
    sources: &[VPath],
    dv: &dyn Vfs,
    dir: &VPath,
    resolver: Option<&dyn ConflictResolver>,
    job: &JobHandle,
    verify: VerifyMode,
) -> OpReport {
    let mut job = job.clone();
    job.verify = verify;
    let mut report = copy(sv, sources, dv, dir, resolver, &job);
    report.verified = verify == VerifyMode::Sha256
        && !report.done.is_empty()
        && report.failed.is_empty()
        && report.skipped.is_empty()
        && !report.cancelled;
    report
}

/// A verified move uses copy/verify/delete, including on the same device.
pub fn move_verified(
    sv: &dyn Vfs,
    sources: &[VPath],
    dv: &dyn Vfs,
    dir: &VPath,
    resolver: Option<&dyn ConflictResolver>,
    job: &JobHandle,
    verify: VerifyMode,
) -> OpReport {
    let mut job = job.clone();
    job.verify = verify;
    let mut report = move_with_strategy(
        sv,
        sources,
        dv,
        dir,
        resolver,
        &job,
        if verify == VerifyMode::Off {
            MoveStrategy::Auto
        } else {
            MoveStrategy::ForceCopy
        },
    );
    report.verified = verify == VerifyMode::Sha256
        && !report.renamed_in_place
        && !report.done.is_empty()
        && report.failed.is_empty()
        && report.skipped.is_empty()
        && !report.cancelled;
    report
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Resolution {
    Overwrite,
    Skip,
    KeepBoth,
    Cancel,
    OverwriteAll,
    SkipAll,
    KeepBothAll,
}
#[derive(Clone, Debug)]
pub struct Conflict {
    pub source: Entry,
    pub destination: Entry,
    pub source_path: VPath,
    pub destination_path: VPath,
}
pub trait ConflictResolver: Send + Sync {
    fn resolve(&self, conflict: &Conflict) -> Resolution;
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ErrorDecision {
    Skip,
    Retry,
    Abort,
}

pub trait ErrorResolver: Send + Sync {
    fn resolve(&self, path: &VPath, error: &Error) -> ErrorDecision;
}

// Every retry requires a fresh decision; there is no unbounded automatic retry loop.
fn retry_io<T>(job: &JobHandle, path: &VPath, mut attempt: impl FnMut() -> Result<T>) -> Result<T> {
    loop {
        if job.checkpoint() {
            return Err(Error::Cancelled);
        }
        match attempt() {
            Ok(value) => return Ok(value),
            Err(error @ (Error::Exists(_) | Error::SourceRetained(_))) => return Err(error),
            Err(error) => match job.error_resolver.as_ref().map(|r| r.resolve(path, &error)) {
                Some(ErrorDecision::Retry) => continue,
                Some(ErrorDecision::Abort) => {
                    job.cancel();
                    return Err(Error::Cancelled);
                }
                _ => return Err(error),
            },
        }
    }
}

#[derive(Default)]
pub struct OpReport {
    /// Present only on panic. Additional affected paths, including unverified writes.
    pub panic_changes: Option<Vec<VPath>>,
    pub reviewed_transfer: bool,
    /// Actual newly created destinations, including conflict-renamed targets.
    pub created: Vec<(VPath, VPath)>,
    /// Successful new remote copies, with the type and size from this transfer.
    /// New server entries: kind, size and the modification time set by this copy itself.
    pub remote_created: Vec<(VPath, EntryKind, u64, Option<std::time::SystemTime>)>,
    pub created_dirs: Vec<crate::vfs::CreatedDir>,
    /// Source directories copied successfully (including merges).
    pub copied_dirs: Vec<VPath>,
    /// Source directories removed during a move.
    pub removed_source_dirs: Vec<crate::vfs::RemovedDir>,
    pub name_problem_count: usize,
    pub name_check_incomplete: bool,
    pub name_count_is_lower_bound: bool,
    /// A destination was successfully overwritten anywhere in this operation.
    pub replaced: bool,
    pub renamed_in_place: bool,
    pub verified: bool,
    pub done: Vec<VPath>,
    pub failed: Vec<(VPath, Error)>,
    pub skipped: Vec<VPath>,
    pub warnings: Vec<(VPath, String)>,
    pub cancelled: bool,
    /// Per copied source of a move: what has to be unchanged before it may be removed.
    pub proofs: HashMap<VPath, Proof>,
    /// Device and inode of every local file this operation wrote, by its name.
    pub written: HashMap<VPath, (u64, u64)>,
    /// Trashed payloads by original path, for undo.
    pub trashed: HashMap<VPath, (u64, u64)>,
    /// New copies of a move whose source could not be removed: these exist in both places.
    pub kept_copies: Vec<(VPath, VPath)>,
    /// Merged source folders of a move that may be the target folder itself: they stay.
    pub unsure_dirs: Vec<VPath>,
    /// The chosen folder being copied and the folder it is copied to.
    pub copy_root: Option<(VPath, VPath)>,
    /// That folder holds its own copy, reached in a second way: the rest of it is not copied
    /// and nothing of it is removed.
    pub nested: bool,
}
pub const NAME_SCAN_LIMITS: (usize, usize) = (200_000, 200);

#[derive(Default)]
pub struct NameScan {
    pub problems: Vec<(VPath, NameIssue)>,
    pub problem_count: usize,
    pub incomplete: bool,
    lower_bound: bool,
    dirs: HashMap<VPath, Vec<SourceChild>>,
}

impl OpReport {
    fn prove(&mut self, src: &VPath, source: Seen, target: &VPath, seen: Seen, settled: bool) {
        self.proofs.insert(
            src.clone(),
            Proof {
                source,
                target: seen,
                settled,
                unproven: false,
                target_path: target.clone(),
            },
        );
    }
}

impl NameScan {
    pub fn into_failure(self, job: &JobHandle) -> Option<OpReport> {
        if job.is_cancelled() {
            return Some(OpReport {
                cancelled: true,
                ..OpReport::default()
            });
        }
        if !self.incomplete && self.problem_count == 0 {
            return None;
        }
        let mut failed: Vec<_> = self
            .problems
            .into_iter()
            .map(|(path, issue)| {
                let name = path
                    .path()
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or_default()
                    .to_owned();
                (path, Error::NameRejected { name, issue })
            })
            .collect();
        if self.incomplete {
            failed.push((VPath::local("/").expect("root"), Error::NameScanIncomplete));
        }
        Some(OpReport {
            failed,
            name_problem_count: self.problem_count,
            name_check_incomplete: self.incomplete,
            name_count_is_lower_bound: self.lower_bound,
            ..OpReport::default()
        })
    }

    pub fn rejected(&self, job: &JobHandle) -> bool {
        self.incomplete || self.problem_count != 0 || job.is_cancelled()
    }
}

pub fn scan_names(
    vfs: &dyn Vfs,
    sources: &[VPath],
    profile: NameProfile,
    (entry_limit, problem_limit): (usize, usize),
    job: &JobHandle,
) -> NameScan {
    scan_names_inner(
        vfs,
        sources,
        profile,
        (entry_limit, problem_limit),
        job,
        true,
    )
}

fn scan_names_inner(
    vfs: &dyn Vfs,
    sources: &[VPath],
    profile: NameProfile,
    (entry_limit, problem_limit): (usize, usize),
    job: &JobHandle,
    shared_destination: bool,
) -> NameScan {
    let mut scan = NameScan::default();
    let result = (|| -> Result<()> {
        if sources.len() > entry_limit {
            return Err(Error::NameScanIncomplete);
        }
        let mut entries = Vec::new();
        for source in sources {
            if job.checkpoint()
                || source
                    .path()
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_none()
            {
                return Err(Error::NameScanIncomplete);
            }
            entries.push((source.clone(), vfs.stat(source)?));
        }
        let mut visited = entries.len();
        let mut batches = vec![(entries, shared_destination)];
        while let Some((entries, check_siblings)) = batches.pop() {
            if entries.iter().any(|(path, entry)| {
                entry.error.is_some()
                    || path.path().file_name().and_then(|name| name.to_str())
                        != Some(entry.name.as_str())
            }) {
                return Err(Error::NameScanIncomplete);
            }
            let issues = if check_siblings {
                let names: Vec<_> = entries
                    .iter()
                    .map(|(_, entry)| entry.name.clone())
                    .collect();
                check_batch(&names, profile)
            } else {
                vec![None; entries.len()]
            };
            for ((path, entry), issue) in entries.into_iter().zip(issues) {
                if job.checkpoint() {
                    return Err(Error::Cancelled);
                }
                if let Some(issue) = issue {
                    scan.problem_count += 1;
                    if scan.problems.len() < problem_limit {
                        scan.problems.push((path.clone(), issue));
                    }
                }
                if entry.kind == EntryKind::Dir {
                    let children = vfs.list_for_name_check(&path, entry_limit - visited, job)?;
                    visited += children.len();
                    let mut batch = Vec::with_capacity(children.len());
                    let mut manifest = Vec::with_capacity(children.len());
                    for child in children {
                        let child_path = join(&path, &child.name)?;
                        manifest.push(SourceChild {
                            os_name: child.name.clone().into(),
                            name: child.name.clone(),
                            kind: Some(child.kind),
                            error: None,
                        });
                        batch.push((child_path, child));
                    }
                    scan.dirs.insert(path, manifest);
                    batches.push((batch, true));
                }
            }
            job.emit(ProgressEvent::NameScanProgress(visited as u64));
        }
        Ok(())
    })();
    scan.lower_bound = result.is_err();
    scan.incomplete = scan.lower_bound || scan.problem_count > problem_limit;
    scan
}

fn failed(report: &mut OpReport, path: &VPath, error: Error, job: &JobHandle) {
    job.emit(ProgressEvent::ItemFailed(path.clone()));
    report.failed.push((path.clone(), error));
}

fn join(path: &VPath, name: &str) -> Result<VPath> {
    path.join_entry(name)
}

const READ_ONLY_MESSAGE: &str = "Archive sind schreibgeschützt";

/// Marks every item as failed because a read-only back end (an archive) is involved.
fn reject_read_only(items: &[VPath], job: &JobHandle) -> OpReport {
    let mut report = OpReport::default();
    for item in items {
        failed(
            &mut report,
            item,
            Error::Unsupported(READ_ONLY_MESSAGE),
            job,
        );
    }
    report
}

/// A link read from a non-local source (an archive) may only be created when its target is
/// a plain relative path without `..`: it can then never point outside the copied tree.
fn archive_link_is_safe(target: &str) -> bool {
    !target.is_empty()
        && !target.starts_with('/')
        && !target.contains('\0')
        && !target.contains('\\')
        && target.split('/').all(|part| part != "..")
        && !(target.len() >= 2 && target.as_bytes()[1] == b':')
}

#[cfg(unix)]
fn identity(path: &std::path::Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let resolved = std::fs::canonicalize(path).ok()?;
    let metadata = std::fs::metadata(resolved).ok()?;
    Some((metadata.dev(), metadata.ino()))
}

fn source_destination_error(src: &VPath, dst_dir: &VPath) -> Option<Error> {
    if src.scheme().is_remote()
        && src.scheme() == dst_dir.scheme()
        && src.conn_id() == dst_dir.conn_id()
    {
        // Same server connection: the paths are compared as text (the server's own links
        // cannot be resolved from here).
        if src.path().parent() == Some(dst_dir.path()) || src.path() == dst_dir.path() {
            return Some(Error::SameFile);
        }
        if dst_dir.path().starts_with(src.path()) {
            return Some(Error::DestinationInsideSource);
        }
        return None;
    }
    if src.scheme() != Scheme::Local || dst_dir.scheme() != Scheme::Local {
        return None; // paths inside an archive or on a server never name local files
    }
    #[cfg(unix)]
    {
        let source_parent = src.path().parent()?;
        let source_identity = identity(source_parent)?;
        let destination_identity = identity(dst_dir.path())?;
        if source_identity == destination_identity {
            return Some(Error::SameFile);
        }
        let resolved_source = std::fs::canonicalize(src.path()).ok()?;
        let resolved_destination = std::fs::canonicalize(dst_dir.path()).ok()?;
        if resolved_destination == resolved_source {
            return Some(Error::SameFile);
        }
        if resolved_destination.starts_with(resolved_source) {
            return Some(Error::DestinationInsideSource);
        }
    }
    #[cfg(not(unix))]
    let _ = (src, dst_dir);
    None
}

/// Whether two folders are one, reached in two ways.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Alias {
    No,
    Yes,
    /// The helper file was not seen, but this view would not show it either way.
    Unknown,
}

/// Device and inode of a folder, or `None` on a server.
type FolderId = Option<(u64, u64)>;
type Aliases = HashMap<(VPath, VPath, FolderId, FolderId), Alias>;

/// The local folder a path leads to right now.
fn folder_id(vfs: &dyn Vfs, dir: &VPath) -> FolderId {
    #[cfg(unix)]
    if vfs.is_local() {
        use std::os::unix::fs::MetadataExt;
        let meta = std::fs::metadata(dir.path()).ok()?;
        return Some((meta.dev(), meta.ino()));
    }
    let _ = (vfs, dir);
    None
}

/// Whether the local folder lies on a file system matching `wanted` (mount table).
#[cfg(target_os = "linux")]
fn on_file_system(vfs: &dyn Vfs, dir: &VPath, wanted: impl Fn(&str) -> bool) -> bool {
    if !vfs.is_local() {
        return false;
    }
    let table = std::fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
    std::fs::canonicalize(dir.path())
        .ok()
        .and_then(|path| crate::drives::mount_fstype(path.to_str()?, &table))
        .is_some_and(|fs| wanted(&fs))
}

/// An empty-looking file of this job under a random name, to see whether it shows up in
/// another view of the folder. It holds its own name, so that only this very file is removed.
struct Helper<'a> {
    vfs: &'a dyn Vfs,
    path: VPath,
    name: String,
    writer: Box<dyn WriteFinish>,
}

impl<'a> Helper<'a> {
    /// `Ok(None)`: this place cannot create a file without replacing one. No name is worth
    /// the risk of taking the place of a foreign file.
    fn create(vfs: &'a dyn Vfs, dir: &VPath) -> Result<Option<Self>> {
        use std::hash::{BuildHasher, Hasher};
        let random = std::collections::hash_map::RandomState::new()
            .build_hasher()
            .finish();
        // No leading dot: FTP servers leave such names out of their listings.
        let name = format!("dualfile-probe-{:032x}{random:016x}", new_token());
        let path = dir.join(&name)?;
        let written = vfs
            .create_write(&path, WriteMode::NoReplace)
            .and_then(|mut writer| {
                writer
                    .write_all(name.as_bytes())
                    .map_err(|e| crate::error::from_io("Hilfsdatei schreiben", path.path(), e))?;
                writer.commit()?;
                Ok(writer)
            });
        match written {
            Ok(writer) => Ok(Some(Self {
                vfs,
                path,
                name,
                writer,
            })),
            Err(Error::NoReplaceUnsupported | Error::Unsupported(_)) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Removes the file if it still is the one created here; a foreign file stays.
    fn remove(self) -> Result<()> {
        let foreign = || Error::ChangedSincePlan(self.path.path().into());
        if let Some(file) = self.writer.handle().filter(|_| self.vfs.is_local()) {
            return crate::safe_remove::remove_own(self.path.path(), file).map_err(|_| foreign());
        }
        // A server has no handle to compare. What the name leads to must hold our name. Where
        // the server names a revision (WebDAV), only that revision is removed. It is asked for
        // before the content, and a fresh file may get it a moment late. Without one the file
        // stays where it is.
        let mut revision = self.vfs.revision(&self.path);
        for _ in 0..6 {
            if !matches!(revision, Err(Error::SourceRetained(_))) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
            revision = self.vfs.revision(&self.path);
        }
        let revision = revision?;
        let mut content = Vec::new();
        self.vfs
            .open_read(&self.path)?
            .take(self.name.len() as u64 + 1)
            .read_to_end(&mut content)
            .map_err(|e| crate::error::from_io("Hilfsdatei lesen", self.path.path(), e))?;
        if content != self.name.as_bytes() {
            return Err(foreign());
        }
        match revision {
            Some(revision) => self.vfs.remove_unchanged(&self.path, &revision),
            None => self.vfs.remove_permanent(&self.path),
        }
    }
}

/// Whether `from` and `to` are one folder, as with a share that is open as a server
/// connection and mounted locally as well, or two connections to one server. Paths and inodes
/// cannot tell across such views. So a helper file with a random name is created in `to`,
/// looked for in `from` and removed again. Replacing a file there would put it in its own
/// place, and a move would then delete the only version.
fn same_folder(
    sv: &dyn Vfs,
    dv: &dyn Vfs,
    from: &VPath,
    to: &VPath,
    job: &JobHandle,
) -> Result<Alias> {
    if from == to {
        return Ok(Alias::Yes);
    }
    let ids = (folder_id(sv, from), folder_id(dv, to));
    // On one device the inode decides; two mounts of one share are two devices.
    if let (Some(a), Some(b)) = ids {
        if a.0 == b.0 {
            return Ok(match a == b {
                true => Alias::Yes,
                false => Alias::No,
            });
        }
    }
    // An answer holds for the folders it was found for, not for their paths: a link may lead
    // elsewhere by the next file. A server shows no such identity, so it is asked each time.
    let known = ids.0.is_some() && ids.1.is_some();
    let key = (from.clone(), to.clone(), ids.0, ids.1);
    if let Some(alias) = job.aliases.lock_unpoisoned().get(&key).filter(|_| known) {
        return Ok(*alias);
    }
    let alias = look_for_helper(sv, dv, from, to)?;
    if known {
        job.aliases.lock_unpoisoned().insert(key, alias);
    }
    Ok(alias)
}

fn look_for_helper(sv: &dyn Vfs, dv: &dyn Vfs, from: &VPath, to: &VPath) -> Result<Alias> {
    // Two disks hold two folders. Only a mount of something else can show a folder twice.
    #[cfg(target_os = "linux")]
    {
        let disk = |fs: &str| crate::drives::local_space_type(fs) && fs != "overlay";
        if on_file_system(sv, from, disk) && on_file_system(dv, to, disk) {
            return Ok(Alias::No);
        }
    }
    let Some(helper) = Helper::create(dv, to)? else {
        return Ok(Alias::Unknown);
    };
    let seen = from
        .join(&helper.name)
        .and_then(|path| sv.stat_fresh(&path));
    // Whatever the answer: the helper file goes. If it cannot, nothing is certain.
    helper.remove()?;
    match seen {
        Ok(_) => Ok(Alias::Yes),
        Err(Error::NotFound(_)) => {
            #[cfg(test)]
            let cached = crate::safe_remove::HOOKS.with_borrow(|hooks| hooks.cached_view);
            #[cfg(not(test))]
            let cached = false;
            // A mount with its own cache (FUSE, davfs) shows a new name late.
            #[cfg(target_os = "linux")]
            let cached = cached || {
                let caches =
                    |fs: &str| fs == "fuse" || fs.starts_with("fuse.") || fs.starts_with("davfs");
                let disk = crate::drives::local_space_type;
                (on_file_system(sv, from, caches) && !on_file_system(dv, to, disk))
                    || (on_file_system(dv, to, caches) && !on_file_system(sv, from, disk))
            };
            // FTP answers from listings, and a server may leave names out of them, also only
            // those of other users. A plugin is not known at all.
            let hides = matches!(from.scheme(), Scheme::Ftp | Scheme::Plugin);
            Ok(match cached || hides {
                true => Alias::Unknown,
                false => Alias::No,
            })
        }
        Err(error) => Err(error),
    }
}

/// Two names that may be one, shown by two servers: case and the form of accents may differ.
fn alike(a: &str, b: &str) -> bool {
    let letters = |name: &str| -> Vec<char> {
        let accent = |c: &char| ('\u{300}'..='\u{36f}').contains(c);
        name.chars().filter(|c| !accent(c)).collect()
    };
    let (a, b) = (letters(a), letters(b));
    a.len() == b.len()
        && a.iter()
            .zip(&b)
            .all(|(a, b)| a.eq_ignore_ascii_case(b) || !a.is_ascii() || !b.is_ascii())
}

/// Whether the walk through `src` has arrived in the copy it is writing: the chosen folder is
/// copied into itself, reached in a second way (a server connection and a mount). Without this
/// the copy would copy itself until the path is too long.
///
/// The way there leads through the new copy `root`, so only a folder with that name is looked
/// at; every other one costs nothing. `target` exists already at this point. In the copy it
/// must show up below `src` as well, which is one question to the source.
fn is_own_copy(
    sv: &dyn Vfs,
    dv: &dyn Vfs,
    src: &VPath,
    root: &VPath,
    target: &VPath,
    created: bool,
    job: &JobHandle,
) -> Result<bool> {
    let name = |path: &VPath| Some(path.path().file_name()?.to_string_lossy().into_owned());
    let (Some(here), Some(copy)) = (name(src), name(root)) else {
        return Ok(false);
    };
    if src.scheme() == Scheme::Archive || !alike(&here, &copy) {
        return Ok(false);
    }
    let Ok(below) = target.path().strip_prefix(root.path()) else {
        return Ok(false);
    };
    let mut echo = src.clone();
    for part in below {
        echo = join(&echo, &part.to_string_lossy())?;
    }
    match sv.stat_fresh(&echo) {
        Ok(entry) if entry.kind == EntryKind::Dir => {}
        Ok(_) | Err(Error::NotFound(_) | Error::NotADirectory(_)) => return Ok(false),
        Err(error) => return Err(error),
    }
    // The source may really hold such a folder.
    match same_folder(sv, dv, src, root, job).unwrap_or(Alias::Unknown) {
        Alias::Yes => Ok(true),
        Alias::No => Ok(false),
        // One folder holds the same names on both ways. A new one is still empty.
        Alias::Unknown => {
            let known: Vec<_> = dv.list(target)?.into_iter().map(|e| e.name).collect();
            // FTP servers may leave out names with a leading dot.
            let other = |name: &str| {
                (created || !name.starts_with('.')) && !known.iter().any(|k| alike(k, name))
            };
            Ok(!sv.list(&echo)?.iter().any(|entry| other(&entry.name)))
        }
    }
}

/// Probe the copy's name when the normal walk cannot see it.
fn check_copy_child(
    sv: &dyn Vfs,
    dv: &dyn Vfs,
    src: &VPath,
    report: &mut OpReport,
    job: &JobHandle,
    checked: Option<&HashMap<VPath, Vec<SourceChild>>>,
) -> std::result::Result<(), (VPath, Error)> {
    let Some((_, root)) = &report.copy_root else {
        return Ok(());
    };
    let Some(name) = root.path().file_name().and_then(|n| n.to_str()) else {
        return Ok(());
    };
    let candidate = join(src, name).map_err(|e| (src.clone(), e))?;
    if checked.is_some_and(|dirs| dirs.contains_key(&candidate)) {
        return Ok(());
    }
    let error = match is_own_copy(sv, dv, &candidate, root, root, false, job) {
        Ok(false) => return Ok(()),
        Ok(true) => Error::DestinationInsideSource,
        Err(error) => error,
    };
    report.nested = true;
    Err((candidate, error))
}

/// Whether replacing `dst` by `src` would put a file in its own place. `Ok(None)`: it is safe
/// to replace. Otherwise the reason to leave both alone.
fn replaces_itself(
    sv: &dyn Vfs,
    dv: &dyn Vfs,
    src: &VPath,
    dst: &VPath,
    job: &JobHandle,
) -> Result<Option<Error>> {
    let (Some(from), Some(to)) = (src.parent(), dst.parent()) else {
        return Ok(None);
    };
    match same_folder(sv, dv, &from, &to, job)? {
        Alias::No => Ok(None),
        Alias::Yes => Ok(Some(Error::SameEntry)),
        // Sizes and times may come from a cache. Only other content is certainly another file.
        Alias::Unknown => {
            let (mut a, mut b) = (sv.open_read(src)?, dv.open_read(dst)?);
            let same = crate::safe_remove::same_bytes(&mut a, &mut b, src, job)?;
            Ok(same.then_some(Error::MaybeSameEntry))
        }
    }
}

/// Where the source entry is read from: through the `Vfs` trait, or (local Linux sources)
/// relative to an already opened parent directory handle, so a path swap after opening
/// cannot lead out of the source tree.
#[derive(Clone, Copy)]
enum Origin<'a> {
    Vfs(std::marker::PhantomData<&'a ()>),
    #[cfg(target_os = "linux")]
    Handle {
        dir: rustix::fd::BorrowedFd<'a>,
        name: &'a std::path::Path,
    },
}

#[derive(Clone)]
struct SourceChild {
    name: String,
    os_name: std::ffi::OsString,
    kind: Option<EntryKind>,
    error: Option<String>,
}

#[cfg(target_os = "linux")]
fn errno_error(op: &'static str, path: &VPath, error: rustix::io::Errno) -> Error {
    crate::error::from_io(op, path.path(), std::io::Error::from(error))
}

/// Opens one source directory relative to its parent handle (root: absolute path, `CWD`
/// is ignored for absolute names). `NOFOLLOW` rejects a swap to a symlink.
#[cfg(target_os = "linux")]
fn open_directory_at(
    dir: rustix::fd::BorrowedFd<'_>,
    name: &std::path::Path,
    shown: &VPath,
) -> Result<rustix::fd::OwnedFd> {
    use rustix::fs::{openat, Mode, OFlags};
    openat(
        dir,
        name,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(|error| errno_error("Quellordner sicher öffnen", shown, error))
}

/// The mount an open folder lies in: from `statx`, or where that names none (an old kernel, a
/// filter) from the kernel's own note about the handle.
#[cfg(target_os = "linux")]
fn mount_of(fd: rustix::fd::BorrowedFd<'_>) -> Option<u64> {
    use rustix::fs::{statx, AtFlags, StatxFlags};
    use std::os::fd::AsRawFd;
    #[cfg(test)]
    let asked = !crate::safe_remove::HOOKS.with_borrow(|hooks| hooks.no_mount_id);
    #[cfg(not(test))]
    let asked = true;
    let stat = statx(fd, "", AtFlags::EMPTY_PATH, StatxFlags::MNT_ID).ok();
    let named = stat.filter(|stat| {
        asked && StatxFlags::from_bits_truncate(stat.stx_mask).contains(StatxFlags::MNT_ID)
    });
    if let Some(stat) = named {
        return Some(stat.stx_mnt_id);
    }
    let note = std::fs::read_to_string(format!("/proc/self/fdinfo/{}", fd.as_raw_fd())).ok()?;
    let id = note.lines().find_map(|line| line.strip_prefix("mnt_id:"))?;
    id.trim().parse().ok()
}
/// Whether the folder `child` is the root of another mount than the folder that holds it. An
/// unknown mount counts as another one: a move must not empty what it cannot place.
///
/// Only mounts count. A nested Btrfs subvolume that is not mounted separately has its own
/// device number but belongs to the folder like any other subfolder: as with `mv` its content
/// is copied, read back and removed file by file with the same proofs as everything else.
#[cfg(target_os = "linux")]
fn other_mount(parent: Option<rustix::fd::BorrowedFd<'_>>, child: &rustix::fd::OwnedFd) -> bool {
    use rustix::fd::AsFd;
    use rustix::fs::{openat, Mode, OFlags};
    let flags = OFlags::PATH | OFlags::DIRECTORY | OFlags::CLOEXEC;
    // From the root of a mount `..` leads out of it.
    let above = match parent {
        Some(_) => None,
        None => openat(child, "..", flags, Mode::empty()).ok(),
    };
    let parent = parent.or(above.as_ref().map(AsFd::as_fd));
    match (parent.and_then(mount_of), mount_of(child.as_fd())) {
        (Some(parent), Some(child)) => parent != child,
        _ => true,
    }
}

/// Source metadata carried over to the copy.
#[derive(Clone, Copy)]
struct SrcMeta {
    kind: EntryKind,
    size: u64,
    mode: Option<u32>,
    modified: Option<std::time::SystemTime>,
}

fn origin_stat(origin: Origin<'_>, sv: &dyn Vfs, src: &VPath) -> Result<SrcMeta> {
    match origin {
        Origin::Vfs(_) => sv.stat(src).map(|entry| SrcMeta {
            kind: entry.kind,
            size: entry.size,
            mode: entry.mode,
            modified: entry.modified,
        }),
        #[cfg(target_os = "linux")]
        Origin::Handle { dir, name } => {
            use rustix::fs::{statat, AtFlags, FileType};
            let stat = statat(dir, name, AtFlags::SYMLINK_NOFOLLOW)
                .map_err(|error| errno_error("Datei-Information lesen", src, error))?;
            let (kind, size) = match FileType::from_raw_mode(stat.st_mode as _) {
                FileType::Directory => (EntryKind::Dir, 0),
                FileType::Symlink => (EntryKind::Symlink, 0),
                _ => (EntryKind::File, stat.st_size as u64),
            };
            let modified = u64::try_from(stat.st_mtime)
                .ok()
                .map(|secs| {
                    std::time::UNIX_EPOCH
                        + std::time::Duration::new(secs, stat.st_mtime_nsec as u32)
                })
                .or_else(|| {
                    // Before 1970: seconds negative, nanoseconds still count forward.
                    let before = std::time::UNIX_EPOCH.checked_sub(
                        std::time::Duration::from_secs(stat.st_mtime.unsigned_abs()),
                    )?;
                    Some(before + std::time::Duration::from_nanos(stat.st_mtime_nsec as u64))
                });
            Ok(SrcMeta {
                kind,
                size,
                mode: Some(stat.st_mode as u32),
                modified,
            })
        }
    }
}

fn origin_read_link(origin: Origin<'_>, sv: &dyn Vfs, src: &VPath) -> Result<std::ffi::OsString> {
    match origin {
        Origin::Vfs(_) => sv.read_link(src).map(Into::into),
        #[cfg(target_os = "linux")]
        Origin::Handle { dir, name } => rustix::fs::readlinkat(dir, name, Vec::new())
            .map(|target| std::os::unix::ffi::OsStringExt::from_vec(target.into_bytes()))
            .map_err(|error| errno_error("Linkziel lesen", src, error)),
    }
}

/// A source reader and, for local sources, a second handle on the very same open file.
type OpenSource = (Box<dyn Read + Send>, Option<std::fs::File>);

fn origin_look(origin: Origin<'_>, sv: &dyn Vfs, src: &VPath) -> Result<Seen> {
    match origin {
        Origin::Vfs(_) => look(sv, src),
        #[cfg(target_os = "linux")]
        Origin::Handle { dir, name } => look_at(dir, name, src),
    }
}

fn origin_open_read(origin: Origin<'_>, sv: &dyn Vfs, src: &VPath) -> Result<OpenSource> {
    match origin {
        Origin::Vfs(_) => Ok((sv.open_read(src)?, None)),
        #[cfg(target_os = "linux")]
        Origin::Handle { dir, name } => {
            use rustix::fs::{fstat, openat, FileType, Mode, OFlags};
            // NONBLOCK: a file swapped for a FIFO must not hang the job.
            let fd = openat(
                dir,
                name,
                OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK,
                Mode::empty(),
            )
            .map_err(|error| errno_error("Datei öffnen", src, error))?;
            let stat = fstat(&fd).map_err(|error| errno_error("Datei öffnen", src, error))?;
            match FileType::from_raw_mode(stat.st_mode as _) {
                FileType::RegularFile => {
                    let file = std::fs::File::from(fd);
                    let handle = file.try_clone().ok();
                    Ok((Box::new(file), handle))
                }
                FileType::Directory => Err(Error::IsADirectory(src.path().to_path_buf())),
                _ => Err(Error::InvalidPath(
                    "Der Quelleneintrag wurde während des Kopierens ausgetauscht".into(),
                )),
            }
        }
    }
}

/// Like `origin_open_read`, starting at `offset` (continuing a partial copy).
fn origin_open_read_from(
    origin: Origin<'_>,
    sv: &dyn Vfs,
    src: &VPath,
    offset: u64,
) -> Result<OpenSource> {
    if offset == 0 {
        return origin_open_read(origin, sv, src);
    }
    match origin {
        Origin::Vfs(_) => Ok((sv.open_read_from(src, offset)?, None)),
        #[cfg(target_os = "linux")]
        Origin::Handle { .. } => {
            let (mut reader, handle) = origin_open_read(origin, sv, src)?;
            let skipped = std::io::copy(&mut reader.by_ref().take(offset), &mut std::io::sink())
                .map_err(|e| crate::error::from_io("Datei lesen", src.path(), e))?;
            if skipped != offset {
                return Err(Error::SizeMismatch(src.path().to_path_buf()));
            }
            Ok((reader, handle))
        }
    }
}

#[cfg(target_os = "linux")]
fn list_handle(handle: &rustix::fd::OwnedFd, shown: &VPath) -> Result<Vec<SourceChild>> {
    use rustix::fs::FileType;
    use std::os::unix::ffi::OsStrExt;
    let to_error =
        |error: std::io::Error| crate::error::from_io("Ordner auflisten", shown.path(), error);
    let dir = rustix::fs::Dir::read_from(handle)
        .map_err(|error| to_error(std::io::Error::from(error)))?;
    let mut children = Vec::new();
    for item in dir {
        let item = item.map_err(|error| to_error(std::io::Error::from(error)))?;
        let raw = item.file_name().to_bytes();
        if raw == b"." || raw == b".." {
            continue;
        }
        let os_name = std::ffi::OsStr::from_bytes(raw).to_os_string();
        let kind = match item.file_type() {
            FileType::Directory => Some(EntryKind::Dir),
            FileType::Symlink => Some(EntryKind::Symlink),
            FileType::Unknown => None,
            _ => Some(EntryKind::File),
        };
        let name = os_name.to_string_lossy().into_owned();
        let error =
            (os_name.to_str().is_none()).then(|| "Der Name ist kein gültiges Unicode".to_string());
        children.push(SourceChild {
            name,
            os_name,
            kind,
            error,
        });
    }
    Ok(children)
}

fn decide(
    src_vfs: &dyn Vfs,
    dst_vfs: &dyn Vfs,
    src: &VPath,
    dst: &VPath,
    resolver: Option<&dyn ConflictResolver>,
    report: &mut OpReport,
    job: &JobHandle,
) -> std::result::Result<Option<(VPath, bool)>, (VPath, Error)> {
    let dest = match dst_vfs.stat(dst) {
        Ok(entry) => entry,
        Err(Error::NotFound(_)) => return Ok(Some((dst.clone(), false))),
        Err(e) => {
            return Err((dst.clone(), e));
        }
    };
    if job.reviewed.is_some() && job.replacing.as_ref().map(|r| &r.0) != Some(dst) {
        report.skipped.push(src.clone());
        return Ok(None);
    }
    let source = match src_vfs.stat(src) {
        Ok(entry) => entry,
        Err(e) => {
            return Err((src.clone(), e));
        }
    };
    if source.kind == EntryKind::Dir && dest.kind == EntryKind::Dir {
        return Ok(Some((dst.clone(), false)));
    }
    let source_kind = source.kind;
    let dest_kind = dest.kind;
    let resolution = resolver
        .map(|r| {
            r.resolve(&Conflict {
                source,
                destination: dest,
                source_path: src.clone(),
                destination_path: dst.clone(),
            })
        })
        .unwrap_or(Resolution::Skip);
    Ok(match resolution {
        Resolution::Skip | Resolution::SkipAll => {
            report.skipped.push(src.clone());
            job.emit(ProgressEvent::ItemSkipped(src.clone()));
            None
        }
        Resolution::Cancel => {
            report.cancelled = true;
            // Stop the siblings too, and keep a move from treating the rest as complete.
            job.cancel();
            None
        }
        Resolution::KeepBoth | Resolution::KeepBothAll => {
            let name = match keep_both_name(
                dst.path()
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .as_ref(),
                |n| match dst.sibling(n) {
                    // Only a clear "not there" frees a name; any other answer counts as taken.
                    Ok(candidate) => !matches!(dst_vfs.stat(&candidate), Err(Error::NotFound(_))),
                    Err(_) => true,
                },
            ) {
                Ok(v) => v,
                Err(e) => {
                    return Err((dst.clone(), e));
                }
            };
            Some((dst.sibling(&name).map_err(|e| (dst.clone(), e))?, false))
        }
        Resolution::Overwrite | Resolution::OverwriteAll if source_kind != dest_kind => {
            return Err((dst.clone(), Error::Exists(dst.path().to_path_buf())));
        }
        Resolution::Overwrite | Resolution::OverwriteAll => {
            match replaces_itself(src_vfs, dst_vfs, src, dst, job) {
                Ok(None) => Some((dst.clone(), true)),
                // The same content is already there: a copy has nothing to do, a move must
                // not delete what may be the only version.
                Ok(Some(Error::MaybeSameEntry)) if !job.moving => {
                    report.skipped.push(src.clone());
                    job.emit(ProgressEvent::ItemSkipped(src.clone()));
                    None
                }
                Ok(Some(error)) | Err(error) => return Err((src.clone(), error)),
            }
        }
    })
}

pub fn copy(
    src_vfs: &dyn Vfs,
    sources: &[VPath],
    dst_vfs: &dyn Vfs,
    dst_dir: &VPath,
    resolver: Option<&dyn ConflictResolver>,
    job: &JobHandle,
) -> OpReport {
    if dst_vfs.is_read_only() {
        return reject_read_only(sources, job);
    }
    let mut report = OpReport::default();
    let remembered = RememberAll::new(resolver);
    let resolver = resolver.map(|_| &remembered as &dyn ConflictResolver);
    for src in sources {
        if job.checkpoint() {
            report.cancelled = true;
            break;
        }
        if job.search_ids.as_ref().is_some_and(|ids| {
            ids.get(src)
                .is_none_or(|id| !transfer::matches_search(src_vfs, src, id))
        }) {
            report.skipped.push(src.clone());
            report.warnings.push((src.clone(), "sourceChanged".into()));
            job.emit(ProgressEvent::ItemSkipped(src.clone()));
            continue;
        }
        let source = match retry_io(job, src, || src_vfs.stat(src)) {
            Ok(v) => v,
            Err(e) => {
                failed(&mut report, src, e, job);
                report.cancelled |= job.is_cancelled();
                continue;
            }
        };
        if let Some(error) = source_destination_error(src, dst_dir) {
            failed(&mut report, src, error, job);
            continue;
        }
        let dst = match join(dst_dir, &source.name) {
            Ok(v) => v,
            Err(e) => {
                failed(&mut report, src, e, job);
                report.cancelled |= job.is_cancelled();
                continue;
            }
        };
        copy_one(src_vfs, src, dst_vfs, &dst, resolver, job, &mut report);
    }
    report
}

/// Copies every source next to itself under a free name (`name_copy`, `name_copy2`, ...),
/// without asking. The name is chosen by looking at the folder; should another process
/// create it in between, the copy meets a conflict that is answered with "skip" (no resolver),
/// so an existing file is never overwritten. Folders are copied the same way as in `copy`.
pub fn duplicate(vfs: &dyn Vfs, sources: &[VPath], job: &JobHandle) -> OpReport {
    if vfs.is_read_only() {
        return reject_read_only(sources, job);
    }
    let mut report = OpReport::default();
    for src in sources {
        if job.checkpoint() {
            report.cancelled = true;
            break;
        }
        match duplicate_target(vfs, src, job, |_| false) {
            Ok(dst) => copy_one(vfs, src, vfs, &dst, None, job, &mut report),
            Err(Error::Cancelled) => {
                report.cancelled = true;
                break;
            }
            Err(error) => failed(&mut report, src, error, job),
        }
    }
    report
}

pub fn duplicate_checked(
    vfs: &dyn Vfs,
    sources: &[VPath],
    job: &JobHandle,
    profile: impl Fn(&VPath) -> NameProfile,
) -> OpReport {
    let compatible: Vec<_> = sources
        .iter()
        .filter(|src| {
            src.parent()
                .is_some_and(|parent| profile(&parent) == NameProfile::Compatible)
        })
        .cloned()
        .collect();
    if compatible.is_empty() {
        return duplicate(vfs, sources, job);
    }
    if vfs.is_read_only() {
        return reject_read_only(sources, job);
    }
    let mut report = OpReport::default();
    let mut generated_problems = Vec::new();
    let mut reservations = std::collections::HashSet::new();
    let mut pairs = Vec::new();
    for src in sources {
        let parent = src.parent().expect("non-root source");
        let compatible = profile(&parent) == NameProfile::Compatible;
        let key = |name: &str| {
            (
                parent.clone(),
                if compatible {
                    name.to_lowercase()
                } else {
                    name.to_owned()
                },
            )
        };
        let dst = match duplicate_target(vfs, src, job, |name| reservations.contains(&key(name))) {
            Ok(dst) => dst,
            Err(error) => {
                if job.is_cancelled() {
                    report.cancelled = true;
                    return report;
                }
                failed(&mut report, src, error, job);
                continue;
            }
        };
        let name = dst
            .path()
            .file_name()
            .and_then(|name| name.to_str())
            .expect("generated name");
        reservations.insert(key(name));
        if compatible {
            if let Some(issue) = name_issue(name, NameProfile::Compatible) {
                generated_problems.push((dst.clone(), issue));
            }
        }
        pairs.push((src, dst, compatible));
    }
    // Scan roots independently because duplicating writes into each source's parent.
    let compatible: Vec<_> = pairs
        .iter()
        .filter(|(_, _, compatible)| *compatible)
        .map(|(src, _, _)| (*src).clone())
        .collect();
    let mut scan = scan_names_inner(
        vfs,
        &compatible,
        NameProfile::Compatible,
        NAME_SCAN_LIMITS,
        job,
        false,
    );
    scan.problem_count += generated_problems.len();
    let available = NAME_SCAN_LIMITS.1.saturating_sub(scan.problems.len());
    scan.problems
        .extend(generated_problems.into_iter().take(available));
    scan.incomplete |= scan.problem_count > NAME_SCAN_LIMITS.1;
    if scan.rejected(job) {
        let mut rejection = scan.into_failure(job).expect("rejected scan");
        rejection.failed.extend(report.failed);
        return rejection;
    }
    let checked = job.with_checked_names(scan);
    for (src, dst, compatible) in pairs {
        if job.checkpoint() {
            report.cancelled = true;
            break;
        }
        copy_one(
            vfs,
            src,
            vfs,
            &dst,
            None,
            if compatible { &checked } else { job },
            &mut report,
        );
    }
    report
}

fn duplicate_target(
    vfs: &dyn Vfs,
    src: &VPath,
    job: &JobHandle,
    reserved: impl Fn(&str) -> bool,
) -> Result<VPath> {
    let source = retry_io(job, src, || vfs.stat(src))?;
    let mut probe_error = None;
    let dst = crate::names::copy_name(&source.name, source.kind == EntryKind::Dir, |name| {
        if probe_error.is_some() {
            return false;
        }
        if job.checkpoint() {
            probe_error = Some(Error::Cancelled);
            return false;
        }
        if reserved(name) {
            return true;
        }
        match src.sibling(name) {
            Ok(candidate) => match vfs.stat(&candidate) {
                Ok(_) => true,
                Err(Error::NotFound(_)) => false,
                Err(error) => {
                    probe_error = Some(error);
                    false
                }
            },
            Err(_) => true,
        }
    })?;
    if let Some(error) = probe_error {
        return Err(error);
    }
    src.sibling(&dst)
}

struct RememberAll<'a> {
    inner: Option<&'a dyn ConflictResolver>,
    remembered: std::sync::Mutex<Option<Resolution>>,
}
impl<'a> RememberAll<'a> {
    fn new(inner: Option<&'a dyn ConflictResolver>) -> Self {
        Self {
            inner,
            remembered: std::sync::Mutex::new(None),
        }
    }
}
impl ConflictResolver for RememberAll<'_> {
    fn resolve(&self, conflict: &Conflict) -> Resolution {
        let mut remembered = self.remembered.lock_unpoisoned();
        if let Some(choice) = *remembered {
            return choice;
        }
        let choice = self
            .inner
            .map(|inner| inner.resolve(conflict))
            .unwrap_or(Resolution::Skip);
        *remembered = match choice {
            Resolution::OverwriteAll => Some(Resolution::Overwrite),
            Resolution::SkipAll => Some(Resolution::Skip),
            Resolution::KeepBothAll => Some(Resolution::KeepBoth),
            _ => None,
        };
        choice
    }
}
fn copy_one(
    sv: &dyn Vfs,
    src: &VPath,
    dv: &dyn Vfs,
    dest: &VPath,
    resolver: Option<&dyn ConflictResolver>,
    job: &JobHandle,
    report: &mut OpReport,
) {
    report.copy_root = None;
    report.nested = false;
    #[cfg(target_os = "linux")]
    let origin = if sv.is_local() {
        Origin::Handle {
            dir: rustix::fs::CWD,
            name: src.path(),
        }
    } else {
        Origin::Vfs(std::marker::PhantomData)
    };
    #[cfg(not(target_os = "linux"))]
    let origin = Origin::Vfs(std::marker::PhantomData);
    copy_one_attempt(sv, origin, src, dv, dest, resolver, job, report, 0);
}

/// Carries modification time and permissions of the source over to the finished copy.
/// Only the lower 0o777 bits are taken: setuid/setgid/sticky on a fresh copy would hand
/// the copier's new file special powers the user did not ask for (like plain `cp`).
/// Failures never fail the copy: they become a warning for that item. A Vfs without
/// support (`Unsupported`) is expected for non-local back ends and stays silent, so a
/// large copy does not flood the report with one identical warning per file.
fn preserve_metadata(
    dv: &dyn Vfs,
    target: &VPath,
    mode: Option<u32>,
    modified: Option<std::time::SystemTime>,
    report: &mut OpReport,
) {
    if mode.is_none() && modified.is_none() {
        return;
    }
    match dv.set_metadata(target, mode.map(|m| m & 0o777), modified) {
        Ok(()) | Err(Error::Unsupported(_)) => {}
        Err(e) => report.warnings.push((
            target.clone(),
            format!("Rechte oder Änderungszeit konnten nicht übernommen werden: {e}"),
        )),
    }
}

#[allow(clippy::too_many_arguments)]
fn copy_one_attempt(
    sv: &dyn Vfs,
    origin: Origin<'_>,
    src: &VPath,
    dv: &dyn Vfs,
    dest: &VPath,
    resolver: Option<&dyn ConflictResolver>,
    job: &JobHandle,
    report: &mut OpReport,
    retries: u8,
) {
    loop {
        let Err((path, error)) =
            copy_one_inner(sv, origin, src, dv, dest, resolver, job, report, retries)
        else {
            return;
        };
        if job.is_cancelled() {
            report.cancelled = true;
            return;
        }
        if report.nested {
            // Neither a retry nor a decision changes that.
            failed(report, &path, error, job);
            return;
        }
        match job
            .error_resolver
            .as_ref()
            .map(|r| r.resolve(&path, &error))
        {
            Some(ErrorDecision::Retry) => continue,
            Some(ErrorDecision::Abort) => {
                job.cancel();
                report.cancelled = true;
                return;
            }
            _ => {
                failed(report, &path, error, job);
                return;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn copy_one_inner(
    sv: &dyn Vfs,
    origin: Origin<'_>,
    src: &VPath,
    dv: &dyn Vfs,
    dest: &VPath,
    resolver: Option<&dyn ConflictResolver>,
    job: &JobHandle,
    report: &mut OpReport,
    retries: u8,
) -> std::result::Result<(), (VPath, Error)> {
    if job.checkpoint() {
        report.cancelled = true;
        return Ok(());
    }
    let stat = || origin_stat(origin, sv, src).map_err(|e| (src.clone(), e));
    let source = stat()?;
    let (target, replace) = match decide(sv, dv, src, dest, resolver, report, job)? {
        Some(v) => v,
        None => {
            // A skipped folder is never visited by copy_dir. It may contain the
            // destination itself, in which case even copied siblings must stay.
            if job.moving && source.kind == EntryKind::Dir && !report.cancelled {
                check_copy_child(sv, dv, src, report, job, None)?;
            }
            return Ok(());
        }
    };
    // Overwrite and Keep Both may have waited while the source was replaced or restricted.
    let SrcMeta {
        kind: entry_kind,
        size: entry_size,
        mode: source_mode,
        modified: source_modified,
    } = if replace || target != *dest {
        stat()?
    } else {
        source
    };
    let existing = dv.stat(&target).ok();
    if job.reviewed.is_some()
        && existing.is_some()
        && job.replacing.as_ref().map(|r| &r.0) != Some(&target)
    {
        report.skipped.push(src.clone());
        return Ok(());
    }
    if job.checked_names.is_some() && job.reviewed != Some(NameProfile::Standard) {
        let name = target
            .path()
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| (src.clone(), Error::NameScanIncomplete))?;
        if let Some(issue) = name_issue(name, NameProfile::Compatible) {
            return Err((
                src.clone(),
                Error::NameRejected {
                    name: name.to_owned(),
                    issue,
                },
            ));
        }
    }
    let env = CopyEnv {
        sv,
        dv,
        resolver,
        job,
    };
    let item = CopyItem {
        origin,
        src,
        dest,
        target: &target,
        replace,
        size: entry_size,
        mode: source_mode,
        modified: source_modified,
        retries,
    };
    let completed = if entry_kind == EntryKind::Dir {
        copy_dir(&env, &item, existing.is_none(), report)?
    } else if entry_kind == EntryKind::Symlink {
        copy_symlink(&env, &item, report)?
    } else {
        copy_file(&env, &item, report)?
    };
    if !completed {
        return Ok(());
    }
    report.replaced |= replace;
    if existing.is_none() {
        // A file is recorded by `copy_file`, which knows the time it has set.
        if target.scheme().is_server() && entry_kind != EntryKind::File {
            report
                .remote_created
                .push((target.clone(), entry_kind, entry_size, None));
        }
        report.created.push((src.clone(), target));
    }
    if entry_kind == EntryKind::Dir {
        report.copied_dirs.push(src.clone());
    }
    if !job.moving {
        job.record_done(src);
    }
    report.done.push(src.clone());
    job.emit(ProgressEvent::ItemDone(src.clone()));
    Ok(())
}

/// What the per-kind copy phases of `copy_one_inner` share.
#[derive(Clone, Copy)]
struct CopyEnv<'a> {
    sv: &'a dyn Vfs,
    dv: &'a dyn Vfs,
    resolver: Option<&'a dyn ConflictResolver>,
    job: &'a JobHandle,
}

/// The item being copied, after its source was stat'ed and its destination decided.
#[derive(Clone, Copy)]
struct CopyItem<'a> {
    origin: Origin<'a>,
    src: &'a VPath,
    dest: &'a VPath,
    target: &'a VPath,
    replace: bool,
    size: u64,
    mode: Option<u32>,
    modified: Option<std::time::SystemTime>,
    retries: u8,
}

/// Directory phase of `copy_one_inner`. `Ok(false)` means the item ended early (cancelled or
/// handled) and must not be recorded as done.
fn copy_dir(
    env: &CopyEnv<'_>,
    item: &CopyItem<'_>,
    created_dir: bool,
    report: &mut OpReport,
) -> std::result::Result<bool, (VPath, Error)> {
    let CopyEnv {
        sv,
        dv,
        resolver,
        job,
    } = *env;
    let CopyItem {
        origin,
        src,
        target,
        mode: source_mode,
        modified: source_modified,
        ..
    } = *item;
    #[cfg(not(target_os = "linux"))]
    let _ = origin;
    // The handle stays open until this directory is finished; children are opened
    // relative to it.
    #[cfg(target_os = "linux")]
    let handle = match origin {
        Origin::Handle { dir, name } => match open_directory_at(dir, name, src) {
            // A move takes nothing out of another drive that is mounted inside the folder.
            // The chosen entry itself is named from the root, not from its parent; what the
            // user chose may be a mount, what an undo brings back was never one.
            Ok(handle)
                if job.moving
                    && match name.is_relative() {
                        true => other_mount(Some(dir), &handle),
                        false => job.restoring && other_mount(None, &handle),
                    } =>
            {
                return Err((src.clone(), Error::MountPoint(src.path().into())));
            }
            Ok(handle) => Some(handle),
            Err(error) => {
                return Err((src.clone(), error));
            }
        },
        Origin::Vfs(_) => None,
    };
    // A folder that is merged into itself must stay, also when it holds nothing that would
    // be refused. Without an answer it stays as well: the move then gives no proof for it.
    let merged = match job.moving && !created_dir {
        true => same_folder(sv, dv, src, target, job).unwrap_or(Alias::Unknown),
        false => Alias::No,
    };
    if merged == Alias::Yes {
        return Err((src.clone(), Error::SameEntry));
    }
    if created_dir {
        if let Err(e) = dv.mkdir_like(target, source_mode) {
            return Err((target.clone(), e));
        }
        job.record_change(target);
        if target.scheme() == Scheme::Local {
            report
                .created_dirs
                .push(crate::vfs::CreatedDir::capture(target.clone()));
        }
    }
    match report.copy_root.clone().filter(|(chosen, _)| chosen != src) {
        None => report.copy_root = Some((src.clone(), target.clone())),
        Some((_, root)) => match is_own_copy(sv, dv, src, &root, target, created_dir, job) {
            Ok(false) => {}
            Ok(true) => {
                report.nested = true;
                return Err((src.clone(), Error::DestinationInsideSource));
            }
            Err(error) => return Err((src.clone(), error)),
        },
    }
    let list_result: Result<Vec<SourceChild>> = if let Some(checked) = &job.checked_names {
        // A newly created copy cannot be in the preflight list. Probe just its name
        // without adding any unchecked children to the transfer.
        check_copy_child(sv, dv, src, report, job, Some(checked))?;
        checked.get(src).cloned().ok_or(Error::NameScanIncomplete)
    } else {
        #[cfg(target_os = "linux")]
        let from_handle = handle.as_ref().map(|handle| list_handle(handle, src));
        #[cfg(not(target_os = "linux"))]
        let from_handle: Option<Result<Vec<SourceChild>>> = None;
        match from_handle {
            Some(result) => result,
            None => sv.list(src).map(|entries| {
                entries
                    .into_iter()
                    .map(|child| SourceChild {
                        os_name: child.name.clone().into(),
                        name: child.name,
                        kind: Some(child.kind),
                        error: child.error,
                    })
                    .collect()
            }),
        }
    };
    let mut children = match list_result {
        Ok(v) => v,
        Err(e) => {
            return Err((src.clone(), e));
        }
    };
    children.sort_by(|left, right| left.name.cmp(&right.name));
    for child in children {
        if let Some(message) = child.error {
            let error = Error::InvalidPath(message);
            let Some(errors) = job.error_resolver.as_ref() else {
                failed(report, src, error, job);
                continue;
            };
            let path = join(src, &child.name).map_err(|e| (src.clone(), e))?;
            match errors.resolve(&path, &error) {
                ErrorDecision::Skip => {
                    failed(report, &path, error, job);
                    continue;
                }
                ErrorDecision::Abort => {
                    job.cancel();
                    report.cancelled = true;
                    return Ok(false);
                }
                // Re-read this child's metadata below; a failed listing must not
                // permanently hide a file whose permissions have since been fixed.
                ErrorDecision::Retry => {}
            }
        }
        #[cfg(target_os = "linux")]
        let child_origin = match handle.as_ref() {
            Some(handle) => Origin::Handle {
                dir: std::os::fd::AsFd::as_fd(handle),
                name: std::path::Path::new(&child.os_name),
            },
            None => Origin::Vfs(std::marker::PhantomData),
        };
        #[cfg(not(target_os = "linux"))]
        let child_origin = Origin::Vfs(std::marker::PhantomData);
        match (join(src, &child.name), join(target, &child.name)) {
            (Ok(sp), Ok(dp)) => match origin_stat(child_origin, sv, &sp) {
                Ok(SrcMeta { kind: current, .. })
                    if child.kind.is_some_and(|kind| kind != current) =>
                {
                    failed(
                        report,
                        &sp,
                        Error::InvalidPath(
                            "Der Quelleneintrag wurde während des Kopierens ausgetauscht".into(),
                        ),
                        job,
                    );
                }
                Ok(_) => copy_one_attempt(sv, child_origin, &sp, dv, &dp, resolver, job, report, 0),
                Err(_) => {
                    copy_one_attempt(sv, child_origin, &sp, dv, &dp, resolver, job, report, 0)
                }
            },
            (Err(e), _) | (_, Err(e)) => failed(report, src, e, job),
        }
        if report.nested {
            return Ok(false);
        }
        if job.checkpoint() {
            report.cancelled = true;
            return Ok(false);
        }
    }
    // Only after the content: creating children changes the folder time, and a
    // read-only folder would block them. A merged, already existing destination
    // folder keeps its own time and mode.
    if created_dir {
        preserve_metadata(dv, target, source_mode, source_modified, report);
    }
    if merged == Alias::Unknown {
        report.unsure_dirs.push(src.clone());
    }
    if job.moving && merged == Alias::No {
        #[cfg(target_os = "linux")]
        let source = match &handle {
            Some(handle) => Id::of(handle).map(Seen::Local),
            None => look(sv, src).ok(),
        };
        #[cfg(not(target_os = "linux"))]
        let source = look(sv, src).ok();
        // On a server the name may lead to something else by now.
        let source = source.filter(Seen::is_dir);
        if let (Some(source), Some(seen)) = (source, look(dv, target).ok().filter(Seen::is_dir)) {
            report.prove(src, source, target, seen, true);
        }
    }
    Ok(true)
}

/// Symlink phase of `copy_one_inner`.
fn copy_symlink(
    env: &CopyEnv<'_>,
    item: &CopyItem<'_>,
    report: &mut OpReport,
) -> std::result::Result<bool, (VPath, Error)> {
    let CopyEnv { sv, dv, job, .. } = *env;
    let CopyItem {
        origin,
        src,
        target,
        replace,
        ..
    } = *item;
    let link = match origin_read_link(origin, sv, src) {
        Ok(v) => v,
        Err(e) => {
            return Err((src.clone(), e));
        }
    };
    if !sv.is_local() && !link.to_str().is_some_and(archive_link_is_safe) {
        // Never create a link from an archive that could point out of the copied tree.
        report.skipped.push(src.clone());
        report.warnings.push((
            src.clone(),
            "Verknüpfung aus dem Archiv übersprungen: das Ziel ist nicht sicher relativ".into(),
        ));
        job.emit(ProgressEvent::ItemSkipped(src.clone()));
        return Ok(false);
    }
    if replace {
        return Err((target.clone(), Error::Exists(target.path().to_path_buf())));
    }
    let source = job
        .moving
        .then(|| origin_look(origin, sv, src).ok())
        .flatten();
    let created = if dv.is_local() {
        // Link targets are bytes, not necessarily text.
        std::os::unix::fs::symlink(&link, target.path())
            .map_err(|e| crate::error::from_io("Link anlegen", target.path(), e))
    } else {
        link.to_str()
            .ok_or_else(|| Error::LinkTargetUnsupported(src.path().to_path_buf()))
            .and_then(|link| dv.create_symlink(link, target))
    };
    if let Err(e) = created {
        return Err((target.clone(), e));
    }
    job.record_change(target);
    // A link swapped after it was read shows another target here than on the copy.
    if let Some((source, seen)) = source.zip(look(dv, target).ok()) {
        if source.link_text() == seen.link_text() {
            report.prove(src, source, target, seen, true);
        }
    }
    Ok(true)
}

/// Regular-file phase of `copy_one_inner`.
fn copy_file(
    env: &CopyEnv<'_>,
    item: &CopyItem<'_>,
    report: &mut OpReport,
) -> std::result::Result<bool, (VPath, Error)> {
    let CopyEnv {
        sv,
        dv,
        resolver,
        job,
    } = *env;
    let CopyItem {
        origin,
        src,
        dest,
        target,
        replace,
        size: entry_size,
        mode: source_mode,
        modified: source_modified,
        retries,
    } = *item;
    let mode = if replace {
        WriteMode::Replace
    } else {
        WriteMode::NoReplace
    };
    // A server target keeps a partial file that a later copy of the same unchanged source
    // continues; everything else (local, and replacing) is written the plain way.
    let resumed = if !replace && dv.remote_endpoint().is_some() {
        let identity = SourceIdentity::new(src, entry_size, source_modified);
        match dv.create_write_resumable(target, identity) {
            Ok(resumable) => Some(resumable),
            Err(Error::Unsupported(_)) => None,
            Err(e) => {
                return Err((target.clone(), e));
            }
        }
    } else {
        None
    };
    let (mut output, start): (Box<dyn WriteFinish>, u64) = match resumed {
        Some(resumable) => (resumable.writer, resumable.existing_len),
        None => match dv.create_write(target, mode) {
            Ok(v) => (v, 0),
            Err(e) => {
                return Err((target.clone(), e));
            }
        },
    };
    // A move deletes the source afterwards, so what arrived is always read once more.
    let hashing = job.verify == VerifyMode::Sha256 || job.moving;
    let mut digest = Sha256::new();
    // Without a handle the state has to be known before the first byte is requested.
    let before_open = (job.moving && !sv.is_local())
        .then(|| look_source(sv, src).ok())
        .flatten();
    let (mut input, handle) =
        match origin_open_read_from(origin, sv, src, if hashing { 0 } else { start }) {
            Ok(v) => v,
            Err(e) => {
                return Err((src.clone(), e));
            }
        };
    let source_seen = || match &handle {
        Some(file) => Id::of(file).map(Seen::Local),
        None if sv.is_local() => None,
        None => look_source(sv, src).ok(),
    };
    let before = match &handle {
        Some(_) if job.moving => source_seen(),
        _ => before_open,
    };
    #[cfg(test)]
    if let Some(hook) = crate::safe_remove::HOOKS.with_borrow(|hooks| hooks.reading.clone()) {
        hook(src);
    }
    // Asked now: a change in the same tick could also hit what has already been read.
    let settled = !matches!(&before, Some(Seen::Local(id)) if !id.settled());
    // A non-local source (a server or plugin) could advertise one size and then stream an
    // arbitrarily long body, filling the destination through the staging file before the
    // post-copy size check runs. Cap the reader at the advertised length plus one byte: the
    // staging file can never exceed the advertised size, and the `copied != entry_size` check
    // below still rejects both over- and under-delivery.
    if !sv.is_local() {
        let remaining = if hashing {
            entry_size
        } else {
            entry_size.saturating_sub(start)
        };
        input = Box::new(input.take(remaining.saturating_add(1)));
    }
    let mut buf = vec![0u8; 1024 * 1024];
    let mut copied = if hashing { 0 } else { start };
    loop {
        if job.checkpoint() {
            report.cancelled = true;
            return Ok(false);
        }
        match input.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if hashing {
                    digest.update(&buf[..n]);
                }
                let skip = start.saturating_sub(copied).min(n as u64) as usize;
                if let Err(e) = output.write_all(&buf[skip..n]) {
                    return Err((
                        target.clone(),
                        crate::error::from_io("Datei schreiben", target.path(), e),
                    ));
                }
                copied += n as u64;
                job.emit(ProgressEvent::BytesCopied {
                    path: src.clone(),
                    bytes: copied,
                    total_bytes: if hashing {
                        entry_size.saturating_mul(2)
                    } else {
                        entry_size
                    },
                });
            }
            Err(e) => {
                return Err((
                    src.clone(),
                    crate::error::from_io("Datei lesen", src.path(), e),
                ));
            }
        }
    }
    // Reading the copy back needs its own transfer on a server.
    drop(input);
    let verify = !(sv.is_local() && dv.is_local());
    // A source that is not a plain local file must deliver exactly the size it reported
    // (a move deletes the source afterwards); checked before the copy becomes visible.
    if !sv.is_local() && copied != entry_size {
        return Err((src.clone(), Error::SizeMismatch(src.path().to_path_buf())));
    }
    let source = before.filter(|before| source_seen().as_ref() == Some(before));
    // Before publishing: set later, the time could hide a foreign change or mark a foreign file.
    let own_time = source_modified.filter(|time| output.set_modified(*time).is_ok());
    #[cfg(test)]
    let source_mode = crate::safe_remove::HOOKS.with_borrow(|hooks| hooks.mode.or(source_mode));
    // Likewise the permissions: the content must not be more open under its name than the source.
    // If that fails, they are tried again below, which leaves a warning.
    let own_mode = dv.is_local() && source_mode.is_some_and(|mode| output.set_mode(mode).is_ok());
    // A reviewed replace may take only the file of the plan, also after a long copy. The
    // writer asks once more, as late as it can.
    let replacing = job.replacing.as_ref().filter(|(path, _)| path == target);
    let committed = match replacing {
        Some((_, seen)) => {
            output.commit_over(seen.revision(), &mut || seen.unchanged_target(dv, target))
        }
        None => output.commit(),
    };
    if let Err(e) = committed {
        drop(output);
        if matches!(e, Error::Exists(_)) && replacing.is_none() && retries < 5 {
            copy_one_attempt(
                sv,
                origin,
                src,
                dv,
                dest,
                resolver,
                job,
                report,
                retries + 1,
            );
        } else {
            return Err((target.clone(), e));
        }
        return Ok(false);
    }
    job.record_change(target);
    // From here on the name leads to a file of this job, proven or not.
    if let Some(id) = output.handle().filter(|_| dv.is_local()).and_then(Id::of) {
        report.written.insert(target.clone(), id.inode());
    }
    if verify && !hashing {
        match dv.stat(target) {
            Ok(written) if written.size == copied => {}
            Ok(_) => {
                return Err((
                    target.clone(),
                    Error::SizeMismatch(target.path().to_path_buf()),
                ));
            }
            Err(e) => {
                return Err((target.clone(), e));
            }
        }
    }
    #[cfg(test)]
    if let Some(hook) = crate::safe_remove::HOOKS.with_borrow(|hooks| hooks.published.clone()) {
        hook(target);
    }
    let source_mode = source_mode.filter(|_| !own_mode);
    let modified = source_modified.filter(|_| own_time.is_none());
    // A local copy is read through its handle, so its attributes come first and nothing set
    // later can hide a change. Elsewhere the copy is read by name, which the mode of the
    // source may forbid to the user who now owns it; there the attributes come last.
    let by_handle = dv.is_local() && output.handle().is_some();
    if by_handle {
        preserve_metadata(dv, target, source_mode, modified, report);
    }
    // What the name leads to while its content is read; a move needs it unchanged afterwards.
    let state = || -> Option<(Seen, Option<String>)> {
        if dv.is_local() {
            let id = output.handle().and_then(Id::of)?;
            Some((Seen::Local(id), None))
        } else {
            Some((look(dv, target).ok()?, dv.change_tag(target).ok()?))
        }
    };
    let mut seen = None;
    let mut unsettled = false;
    if hashing {
        // Read only now: a change hidden behind the attributes set above, or a foreign file
        // that got them, shows in the content.
        let before = job.moving.then(state).flatten();
        // A later change in the same tick as our own last one would leave no trace. Waiting
        // for the next tick takes up to 10 ms a file; a small local source is cheaper to
        // compare once more before it goes, if its copy can be opened for that.
        unsettled = matches!(&before, Some((Seen::Local(id), _)) if {
            let wait = !sv.is_local() || copied > 1 << 20 || !id.owner_reads();
            !id.past_its_tick(wait)
        });
        let result = (|| -> Result<()> {
            let mut reader: Box<dyn Read + '_> = match output.handle().filter(|_| dv.is_local()) {
                // The written file itself, whatever its name leads to by now.
                Some(file) => Box::new(crate::safe_remove::FromStart::new(file)),
                None => dv.open_read(target)?,
            };
            let mut actual = Sha256::new();
            let mut checked = 0;
            loop {
                if job.checkpoint() {
                    return Err(Error::Cancelled);
                }
                let n = reader
                    .read(&mut buf)
                    .map_err(|e| crate::error::from_io("Prüfsumme lesen", target.path(), e))?;
                if n == 0 {
                    break;
                }
                actual.update(&buf[..n]);
                checked += n as u64;
                job.emit(ProgressEvent::BytesCopied {
                    path: src.clone(),
                    bytes: copied.saturating_add(checked),
                    total_bytes: copied.saturating_mul(2),
                });
            }
            if checked != copied {
                return Err(Error::SizeMismatch(target.path().to_path_buf()));
            }
            if digest.finalize() != actual.finalize() {
                return Err(Error::VerifyFailed);
            }
            Ok(())
        })();
        if let Err(e) = result {
            if matches!(e, Error::Cancelled) {
                report.cancelled = true;
            } else {
                return Err((target.clone(), e));
            }
            return Ok(false);
        }
        seen = before
            .filter(|before| state().as_ref() == Some(before))
            .map(|(seen, _)| seen);
    }
    if !by_handle {
        preserve_metadata(dv, target, source_mode, modified, report);
        // With a time of our own nothing but the mode has changed; without one the content
        // is compared again before the source goes.
        seen = seen.and_then(|read| {
            let (now, _) = state()?;
            (own_time.is_none() || now == read).then_some(now)
        });
    }
    if let Some(file) = output.handle().filter(|_| by_handle) {
        // The name may lead elsewhere by now; what lies there is not this copy.
        if !crate::safe_remove::names(target.path(), file) {
            let changed = Error::ChangedSincePlan(target.path().to_path_buf());
            return Err((target.clone(), changed));
        }
    }
    if !replace && target.scheme().is_server() {
        // Only content that was read back ties the file on the server to this upload.
        let own_time = own_time.filter(|_| hashing);
        let created = (target.clone(), EntryKind::File, copied, own_time);
        report.remote_created.push(created);
    }
    if let Some(source) = source {
        let own_time = own_time.and_then(whole_seconds);
        let unproven = unsettled
            || matches!(&seen, Some(Seen::Remote { modified, .. })
            if own_time.is_none() || modified.and_then(whole_seconds) != own_time);
        let size = match &seen {
            Some(Seen::Local(id)) => Some(id.size()),
            Some(Seen::Remote { size, .. }) => Some(*size),
            _ => None,
        };
        if let Some(target_seen) = seen.filter(|_| size == Some(copied)) {
            report.prove(src, source, target, target_seen, settled);
            if let Some(proof) = report.proofs.get_mut(src) {
                proof.unproven = unproven;
            }
        }
    }

    Ok(true)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MoveStrategy {
    Auto,
    ForceCopy,
}
pub fn move_(
    src_vfs: &dyn Vfs,
    sources: &[VPath],
    dst_vfs: &dyn Vfs,
    dst_dir: &VPath,
    resolver: Option<&dyn ConflictResolver>,
    job: &JobHandle,
) -> OpReport {
    move_with_strategy(
        src_vfs,
        sources,
        dst_vfs,
        dst_dir,
        resolver,
        job,
        MoveStrategy::Auto,
    )
}
pub fn move_with_strategy(
    sv: &dyn Vfs,
    sources: &[VPath],
    dv: &dyn Vfs,
    dir: &VPath,
    resolver: Option<&dyn ConflictResolver>,
    job: &JobHandle,
    strategy: MoveStrategy,
) -> OpReport {
    if sv.is_read_only() || dv.is_read_only() {
        return reject_read_only(sources, job);
    }
    let mut job = job.clone();
    job.moving = true;
    let job = &job;
    let mut report = OpReport::default();
    for src in sources {
        if job.checkpoint() {
            report.cancelled = true;
            break;
        }
        let ent = match retry_io(job, src, || sv.stat(src)) {
            Ok(e) => e,
            Err(e) => {
                failed(&mut report, src, e, job);
                report.cancelled |= job.is_cancelled();
                continue;
            }
        };
        let dst = match join(dir, &ent.name) {
            Ok(v) => v,
            Err(e) => {
                failed(&mut report, src, e, job);
                report.cancelled |= job.is_cancelled();
                continue;
            }
        };
        if (strategy == MoveStrategy::Auto || job.checked_names.is_some()) && std::ptr::eq(sv, dv) {
            if job.checked_names.is_some() {
                if let Some(error) = source_destination_error(src, dir) {
                    failed(&mut report, src, error, job);
                    continue;
                }
            }
            match retry_io(job, src, || {
                match dv.rename(src, &dst, ReplaceMode::NoReplace) {
                    Ok(()) => Ok(true),
                    Err(Error::Io { source, .. })
                        if source.kind() == std::io::ErrorKind::CrossesDevices =>
                    {
                        Ok(false)
                    }
                    Err(error) => Err(error),
                }
            }) {
                Ok(true) => {
                    job.record_done(src);
                    job.record_change(&dst);
                    report.renamed_in_place = true;
                    report.created.push((src.clone(), dst));
                    report.done.push(src.clone());
                    continue;
                }
                Ok(false) | Err(Error::Exists(_)) => {}
                Err(e) => {
                    failed(&mut report, src, e, job);
                    report.cancelled |= job.is_cancelled();
                    continue;
                }
            }
        }
        let copied = copy(sv, std::slice::from_ref(src), dv, dir, resolver, job);
        remove_copied(sv, dv, src, copied, job, &mut report);
    }
    report
}
/// Brings a moved entry back under its old name `dst`, which may be on another drive: the same
/// copy, read-back and proven removal as a move, and never a replacement. `earlier` holds the
/// proofs of a previous attempt: what that one copied is not copied again, only removed once
/// both sides are compared anew. Nothing is ever deleted at `dst`. The proofs of this attempt
/// are in the report, also for a copy it wrote without being able to prove it.
pub(crate) fn move_as(
    sv: &dyn Vfs,
    src: &VPath,
    dv: &dyn Vfs,
    dst: &VPath,
    earlier: &HashMap<VPath, Proof>,
    job: &JobHandle,
) -> OpReport {
    if sv.is_read_only() || dv.is_read_only() {
        return reject_read_only(std::slice::from_ref(src), job);
    }
    let mut job = job.clone();
    job.moving = true;
    job.restoring = true;
    let job = &job;
    let mut report = OpReport::default();
    if let Some(error) = dst
        .parent()
        .and_then(|parent| source_destination_error(src, &parent))
    {
        failed(&mut report, src, error, job);
        return report;
    }
    let mut copied = OpReport::default();
    // No resolver: whatever lies at a name is skipped, never replaced.
    copy_one(sv, src, dv, dst, None, job, &mut copied);
    let mut known = Vec::new();
    copied.skipped.retain(|path| {
        let proof = earlier.get(path).filter(|proof| !proof.source.is_dir());
        if let Some(proof) = proof {
            copied
                .proofs
                .insert(path.clone(), again(sv, dv, path, proof));
            known.push(path.clone());
        }
        proof.is_none()
    });
    // Files before the folders that hold them.
    known.append(&mut copied.done);
    copied.done = known;
    report.proofs = copied.proofs.clone();
    report.written = copied.written.clone();
    // A copy without proof (its check was cancelled, or its source changed meanwhile) stays.
    // It is this job's own file, so the next attempt compares it instead of skipping it.
    for (target, inode) in &copied.written {
        let rest = target.path().strip_prefix(dst.path()).ok();
        let source = rest.and_then(|rest| match rest.as_os_str().is_empty() {
            true => Some(src.clone()),
            false => VPath::local(src.path().join(rest)).ok(),
        });
        let Some(source) = source.filter(|source| !report.proofs.contains_key(source)) else {
            continue;
        };
        if let (Ok(seen), Ok(Seen::Local(id))) = (look(sv, &source), look(dv, target)) {
            if id.inode() == *inode {
                report.proofs.insert(
                    source,
                    Proof {
                        source: seen,
                        target: Seen::Local(id),
                        settled: false,
                        unproven: true,
                        target_path: target.clone(),
                    },
                );
            }
        }
    }
    remove_copied(sv, dv, src, copied, job, &mut report);
    report
}
/// The proof of an earlier attempt, for a file that is still the one that attempt wrote: both
/// sides as they are now, to be compared byte by byte before the source goes. They may have
/// changed alike since.
fn again(sv: &dyn Vfs, dv: &dyn Vfs, source: &VPath, earlier: &Proof) -> Proof {
    let target = &earlier.target_path;
    match (&earlier.target, look(dv, target), look(sv, source)) {
        (Seen::Local(was), Ok(Seen::Local(now)), Ok(seen)) if was.inode() == now.inode() => Proof {
            source: seen,
            target: Seen::Local(now),
            settled: false,
            unproven: true,
            target_path: target.clone(),
        },
        _ => earlier.clone(),
    }
}

/// Second half of a move by copy: removes what `copied` proves and takes over its outcome.
fn remove_copied(
    sv: &dyn Vfs,
    dv: &dyn Vfs,
    src: &VPath,
    copied: OpReport,
    job: &JobHandle,
    report: &mut OpReport,
) {
    let complete_copy = copied.failed.is_empty();
    let skipped_copy = !copied.skipped.is_empty();
    report.replaced |= copied.replaced;
    let done_start = report.done.len();
    let retained_paths = copied
        .failed
        .iter()
        .map(|(path, _)| path.clone())
        .chain(copied.skipped.iter().cloned())
        .collect::<Vec<_>>();
    report.failed.extend(copied.failed);
    report.skipped.extend(copied.skipped);
    report.warnings.extend(copied.warnings);
    report.cancelled |= copied.cancelled;
    // A partial directory copy is safe to keep, but is not enough evidence to
    // remove any part of its source tree.
    if !copied.cancelled
        && !copied.nested
        && (job.verify != VerifyMode::Sha256 || (complete_copy && !skipped_copy))
    {
        // Skipped paths need the same ancestor protection as failed copies.
        let parts = MovedParts {
            root: src,
            done: &copied.done,
            bad_paths: &retained_paths,
            unsure: &copied.unsure_dirs,
            proofs: &copied.proofs,
        };
        remove_successful_parts(sv, dv, &parts, job, report);
        // A completely moved source counts as one item.
        if complete_copy
            && !skipped_copy
            && job.checked_names.is_none()
            && report.done[done_start..].contains(src)
        {
            report.done.truncate(done_start);
            report.done.push(src.clone());
        }
    }
    let removed = &report.done[done_start..];
    let left = |source: &VPath| !left_its_place(source, removed);
    // Also a replaced file, which is not among the new ones, lies in both places now.
    let folders: std::collections::HashSet<_> = copied.copied_dirs.iter().collect();
    if copied
        .done
        .iter()
        .any(|source| !folders.contains(source) && left(source))
    {
        report.warnings.push((src.clone(), "partlyMoved".into()));
    }
    let kept = kept_copies(&copied.created, &copied.created_dirs, removed);
    report.kept_copies.extend(kept);
    let moved = copied
        .created
        .into_iter()
        .filter(|(source, _)| !left(source));
    report.created.extend(moved);
    report.created_dirs.extend(copied.created_dirs);
}
fn left_its_place(source: &VPath, removed: &[VPath]) -> bool {
    removed
        .iter()
        .any(|done| source.path().starts_with(done.path()))
}
/// The new files and links among `created` whose source is not below anything `removed`,
/// each with that source.
pub(crate) fn kept_copies(
    created: &[(VPath, VPath)],
    created_dirs: &[crate::vfs::CreatedDir],
    removed: &[VPath],
) -> Vec<(VPath, VPath)> {
    let folders: std::collections::HashSet<_> = created_dirs.iter().map(|dir| &dir.path).collect();
    created
        .iter()
        .filter(|(source, target)| !folders.contains(target) && !left_its_place(source, removed))
        .cloned()
        .collect()
}
/// What copying one moved item left to remove.
struct MovedParts<'a> {
    root: &'a VPath,
    done: &'a [VPath],
    bad_paths: &'a [VPath],
    /// Folders that stay without being a failure of the copy; what lies in them may go.
    unsure: &'a [VPath],
    proofs: &'a HashMap<VPath, Proof>,
}
/// Removes the copied sources, children before their folders. One mismatch before the first
/// removal keeps everything; a later one keeps that entry and the folders above it.
fn remove_successful_parts(
    sv: &dyn Vfs,
    dv: &dyn Vfs,
    parts: &MovedParts<'_>,
    job: &JobHandle,
    report: &mut OpReport,
) {
    let mut kept = parts.bad_paths.to_vec();
    // Such a folder keeps itself and the folders above it, nothing else.
    for path in parts.unsure {
        failed(report, path, Error::SourceRetained(path.path().into()), job);
        kept.push(path.clone());
    }
    let mut folders_kept = false;
    let holds = |kept: &[VPath], path: &VPath| {
        kept.iter()
            .any(|bad| bad != path && bad.path().starts_with(path.path()))
    };
    let items: Vec<_> = parts
        .done
        .iter()
        .filter(|path| !holds(&kept, path) && !parts.unsure.contains(path))
        .map(|path| (path, parts.proofs.get(path)))
        .collect();
    if items.is_empty() {
        return;
    }
    let removal = match Removal::prepare(sv, dv, parts.root, &items, job) {
        Ok(removal) => removal,
        Err((path, error)) => {
            if matches!(error, Error::Cancelled) {
                report.cancelled = true;
            } else {
                failed(report, &path, error, job);
            }
            return;
        }
    };
    for (path, proof) in items {
        if job.checkpoint() {
            report.cancelled = true;
            return;
        }
        if holds(&kept, path) {
            continue;
        }
        // WebDAV deletes a folder only with everything in it, including what came later.
        if path.scheme() == Scheme::Webdav && proof.is_some_and(|proof| proof.source.is_dir()) {
            folders_kept = true;
            report.done.push(path.clone());
            continue;
        }
        if let Err(error) = retry_io(job, path, || removal.remove(path, proof, job)) {
            if matches!(error, Error::Cancelled) {
                report.cancelled = true;
                return;
            }
            failed(report, path, error, job);
            kept.push(path.clone());
        } else {
            job.record_done(path);
            if let Some(proof) = proof.filter(|proof| proof.source.is_dir()) {
                report.removed_source_dirs.push(crate::vfs::RemovedDir {
                    path: path.clone(),
                    mode: proof.source.mode(),
                });
            }
            report.done.push(path.clone());
        }
    }
    if folders_kept && kept.is_empty() {
        let notice = (parts.root.clone(), "webdavFoldersKept".into());
        report.warnings.push(notice);
    }
}

pub fn trash_items(v: &dyn Vfs, items: &[VPath], job: &JobHandle) -> OpReport {
    trash_items_checked(v, items, job, &mut |_| None)
}

/// Revalidate each candidate after pause/queue boundaries, immediately before trash.
/// A reason skips the candidate; all successful items still form one undo operation.
pub fn trash_items_checked(
    v: &dyn Vfs,
    items: &[VPath],
    job: &JobHandle,
    check: &mut dyn FnMut(&VPath) -> Option<String>,
) -> OpReport {
    trash_with_search(v, items, job, check, None)
}

pub fn trash_with_search(
    v: &dyn Vfs,
    items: &[VPath],
    job: &JobHandle,
    check: &mut dyn FnMut(&VPath) -> Option<String>,
    search: Option<&(VPath, Vec<String>)>,
) -> OpReport {
    if v.is_read_only() {
        return reject_read_only(items, job);
    }
    let mut r = OpReport::default();
    // Bind opaque identities before the first trash operation changes link counts.
    let mut originals = Vec::new();
    if let Some((root, ids)) = search {
        for (path, id) in items.iter().zip(ids) {
            if job.checkpoint() {
                r.cancelled = true;
                return r;
            }
            originals.push(if transfer::below(root, path) {
                transfer::search_stamp(v, path, id)
            } else {
                None
            });
        }
    }
    let mut touched = transfer::Touched::new();
    for (i, p) in items.iter().enumerate() {
        if job.checkpoint() {
            r.cancelled = true;
            break;
        }
        let original = originals.get(i).and_then(Option::as_ref);
        let changed = search.is_some_and(|(root, _)| {
            !transfer::below(root, p) || !original.is_some_and(|s| s.matches(v, p, &touched))
        });
        if let Some(reason) = changed.then(|| "sourceChanged".into()).or_else(|| check(p)) {
            r.skipped.push(p.clone());
            r.warnings.push((p.clone(), reason));
            continue;
        }
        match v.trash_for_job(p, job) {
            Err(Error::Cancelled) => {
                r.cancelled = true;
                break;
            }
            Ok(identity) => {
                touched.extend(original.and_then(transfer::Stamp::inode));
                job.record_done(p);
                if let Some(id) = identity {
                    r.trashed.insert(p.clone(), id);
                }
                r.done.push(p.clone());
            }
            Err(e) => failed(&mut r, p, e, job),
        }
    }
    r
}
pub fn restore_from_trash(_items: &[VPath]) -> Result<OpReport> {
    if _items.iter().any(|path| path.scheme() != Scheme::Local) {
        return Err(Error::Unsupported(
            "Wiederherstellen aus dem Papierkorb (nur lokal)",
        ));
    }
    #[cfg(target_os = "linux")]
    {
        let requested: Vec<_> = _items
            .iter()
            .map(|path| path.path().to_path_buf())
            .collect();
        let selected = trash::os_limited::list()
            .map_err(|error| Error::Io {
                op: "Papierkorb auflisten",
                path: std::path::PathBuf::from("/"),
                source: std::io::Error::other(error),
            })?
            .into_iter()
            .filter(|item| requested.contains(&item.original_path()))
            .collect::<Vec<_>>();
        let mut report = OpReport::default();
        let restored = selected
            .iter()
            .map(|item| item.original_path())
            .collect::<Vec<_>>();
        crate::trash_move::restore(selected).map_err(|(error, reason)| {
            reason.unwrap_or_else(|| Error::Io {
                op: "Papierkorb-Einträge wiederherstellen",
                path: std::path::PathBuf::from("/"),
                source: std::io::Error::other(error),
            })
        })?;
        report.done = restored
            .into_iter()
            .filter_map(|path| VPath::local(path).ok())
            .collect();
        Ok(report)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = _items;
        Err(Error::Unsupported(
            "Wiederherstellen aus dem Papierkorb (nur Linux)",
        ))
    }
}

static TOKEN_COUNTER: AtomicU64 = AtomicU64::new(1);

/// A fresh confirmation token (same scheme as the delete plan); used by sync plans.
pub fn new_token() -> u128 {
    ((std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos())
        << 32)
        ^ TOKEN_COUNTER.fetch_add(1, Ordering::Relaxed) as u128
}

/// Deepest directory level a delete plan descends into (roots are level 0).
pub const MAX_DELETE_DEPTH: usize = 256;
/// Most entries a delete plan collects before it gives up.
pub const MAX_DELETE_ENTRIES: usize = 2_000_000;

/// What an entry looked like when it was planned. Compared again right before removal.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct FileId {
    kind: EntryKind,
    /// Server entries have no inode: size and modification time stand in.
    stamp: Option<(u64, Option<std::time::SystemTime>)>,
    /// Device and inode (lstat); only on Unix.
    #[cfg(unix)]
    inode: (u64, u64),
    /// Without inodes the size stands in (files only).
    #[cfg(not(unix))]
    size: u64,
}
fn file_id(path: &std::path::Path) -> std::io::Result<FileId> {
    let meta = std::fs::symlink_metadata(path)?;
    let ft = meta.file_type();
    let kind = if ft.is_symlink() {
        EntryKind::Symlink
    } else if ft.is_dir() {
        EntryKind::Dir
    } else {
        EntryKind::File
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Ok(FileId {
            kind,
            stamp: None,
            inode: (meta.dev(), meta.ino()),
        })
    }
    #[cfg(not(unix))]
    {
        Ok(FileId {
            kind,
            stamp: None,
            size: if kind == EntryKind::File {
                meta.len()
            } else {
                0
            },
        })
    }
}

/// The identity of `path` on `v` right now: inode data for the local file system, kind plus
/// size and modification time for everything else (never a local lookup of a server path).
fn current_id(v: &dyn Vfs, path: &VPath, entry: Option<&Entry>) -> Option<FileId> {
    if v.is_local() {
        return file_id(path.path()).ok();
    }
    let fetched;
    let entry = match entry {
        Some(entry) => entry,
        None => {
            fetched = v.stat(path).ok()?;
            &fetched
        }
    };
    Some(FileId {
        kind: entry.kind,
        stamp: Some((entry.size, entry.modified)),
        #[cfg(unix)]
        inode: (0, 0),
        #[cfg(not(unix))]
        size: entry.size,
    })
}

/// True if `path` lies on the back end `v` serves (same connection for servers).
fn belongs_to(v: &dyn Vfs, path: &VPath) -> bool {
    match v.remote_endpoint() {
        Some((scheme, id)) => path.scheme() == scheme && path.conn_id() == Some(id),
        None => !path.scheme().is_remote(),
    }
}

#[derive(Clone, Debug)]
struct PlannedEntry {
    path: VPath,
    id: FileId,
    /// The folder the entry sits in, so a folder swapped for a link is noticed before
    /// anything below it is touched through that link.
    parent: Option<FileId>,
}

#[derive(Clone, Debug)]
pub struct DeletePlan {
    pub token: u128,
    pub files: u64,
    pub dirs: u64,
    pub links: u64,
    pub bytes: u64,
    pub first_names: Vec<String>,
    /// The server connection the plan was made on (`None` for local plans). A plan only runs
    /// on the back end it was made for.
    endpoint: Option<(Scheme, String)>,
    /// True if the walk was cut short (limit, unreadable folder, cancel). Such a plan
    /// is never executed.
    pub incomplete: bool,
    entries: Vec<PlannedEntry>,
    // Preorder ranges let us check a selected directory before removing its
    // first child. Our own unlinks then change the directory timestamp.
    sources: Vec<(usize, Option<transfer::Stamp>)>,
    search_root: Option<VPath>,
}
pub fn plan_delete(v: &dyn Vfs, items: &[VPath]) -> DeletePlan {
    plan_delete_cancellable(v, items, &JobHandle::silent())
}
pub fn plan_delete_cancellable(v: &dyn Vfs, items: &[VPath], job: &JobHandle) -> DeletePlan {
    plan_delete_limited(v, items, job, MAX_DELETE_DEPTH, MAX_DELETE_ENTRIES)
}
fn plan_delete_limited(
    v: &dyn Vfs,
    items: &[VPath],
    job: &JobHandle,
    max_depth: usize,
    max_entries: usize,
) -> DeletePlan {
    let mut p = DeletePlan {
        token: ((std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos())
            << 32)
            ^ TOKEN_COUNTER.fetch_add(1, Ordering::Relaxed) as u128,
        files: 0,
        dirs: 0,
        links: 0,
        bytes: 0,
        first_names: Vec::new(),
        endpoint: v
            .remote_endpoint()
            .map(|(scheme, id)| (scheme, id.to_owned())),
        incomplete: false,
        entries: Vec::new(),
        sources: Vec::new(),
        search_root: None,
    };
    // Own stack instead of recursion. Parents are recorded before their children, so the
    // reversed list removes children first.
    let mut stack: Vec<(VPath, usize)> = items.iter().rev().map(|i| (i.clone(), 0)).collect();
    while let Some((path, depth)) = stack.pop() {
        if job.checkpoint() || p.entries.len() >= max_entries {
            p.incomplete = true;
            break;
        }
        let e = match v.stat(&path) {
            Ok(e) => e,
            Err(_) => {
                p.incomplete = true;
                continue;
            }
        };
        if !belongs_to(v, &path) {
            p.incomplete = true;
            continue;
        }
        let id = match current_id(v, &path, Some(&e)) {
            Some(id) if id.kind == e.kind => id,
            _ => {
                p.incomplete = true;
                continue;
            }
        };
        // Servers have no inode of the folder to compare; the parent check is local only.
        let parent = if v.is_local() {
            path.path().parent().and_then(|d| file_id(d).ok())
        } else {
            None
        };
        if p.first_names.len() < 5 {
            p.first_names.push(e.name.clone());
        }
        if depth == 0 {
            p.sources.push((p.entries.len(), None));
        }
        p.entries.push(PlannedEntry {
            path: path.clone(),
            id,
            parent,
        });
        match e.kind {
            EntryKind::File => {
                p.files += 1;
                p.bytes += e.size
            }
            EntryKind::Symlink => p.links += 1,
            EntryKind::Dir => {
                p.dirs += 1;
                if depth >= max_depth {
                    p.incomplete = true;
                    continue;
                }
                match v.list(&path) {
                    Ok(children) => {
                        for c in children.into_iter().rev() {
                            match join(&path, &c.name) {
                                Ok(child) => stack.push((child, depth + 1)),
                                Err(_) => p.incomplete = true,
                            }
                        }
                    }
                    Err(_) => p.incomplete = true,
                }
            }
        }
    }
    p
}
impl DeletePlan {
    pub fn bind_search(
        &mut self,
        v: &dyn Vfs,
        root: VPath,
        paths: &[VPath],
        ids: &[String],
    ) -> Result<()> {
        if self.sources.len() != ids.len() || paths.len() != ids.len() {
            return Err(Error::IncompletePlan);
        }
        for (((start, expected), path), id) in self.sources.iter_mut().zip(paths).zip(ids) {
            if self.entries[*start].path != *path || !transfer::below(&root, path) {
                return Err(Error::ChangedSincePlan(path.path().into()));
            }
            *expected = Some(
                transfer::search_stamp(v, path, id)
                    .ok_or_else(|| Error::ChangedSincePlan(path.path().into()))?,
            );
        }
        self.search_root = Some(root);
        Ok(())
    }
}

pub fn delete_permanent(
    v: &dyn Vfs,
    plan: &DeletePlan,
    confirmed_token: u128,
    job: &JobHandle,
) -> OpReport {
    let mut r = OpReport::default();
    if v.is_read_only() {
        let paths: Vec<VPath> = plan
            .entries
            .iter()
            .map(|entry| entry.path.clone())
            .collect();
        return reject_read_only(&paths, job);
    }
    let first = || {
        plan.entries
            .first()
            .map(|x| x.path.clone())
            .unwrap_or_else(|| VPath::local("/").unwrap())
    };
    if plan.token != confirmed_token {
        r.failed.push((
            first(),
            Error::InvalidPath("Bestätigungstoken stimmt nicht mit dem Löschplan überein".into()),
        ));
        return r;
    }
    // The plan belongs to the connection it was made on; a foreign connection (or the local
    // file system) never executes it.
    let plan_endpoint = plan
        .endpoint
        .as_ref()
        .map(|(scheme, id)| (*scheme, id.as_str()));
    if plan_endpoint != v.remote_endpoint() || !plan.entries.iter().all(|e| belongs_to(v, &e.path))
    {
        r.failed.push((
            first(),
            Error::InvalidPath("Der Löschplan gehört zu einer anderen Verbindung".into()),
        ));
        return r;
    }
    if plan.incomplete {
        r.failed.push((first(), Error::IncompletePlan));
        return r;
    }
    let mut touched = transfer::Touched::new();
    let mut end = plan.entries.len();
    for (start, expected) in plan.sources.iter().rev() {
        let group = &plan.entries[*start..end];
        end = *start;
        let source = &group[0].path;
        for (index, entry) in group.iter().rev().enumerate() {
            if job.checkpoint() {
                r.cancelled = true;
                return r;
            }
            if index == 0
                && plan.search_root.as_ref().is_some_and(|root| {
                    !transfer::below(root, source)
                        || !expected
                            .as_ref()
                            .is_some_and(|id| id.matches(v, source, &touched))
                })
            {
                failed(
                    &mut r,
                    source,
                    Error::ChangedSincePlan(source.path().into()),
                    job,
                );
                break;
            }
            let p = &entry.path;
            // Only what was confirmed may go: same type, same inode, same parent folder.
            // Folders are removed with rmdir semantics, so content that appeared after the
            // plan makes the folder fail as "not empty" and stays; nothing is ever deleted
            // recursively here. Remaining window: between this lstat and the unlink another
            // process can still swap the entry (path-based Vfs API, no handle on the parent).
            let unchanged = current_id(v, p, None).is_some_and(|now| now == entry.id)
                && match entry.parent {
                    Some(parent) => p
                        .path()
                        .parent()
                        .and_then(|d| file_id(d).ok())
                        .is_some_and(|now| now == parent),
                    None => true,
                };
            if !unchanged {
                failed(
                    &mut r,
                    p,
                    Error::ChangedSincePlan(p.path().to_path_buf()),
                    job,
                );
                continue;
            }
            match v.remove_permanent(p) {
                Ok(()) => {
                    if plan.search_root.is_some() && v.is_local() {
                        touched.insert(entry.id.inode);
                    }
                    job.record_done(p);
                    r.done.push(p.clone());
                }
                Err(e) => failed(&mut r, p, e, job),
            }
        }
    }
    r
}
pub struct RenameResult {
    pub old: VPath,
    pub new: VPath,
}
pub fn rename_entry(v: &dyn Vfs, path: &VPath, new_name: &str) -> Result<RenameResult> {
    if v.is_read_only() {
        return Err(Error::Unsupported(READ_ONLY_MESSAGE));
    }
    validate_name(new_name)?;
    let new = path.sibling(new_name)?;
    v.rename(path, &new, ReplaceMode::NoReplace)?;
    Ok(RenameResult {
        old: path.clone(),
        new,
    })
}
pub fn make_dir(v: &dyn Vfs, parent: &VPath, name: &str) -> Result<VPath> {
    if v.is_read_only() {
        return Err(Error::Unsupported(READ_ONLY_MESSAGE));
    }
    validate_name(name)?;
    let path = parent.join(name)?;
    v.mkdir(&path)?;
    Ok(path)
}

/// Creates an empty file `name` in `parent`. Never replaces anything: an existing entry of that
/// name (file, folder or link) gives `Error::Exists` and stays untouched.
pub fn make_file(v: &dyn Vfs, parent: &VPath, name: &str) -> Result<VPath> {
    if v.is_read_only() {
        return Err(Error::Unsupported(READ_ONLY_MESSAGE));
    }
    validate_name(name)?;
    let path = parent.join(name)?;
    v.create_write(&path, WriteMode::NoReplace)?.commit()?;
    Ok(path)
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod name_check_tests {
    use super::*;
    use crate::vfs::LocalVfs;
    use std::fs;

    #[test]
    fn compatible_duplicate_collects_planning_errors_and_copies_other_sources() {
        let temp = tempfile::tempdir().unwrap();
        let missing = VPath::local(temp.path().join("missing")).unwrap();
        let other_missing = VPath::local(temp.path().join("another")).unwrap();
        let good = VPath::local(temp.path().join("good")).unwrap();
        fs::write(good.path(), b"data").unwrap();
        let result = duplicate_checked(
            &LocalVfs,
            &[missing.clone(), other_missing.clone(), good],
            &JobHandle::silent(),
            |_| NameProfile::Compatible,
        );
        assert_eq!(
            result
                .failed
                .into_iter()
                .map(|(path, _)| path)
                .collect::<Vec<_>>(),
            [missing, other_missing]
        );
        assert_eq!(fs::read(temp.path().join("good_copy")).unwrap(), b"data");
    }

    #[test]
    fn preflight_counts_caps_and_cancels() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("tree");
        fs::create_dir(&root).unwrap();
        for name in ["a:b", "b:c", "CON.txt"] {
            fs::write(root.join(name), "data").unwrap();
        }
        let source = [VPath::local(root).unwrap()];
        let job = JobHandle::silent();
        let scan = scan_names(&LocalVfs, &source, NameProfile::Compatible, (20, 1), &job);
        assert!(scan.incomplete);
        assert_eq!(scan.problems.len(), 1);
        assert_eq!(scan.problem_count, 3);
        assert!(!scan.lower_bound);
        let scan = scan_names(&LocalVfs, &source, NameProfile::Compatible, (2, 20), &job);
        assert!(scan.lower_bound);
        assert!(scan.into_failure(&job).unwrap().done.is_empty());
        job.cancel();
        let scan = scan_names(&LocalVfs, &source, NameProfile::Compatible, (20, 20), &job);
        let report = scan.into_failure(&job).unwrap();
        assert!(report.cancelled);
        assert!(report.done.is_empty());
    }

    #[test]
    fn copying_uses_checked_children_even_if_a_name_is_added() {
        let temp = tempfile::tempdir().unwrap();
        let src = temp.path().join("tree");
        let dst = temp.path().join("out");
        fs::create_dir(&src).unwrap();
        fs::create_dir(&dst).unwrap();
        fs::write(src.join("original"), "data").unwrap();
        let sources = [VPath::local(&src).unwrap()];
        let destination = VPath::local(&dst).unwrap();
        let job = JobHandle::silent();
        let scan = scan_names(
            &LocalVfs,
            &sources,
            NameProfile::Compatible,
            NAME_SCAN_LIMITS,
            &job,
        );
        assert!(!scan.rejected(&job));
        fs::write(src.join("bad:name"), "keep").unwrap();
        let job = job.with_checked_names(scan);
        let report = copy(&LocalVfs, &sources, &LocalVfs, &destination, None, &job);
        assert!(report.failed.is_empty());
        assert_eq!(fs::read(dst.join("tree/original")).unwrap(), b"data");
        assert!(!dst.join("tree/bad:name").exists());
    }

    #[cfg(unix)]
    #[test]
    fn preflight_fails_closed_for_non_utf8_names() {
        use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
        let temp = tempfile::tempdir().unwrap();
        fs::write(temp.path().join(OsStr::from_bytes(b"bad-\xff")), "data").unwrap();
        let sources = [VPath::local(temp.path()).unwrap()];
        let job = JobHandle::silent();
        let scan = scan_names(
            &LocalVfs,
            &sources,
            NameProfile::Compatible,
            NAME_SCAN_LIMITS,
            &job,
        );
        assert!(scan.incomplete);
        assert!(scan.problems.is_empty());
    }
}
