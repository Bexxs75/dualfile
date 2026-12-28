//! In-memory undo history. Record only successfully completed operations, immediately
//! afterwards. Callers must supply whether ANY destination was replaced; that fact
//! cannot be reconstructed from the resulting filesystem. Integration belongs to 9b.
//!
//! Verified sort moves also retain a content hash and the reviewed roots.
//! VFS checks and mutations are separate calls, not an atomic filesystem transaction.
use crate::ops::{JobHandle, OpReport};
use crate::vfs::{CreatedDir, EntryKind, LocalVfs, RemovedDir, ReplaceMode, Scheme, VPath, Vfs};
use crate::Error;
use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::time::SystemTime;

mod remote;
pub use remote::{RemoteLocation, RemoteOperation};

pub type UndoId = u64;
type Result<T> = std::result::Result<T, UndoError>;

#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum UndoError {
    #[error("Rückgängig ist nur für lokale Pfade möglich")]
    NotLocal,
    #[error("Verbindung nicht verfügbar")]
    Disconnected,
    #[error("Serverprüfung fehlgeschlagen")]
    ServerCheck,
    #[error("Kein Papierkorb auf dem Server")]
    NoTrash,
    #[error("Ordner kann nicht sicher entfernt werden")]
    UnsafeFolder,
    #[error("Kein sicherer Nachweis, dass die Datei unverändert ist")]
    NoRevision,
    #[error("Serverantwort unklar. Zustand vor einer weiteren Aktion prüfen")]
    Uncertain,
    #[error("Der Eintrag hat sich inzwischen geändert")]
    Changed,
    #[error("Der Ursprungspfad ist bereits belegt oder der Eintrag ist mehrdeutig")]
    Conflict,
    #[error("Der Vorgang wurde bereits zurückgenommen")]
    AlreadyUndone,
    #[error("Der Eintrag wurde nicht gefunden")]
    NotFound,
    #[error("Rückgängig ist an einem Dateisystemfehler gescheitert")]
    Io,
    #[error("Zugriff verweigert")]
    Denied,
    #[error("Am ursprünglichen Ort ist nicht genug Platz")]
    NoSpace,
    #[error("Zurückkopiert. Die Kopie am Ziel bleibt, weil nicht sicher ist, dass beide noch übereinstimmen")]
    Retained,
    #[error("Nur teilweise zurückgeholt")]
    Partial,
    #[error("Die Rücknahme wurde abgebrochen")]
    Cancelled,
    #[error("Diese Rücknahme wird nicht unterstützt")]
    Unsupported,
}
impl From<Error> for UndoError {
    fn from(error: Error) -> Self {
        match error {
            Error::NotFound(_) => Self::NotFound,
            Error::Exists(_) => Self::Conflict,
            Error::ChangedSincePlan(_) | Error::DirectoryNotEmpty(_) => Self::Changed,
            Error::Unsupported(_) | Error::NoReplaceUnsupported => Self::Unsupported,
            _ => Self::Io,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UndoKind {
    Move,
    Rename,
    Trash,
    Delete,
    Copy,
    MakeDir,
    MakeFile,
}
#[derive(Clone, Debug)]
pub struct UndoEntry {
    pub id: UndoId,
    pub time: SystemTime,
    pub label: String,
    pub first: String,
    pub more: usize,
    pub kind: UndoKind,
    pub undone: bool,
    pub remote: Option<RemoteLocation>,
    pub blocked: Option<UndoError>,
}
#[derive(Debug, Default)]
pub struct UndoReport {
    /// Successfully reverted items during this attempt.
    pub done: Vec<VPath>,
    pub failed: Vec<(VPath, UndoError)>,
    /// All items still pending, including failures and cancellation.
    pub remaining: Vec<VPath>,
    pub cancelled: bool,
    pub items: Vec<UndoItemOutcome>,
    pub removed_dirs: Vec<VPath>,
    /// Copies the move left at its target without removing their source. Undo never made
    /// them go away: their original is still where it was.
    pub kept_copies: Vec<VPath>,
}
#[derive(Debug)]
pub struct UndoItemOutcome {
    pub target: VPath,
    pub original: Option<VPath>,
    pub result: Result<()>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Fingerprint {
    kind: EntryKind,
    size: u64,
    modified: Option<SystemTime>,
}
impl Fingerprint {
    fn read(vfs: &dyn Vfs, path: &VPath) -> Result<Self> {
        Ok(Self::from_entry(vfs.stat(path)?))
    }

    fn from_entry(entry: crate::vfs::Entry) -> Self {
        Self {
            kind: entry.kind,
            size: entry.size,
            modified: entry.modified,
        }
    }
}
struct Item {
    trash_identity: Option<(u64, u64)>,
    verified: Option<(
        crate::scan_fs::Meta,
        crate::sort::transfer::Hash,
        std::sync::Arc<crate::sort::Review>,
    )>,
    target: VPath,
    original: Option<VPath>,
    fingerprint: Fingerprint,
    done: bool,
    /// Set once a move back to another drive has put something at the original place.
    back: Option<Back>,
}
/// What an unfinished move back across drives has left: the next attempt goes on from here.
#[derive(Default)]
struct Back {
    /// The original folder as this undo made it. Only into this one the rest is merged.
    root: Option<CreatedDir>,
    /// What was copied back and still lies at the target as well.
    proofs: HashMap<VPath, crate::safe_remove::Proof>,
}
struct RestoreDir {
    mode: Option<u32>,
    created: Option<CreatedDir>,
}
struct Record {
    entry: UndoEntry,
    items: Vec<Item>,
    created_dirs: Vec<CreatedDir>,
    restore_dirs: HashMap<VPath, RestoreDir>,
    /// Source and copy of what a move left in both places, as they were right after it.
    kept_copies: Vec<(VPath, VPath, [Option<Stamp>; 2])>,
}
/// Inode, size and time of a local entry, enough to see that it is still the same one.
type Stamp = (u64, u64, u64, i64, i64);
fn stamp(path: &VPath) -> Option<Stamp> {
    use std::os::unix::fs::MetadataExt;
    let meta = std::fs::symlink_metadata(path.path()).ok()?;
    let (size, time) = (meta.size(), (meta.mtime(), meta.mtime_nsec()));
    Some((meta.dev(), meta.ino(), size, time.0, time.1))
}

fn present_record(record: &Record) -> UndoEntry {
    let mut entry = record.entry.clone();
    if entry.blocked.is_some() && record.items.is_empty() {
        return entry;
    }
    entry.first = record
        .items
        .first()
        .and_then(|item| {
            item.original
                .as_ref()
                .unwrap_or(&item.target)
                .path()
                .file_name()
        })
        .or_else(|| {
            record
                .created_dirs
                .first()
                .and_then(|dir| dir.path.path().file_name())
        })
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    entry.more = record.items.len().saturating_sub(1);
    entry
}

#[derive(Default)]
struct State {
    next: UndoId,
    records: VecDeque<Record>,
}
#[derive(Default)]
pub struct UndoJournal {
    state: Mutex<State>,
}

impl UndoJournal {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|poison| {
            // Records are built before insertion. In-flight mutations are fenced below.
            self.state.clear_poison();
            poison.into_inner()
        })
    }

    pub fn new() -> Self {
        Self::default()
    }

    /// `pairs` are (original, resulting destination). `replaced` covers the whole batch.
    pub fn record_move(&self, pairs: &[(VPath, VPath)], replaced: bool) -> Result<Option<UndoId>> {
        self.record_pairs(UndoKind::Move, pairs, replaced)
    }
    pub fn record_move_with_dirs(
        &self,
        pairs: &[(VPath, VPath)],
        replaced: bool,
        dirs: Vec<CreatedDir>,
        restore_dirs: Vec<RemovedDir>,
    ) -> Result<Option<UndoId>> {
        self.record_pairs_with_dirs(UndoKind::Move, pairs, replaced, dirs, restore_dirs)
    }

    /// Use the evidence captured when each selected sort move completed.
    pub(crate) fn record_reviewed_moves(
        &self,
        moves: Vec<crate::sort::ReviewedMove>,
        dirs: Vec<CreatedDir>,
        restore: Vec<RemovedDir>,
    ) -> Result<Option<UndoId>> {
        if moves.is_empty() {
            return Ok(None);
        }
        let items = moves
            .into_iter()
            .map(|m| Item {
                original: Some(m.source),
                target: m.target,
                fingerprint: Fingerprint {
                    kind: if m.observed.file {
                        EntryKind::File
                    } else {
                        EntryKind::Symlink
                    },
                    size: m.observed.len,
                    modified: m.observed.modified,
                },
                verified: m.hash.map(|h| (m.observed, h, m.review)),
                done: false,
                back: None,
                trash_identity: None,
            })
            .collect();
        self.insert(UndoKind::Move, items, dirs, restore)
    }

    pub fn record_rename(
        &self,
        original: &VPath,
        target: &VPath,
        replaced: bool,
    ) -> Result<Option<UndoId>> {
        self.record_pairs(
            UndoKind::Rename,
            &[(original.clone(), target.clone())],
            replaced,
        )
    }
    pub fn record_renames(&self, pairs: &[(VPath, VPath)]) -> Result<Option<UndoId>> {
        // Chains and cycles need the multirename engine, not independent inverses.
        if pairs.iter().any(|(a, _)| pairs.iter().any(|(_, b)| a == b)) {
            return Ok(None);
        }
        self.record_pairs(UndoKind::Rename, pairs, false)
    }
    fn record_pairs(
        &self,
        kind: UndoKind,
        pairs: &[(VPath, VPath)],
        replaced: bool,
    ) -> Result<Option<UndoId>> {
        self.record_pairs_with_dirs(kind, pairs, replaced, Vec::new(), Vec::new())
    }

    fn record_pairs_with_dirs(
        &self,
        kind: UndoKind,
        pairs: &[(VPath, VPath)],
        replaced: bool,
        dirs: Vec<CreatedDir>,
        restore_dirs: Vec<RemovedDir>,
    ) -> Result<Option<UndoId>> {
        self.record_pairs_with_stat(kind, pairs, replaced, dirs, restore_dirs, |path| {
            LocalVfs.stat(path)
        })
    }

    fn record_pairs_with_stat(
        &self,
        kind: UndoKind,
        pairs: &[(VPath, VPath)],
        replaced: bool,
        dirs: Vec<CreatedDir>,
        restore_dirs: Vec<RemovedDir>,
        stat: impl Fn(&VPath) -> crate::error::Result<crate::vfs::Entry>,
    ) -> Result<Option<UndoId>> {
        if replaced
            || restore_dirs
                .iter()
                .any(|dir| dir.path.scheme() != Scheme::Local)
            || pairs
                .iter()
                .any(|(a, b)| a.scheme() != Scheme::Local || b.scheme() != Scheme::Local)
        {
            return Ok(None);
        }
        let items = pairs
            .iter()
            .map(|(a, b)| {
                Ok(Item {
                    verified: None,
                    target: b.clone(),
                    original: Some(a.clone()),
                    fingerprint: Fingerprint::from_entry(stat(b)?),
                    done: false,
                    back: None,
                    trash_identity: None,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        self.insert(kind, items, dirs, restore_dirs)
    }
    pub fn record_copy_created(&self, paths: &[VPath], replaced: bool) -> Result<Option<UndoId>> {
        self.record_copy_with_dirs(paths, replaced, Vec::new())
    }
    pub fn record_copy_with_dirs(
        &self,
        paths: &[VPath],
        replaced: bool,
        dirs: Vec<CreatedDir>,
    ) -> Result<Option<UndoId>> {
        self.record_copy_written(paths, replaced, dirs, &HashMap::new())
    }
    /// `written`: device and inode of the files the copy wrote. A name that leads to another
    /// file by now is not recorded as a copy (`Changed`).
    pub fn record_copy_written(
        &self,
        paths: &[VPath],
        replaced: bool,
        dirs: Vec<CreatedDir>,
        written: &HashMap<VPath, (u64, u64)>,
    ) -> Result<Option<UndoId>> {
        use std::os::unix::fs::MetadataExt;
        let foreign = |path: &VPath| {
            written.get(path).is_some_and(|id| {
                !std::fs::symlink_metadata(path.path())
                    .is_ok_and(|now| (now.dev(), now.ino()) == *id)
            })
        };
        if !replaced && paths.iter().any(foreign) {
            return Err(UndoError::Changed);
        }
        self.record_created(UndoKind::Copy, paths, replaced, dirs)
    }

    pub fn record_make_dir(&self, path: &VPath) -> Result<Option<UndoId>> {
        self.record_created(
            UndoKind::MakeDir,
            std::slice::from_ref(path),
            false,
            Vec::new(),
        )
    }
    /// Records a freshly created empty file; refused (`Changed`) if it is not an empty file.
    pub fn record_make_file(&self, path: &VPath) -> Result<Option<UndoId>> {
        self.record_created(
            UndoKind::MakeFile,
            std::slice::from_ref(path),
            false,
            Vec::new(),
        )
    }
    fn record_created(
        &self,
        kind: UndoKind,
        paths: &[VPath],
        replaced: bool,
        dirs: Vec<CreatedDir>,
    ) -> Result<Option<UndoId>> {
        if replaced || paths.iter().any(|p| p.scheme() != Scheme::Local) {
            return Ok(None);
        }
        let mut items = Vec::new();
        for path in paths {
            let fingerprint = Fingerprint::read(&LocalVfs, path)?;
            if kind == UndoKind::Copy && fingerprint.kind == EntryKind::Dir {
                continue;
            }
            items.push(Item {
                verified: None,
                target: path.clone(),
                original: None,
                fingerprint,
                done: false,
                back: None,
                trash_identity: None,
            });
        }
        if kind == UndoKind::MakeDir && items.iter().any(|i| i.fingerprint.kind != EntryKind::Dir) {
            return Err(UndoError::Changed);
        }
        if kind == UndoKind::MakeFile
            && items
                .iter()
                .any(|i| i.fingerprint.kind != EntryKind::File || i.fingerprint.size != 0)
        {
            return Err(UndoError::Changed);
        }
        self.insert(kind, items, dirs, Vec::new())
    }
    /// Record only payloads identified by this job, never by deletion time or list order.
    pub fn record_trash(&self, report: &OpReport) -> Result<Option<UndoId>> {
        if report.done.is_empty() || report.done.iter().any(|p| p.scheme() != Scheme::Local) {
            return Ok(None);
        }
        #[cfg(not(target_os = "linux"))]
        return Err(UndoError::Unsupported);
        #[cfg(target_os = "linux")]
        {
            let entries = trash::os_limited::list().map_err(|_| UndoError::Io)?;
            let mut items = Vec::new();
            for original in &report.done {
                let identity = *report.trashed.get(original).ok_or(UndoError::Conflict)?;
                let (target, _) = trash_target(&entries, original, identity)?;
                items.push(Item {
                    verified: None,
                    fingerprint: Fingerprint::read(&LocalVfs, &target)?,
                    target,
                    original: Some(original.clone()),
                    trash_identity: Some(identity),
                    done: false,
                    back: None,
                });
            }
            self.insert(UndoKind::Trash, items, Vec::new(), Vec::new())
        }
    }
    fn insert(
        &self,
        kind: UndoKind,
        items: Vec<Item>,
        mut created_dirs: Vec<CreatedDir>,
        restore_dirs: Vec<RemovedDir>,
    ) -> Result<Option<UndoId>> {
        created_dirs.retain(|dir| dir.path.scheme() == Scheme::Local);
        created_dirs.sort_by(|a, b| {
            b.path
                .path()
                .components()
                .count()
                .cmp(&a.path.path().components().count())
                .then_with(|| a.path.path().cmp(b.path.path()))
        });
        created_dirs.dedup_by(|a, b| a.path == b.path);
        if items.is_empty() && created_dirs.is_empty() && restore_dirs.is_empty() {
            return Ok(None);
        }
        let mut targets = std::collections::HashSet::with_capacity(items.len());
        for item in &items {
            if !targets.insert(item.target.path()) {
                return Err(UndoError::Conflict);
            }
        }
        if targets.iter().any(|path| {
            path.ancestors()
                .skip(1)
                .any(|parent| targets.contains(parent))
        }) {
            return Err(UndoError::Conflict);
        }
        self.push(kind, items, created_dirs, restore_dirs, None, None)
    }
    fn push(
        &self,
        kind: UndoKind,
        items: Vec<Item>,
        created_dirs: Vec<CreatedDir>,
        restore_dirs: Vec<RemovedDir>,
        remote: Option<RemoteLocation>,
        blocked: Option<(UndoError, String, usize)>,
    ) -> Result<Option<UndoId>> {
        let mut state = self.lock();
        state.next = state.next.checked_add(1).ok_or(UndoError::Io)?;
        let id = state.next;
        let label = match kind {
            UndoKind::Move => "Verschieben",
            UndoKind::Rename => "Umbenennen",
            UndoKind::Trash => "Papierkorb",
            UndoKind::Delete => "Endgültig löschen",
            UndoKind::Copy => "Kopieren",
            UndoKind::MakeDir => "Ordner anlegen",
            UndoKind::MakeFile => "Datei anlegen",
        }
        .to_owned();
        state.records.push_back(Record {
            entry: UndoEntry {
                id,
                time: SystemTime::now(),
                label,
                first: blocked.as_ref().map(|b| b.1.clone()).unwrap_or_default(),
                more: blocked.as_ref().map_or(0, |b| b.2),
                blocked: blocked.map(|b| b.0),
                remote,
                kind,
                undone: false,
            },
            items,
            created_dirs,
            kept_copies: Vec::new(),
            restore_dirs: restore_dirs
                .into_iter()
                .map(|RemovedDir { path, mode }| {
                    let created = None;
                    (path, RestoreDir { mode, created })
                })
                .collect(),
        });
        if state.records.len() > 200 {
            state.records.pop_front();
        }
        Ok(Some(id))
    }
    /// `copies`: the sources a partly failed move `id` could not remove, each with its copy.
    /// Call it right after the move: both are remembered as they are now.
    pub fn note_kept_copies(&self, id: UndoId, copies: Vec<(VPath, VPath)>) {
        let copies = copies
            .into_iter()
            .map(|(source, copy)| {
                let seen = [stamp(&source), stamp(&copy)];
                (source, copy, seen)
            })
            .collect();
        let mut state = self.lock();
        if let Some(record) = state.records.iter_mut().find(|r| r.entry.id == id) {
            record.kept_copies = copies;
        }
    }
    pub fn list(&self) -> Vec<UndoEntry> {
        self.lock()
            .records
            .iter()
            .rev()
            .map(present_record)
            .collect()
    }
    pub fn last_undoable(&self) -> Option<UndoEntry> {
        self.list()
            .into_iter()
            .find(|e| !e.undone && e.blocked.is_none())
    }

    /// Reconstruct the per-item view of an interrupted attempt without replaying it.
    /// Earlier attempts may already have completed other items in this record.
    pub fn interrupted_undo(&self, id: UndoId, done: &[VPath]) -> UndoReport {
        let state = self.lock();
        let mut report = UndoReport {
            done: done.to_vec(),
            ..Default::default()
        };
        if let Some(record) = state.records.iter().find(|r| r.entry.id == id) {
            let completed: std::collections::HashSet<_> = done.iter().collect();
            for item in &record.items {
                if !item.done {
                    report.remaining.push(item.target.clone());
                } else if completed.contains(&item.target) {
                    report.items.push(UndoItemOutcome {
                        target: item.target.clone(),
                        original: item.original.clone(),
                        result: Ok(()),
                    });
                }
            }
        }
        report
    }

    /// Serializes attempts, preserves successful items on failure, and retries only
    /// pending items. Each item is checked immediately before its VFS mutation.
    pub fn undo(&self, id: UndoId, vfs: &dyn Vfs, job: &JobHandle) -> Result<UndoReport> {
        self.undo_with(id, vfs, job, &|_| true)
    }

    pub fn undo_with(
        &self,
        id: UndoId,
        vfs: &dyn Vfs,
        job: &JobHandle,
        trust_mtime: &dyn Fn(&VPath) -> bool,
    ) -> Result<UndoReport> {
        self.undo_reviewed(id, vfs, job, trust_mtime, None)
    }

    pub fn undo_reviewed(
        &self,
        id: UndoId,
        vfs: &dyn Vfs,
        job: &JobHandle,
        trust_mtime: &dyn Fn(&VPath) -> bool,
        settings: Option<&crate::exclude::ExclusionSettings>,
    ) -> Result<UndoReport> {
        let mut state = self.lock();
        let record = state
            .records
            .iter_mut()
            .find(|r| r.entry.id == id)
            .ok_or(UndoError::NotFound)?;
        if record.entry.undone {
            return Err(UndoError::AlreadyUndone);
        }
        if let Some(reason) = record.entry.blocked {
            return Err(reason);
        }
        // A VFS may have applied the last operation before panicking. Never replay
        // this record blindly, and release the lock before resuming the unwind.
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            Self::revert_record(record, vfs, job, trust_mtime, settings)
        })) {
            Ok(result) => result,
            Err(payload) => {
                record.entry.blocked = Some(UndoError::Uncertain);
                drop(state);
                std::panic::resume_unwind(payload)
            }
        }
    }

    fn revert_record(
        record: &mut Record,
        vfs: &dyn Vfs,
        job: &JobHandle,
        trust_mtime: &dyn Fn(&VPath) -> bool,
        settings: Option<&crate::exclude::ExclusionSettings>,
    ) -> Result<UndoReport> {
        if let Some(location) = &record.entry.remote {
            if vfs.remote_endpoint()
                != Some((
                    location.root.scheme(),
                    location.root.conn_id().ok_or(UndoError::Disconnected)?,
                ))
                || vfs.is_read_only()
            {
                return Err(UndoError::Disconnected);
            }
            return Ok(remote::run(record, vfs, job));
        }
        if !vfs.is_local() {
            return Err(UndoError::NotLocal);
        }
        if settings.is_some_and(|current| {
            record.items.iter().any(|item| {
                item.verified.as_ref().is_some_and(|(_, _, review)| {
                    review
                        .settings
                        .as_ref()
                        .is_some_and(|saved| saved != current)
                })
            })
        }) {
            return Err(UndoError::Changed);
        }
        // A sort record belongs to a single reviewed pair of drives.
        let mut copies = record
            .items
            .iter()
            .filter(|item| !item.done)
            .filter_map(|item| item.verified.as_ref())
            .peekable();
        if let Some((_, _, review)) = copies.peek().copied() {
            let required = copies.fold(crate::sort::transfer::RESERVE, |sum, (meta, _, _)| {
                sum.saturating_add(meta.len)
            });
            if !review.space_for_undo(required) {
                return Err(UndoError::Io);
            }
        }
        let mut report = UndoReport::default();
        for item in record.items.iter_mut().filter(|i| !i.done) {
            if job.is_cancelled() {
                report.cancelled = true;
                break;
            }
            let trusted = trust_mtime(&item.target);
            let mut partial = false;
            let dirs = &mut record.restore_dirs;
            let result = revert(
                record.entry.kind,
                job,
                item,
                vfs,
                trusted,
                dirs,
                &mut partial,
            );
            let partial = partial.then(|| (item.target.clone(), UndoError::Partial));
            if result == Err(UndoError::Cancelled) {
                // Not a failure of the entry: it stays pending as it is.
                report.failed.extend(partial);
                report.cancelled = true;
                break;
            }
            report.items.push(UndoItemOutcome {
                target: item.target.clone(),
                original: item.original.clone(),
                result,
            });
            match result {
                Ok(()) => {
                    item.done = true;
                    job.record_done(&item.target);
                    report.done.push(item.target.clone());
                }
                Err(e) => report.failed.push((item.target.clone(), e)),
            }
            report.failed.extend(partial);
        }
        report.cancelled |= job.is_cancelled();
        report.remaining = record
            .items
            .iter()
            .filter(|i| !i.done)
            .map(|i| i.target.clone())
            .collect();
        if report.remaining.is_empty() && !report.cancelled {
            let mut pending: Vec<_> = record
                .restore_dirs
                .iter()
                .filter(|(_, dir)| dir.created.is_none())
                .map(|(path, _)| path.clone())
                .collect();
            pending.sort_by_key(|path| path.path().components().count());
            for path in pending {
                if job.checkpoint() {
                    report.cancelled = true;
                    break;
                }
                if let Err(error) = restore_parent(vfs, &path, &mut record.restore_dirs) {
                    report.remaining.push(path.clone());
                    report.failed.push((path.clone(), error));
                    report.items.push(UndoItemOutcome {
                        target: path,
                        original: None,
                        result: Err(error),
                    });
                }
            }
        }
        if report.remaining.is_empty() && !report.cancelled {
            for dir in &record.created_dirs {
                if vfs.trash_empty_created_dir(dir).is_ok() {
                    job.record_change(&dir.path);
                    report.removed_dirs.push(dir.path.clone());
                }
            }
        }
        record.entry.undone = report.remaining.is_empty() && !report.cancelled;
        // Only what is certain: both still are what the move left.
        report.kept_copies = record
            .kept_copies
            .iter()
            .filter(|(source, copy, seen)| {
                seen.iter().all(Option::is_some) && [stamp(source), stamp(copy)] == *seen
            })
            .map(|(_, copy, _)| copy.clone())
            .collect();
        Ok(report)
    }
}
fn vacant(vfs: &dyn Vfs, path: &VPath) -> Result<()> {
    match vfs.stat(path) {
        Err(Error::NotFound(_)) => Ok(()),
        Ok(_) => Err(UndoError::Conflict),
        Err(e) => Err(e.into()),
    }
}
#[cfg(test)]
thread_local! {static MODE_FAILS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };}

// A merged move records exactly the source directories that it removed.
fn restore_parent(
    vfs: &dyn Vfs,
    parent: &VPath,
    dirs: &mut HashMap<VPath, RestoreDir>,
) -> Result<()> {
    let mut missing = Vec::new();
    let mut path = parent.clone();
    loop {
        match dirs.get(&path) {
            None => {
                if vfs.stat(&path).map_err(|_| UndoError::Io)?.kind != EntryKind::Dir {
                    return Err(UndoError::Io);
                }
                break;
            }
            Some(RestoreDir {
                created: Some(created),
                ..
            }) => {
                if !created.matches_current() {
                    return Err(UndoError::Conflict);
                }
            }
            Some(RestoreDir { mode, .. }) => {
                vacant(vfs, &path)?;
                missing.push((path.clone(), *mode));
            }
        }
        path = path.parent().ok_or(UndoError::Io)?;
    }
    for (path, mode) in missing.into_iter().rev() {
        if mode.is_some() {
            // A private folder must not come back readable for everyone, not even for a moment.
            std::os::unix::fs::DirBuilderExt::mode(&mut std::fs::DirBuilder::new(), 0o700)
                .create(path.path())
                .map_err(|e| crate::error::from_io("Ordner anlegen", path.path(), e))?;
            let set = vfs.set_metadata(&path, mode, None);
            #[cfg(test)]
            let set = if MODE_FAILS.get() {
                Err(Error::Disconnected)
            } else {
                set
            };
            if let Err(error) = set {
                // Empty again, so the next attempt starts over.
                let _ = std::fs::remove_dir(path.path());
                return Err(error.into());
            }
        } else {
            vfs.mkdir(&path)?;
        }
        let created = Some(CreatedDir::capture(path.clone()));
        dirs.insert(path, RestoreDir { mode, created });
    }
    Ok(())
}

#[cfg(test)]
thread_local! {static SPACE: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };}
fn free_space(vfs: &dyn Vfs, path: &VPath) -> Option<u64> {
    #[cfg(test)]
    if let Some(bytes) = SPACE.get() {
        return Some(bytes);
    }
    vfs.space_free(path).map(|space| space.available)
}

/// Brings an entry back from another drive, the way a move would take it there: copy, read
/// back, and remove at the target only what is proven to be the same. Nothing at the original
/// place is replaced. `partial`: the entry is now split between both places.
fn move_back(
    item: &mut Item,
    original: &VPath,
    vfs: &dyn Vfs,
    job: &JobHandle,
    partial: &mut bool,
) -> Result<()> {
    let parent = original.parent().ok_or(UndoError::Io)?;
    let folder = item.fingerprint.kind == EntryKind::Dir;
    if item.back.is_none()
        && !folder
        && free_space(vfs, &parent).is_some_and(|free| free < item.fingerprint.size)
    {
        return Err(UndoError::NoSpace);
    }
    let empty = HashMap::new();
    let earlier = item.back.as_ref().map_or(&empty, |back| &back.proofs);
    let report = crate::ops::move_as(
        vfs,
        &item.target,
        vfs,
        original,
        earlier,
        &job.without_tracking(),
    );
    if report.done.contains(&item.target) {
        item.back = None;
        return Ok(());
    }
    let before = item.back.take().unwrap_or_default();
    let root = report
        .created_dirs
        .into_iter()
        .find(|dir| dir.path == *original)
        .or(before.root);
    // Copied back and not removed at the target: these exist twice now. An attempt that
    // stopped early has not come to all of them again.
    let mut proofs = before.proofs;
    proofs.extend(report.proofs);
    proofs.retain(|path, proof| !proof.source.is_dir() && !report.done.contains(path));
    let both = !proofs.is_empty();
    *partial = both || !report.done.is_empty();
    item.back = (root.is_some() || both).then_some(Back { root, proofs });
    let reason = match report.failed.into_iter().next() {
        // Something new lies in the folder at the target.
        Some((_, Error::DirectoryNotEmpty(_))) => UndoError::Partial,
        // Another drive is mounted in it: that one stays where it is.
        Some((_, Error::MountPoint(_))) => UndoError::Partial,
        Some((_, Error::SourceRetained(_))) => UndoError::Retained,
        Some((_, Error::PermissionDenied(_))) => UndoError::Denied,
        Some((_, Error::Io { source, .. }))
            if matches!(
                source.kind(),
                std::io::ErrorKind::StorageFull | std::io::ErrorKind::QuotaExceeded
            ) =>
        {
            UndoError::NoSpace
        }
        Some((_, error)) => error.into(),
        None if report.cancelled => UndoError::Cancelled,
        None if !report.skipped.is_empty() => UndoError::Conflict,
        None => UndoError::Io,
    };
    // These two texts say themselves what stays where.
    *partial &= reason != UndoError::Partial && (folder || reason != UndoError::Retained);
    Err(reason)
}

fn revert(
    kind: UndoKind,
    job: &JobHandle,
    item: &mut Item,
    vfs: &dyn Vfs,
    trust_mtime: bool,
    dirs: &mut HashMap<VPath, RestoreDir>,
    partial: &mut bool,
) -> Result<()> {
    if let Some((meta, hash, review)) = &item.verified {
        use crate::sort::{transfer, Reason};
        let original = item.original.as_ref().ok_or(UndoError::Io)?;
        if !review.permits(original, &item.target) {
            return Err(UndoError::Changed);
        }
        let map = |r| match r {
            Reason::SourceChanged | Reason::VerificationFailed => UndoError::Changed,
            Reason::TargetExists => UndoError::Conflict,
            _ => UndoError::Io,
        };
        transfer::verify(item.target.path(), meta, *hash, job).map_err(map)?;
        vacant(vfs, original)?;
        restore_parent(vfs, &original.parent().ok_or(UndoError::Io)?, dirs)?;
        transfer::move_verified(&item.target, original, meta, Some(*hash), job).map_err(map)?;
        return Ok(());
    }
    let current = Fingerprint::read(vfs, &item.target)?;
    let expected = item.fingerprint;
    if current.kind != expected.kind
        || (current.kind != EntryKind::Dir
            && (current.size != expected.size
                || (trust_mtime
                    && (current.modified.is_none() || current.modified != expected.modified))))
    {
        return Err(UndoError::Changed);
    }
    match kind {
        UndoKind::Move | UndoKind::Rename => {
            let original = item.original.clone().ok_or(UndoError::Io)?;
            match &item.back {
                // A folder this undo has begun at the original place takes the rest.
                Some(Back {
                    root: Some(root), ..
                }) => {
                    if !root.matches_current() {
                        return Err(UndoError::Conflict);
                    }
                }
                // A file it copied back is there; its proof decides about the one at the target.
                Some(_) => {}
                None => {
                    vacant(vfs, &original)?;
                    let parent = original.parent().ok_or(UndoError::Io)?;
                    restore_parent(vfs, &parent, dirs)?;
                    match vfs.rename(&item.target, &original, ReplaceMode::NoReplace) {
                        Err(Error::Io { source, .. })
                            if source.kind() == std::io::ErrorKind::CrossesDevices => {}
                        renamed => return renamed.map_err(Into::into),
                    }
                }
            }
            move_back(item, &original, vfs, job, partial)?;
        }
        UndoKind::Delete => return Err(UndoError::NoTrash),
        UndoKind::Trash => {
            let original = item.original.as_ref().ok_or(UndoError::Io)?;
            vacant(vfs, original)?;
            #[cfg(not(target_os = "linux"))]
            return Err(UndoError::Unsupported);
            #[cfg(target_os = "linux")]
            {
                let entries = trash::os_limited::list().map_err(|_| UndoError::Io)?;
                let (target, entry) = trash_target(
                    &entries,
                    original,
                    item.trash_identity.ok_or(UndoError::Changed)?,
                )?;
                if target != item.target {
                    return Err(UndoError::Changed);
                }
                crate::trash_move::restore(vec![entry.clone()])
                    .map_err(|(_, reason)| reason.map(UndoError::from).unwrap_or(UndoError::Io))?;
            }
        }
        UndoKind::Copy | UndoKind::MakeDir | UndoKind::MakeFile => {
            if kind == UndoKind::MakeDir && !vfs.list(&item.target)?.is_empty() {
                return Err(UndoError::Changed);
            }
            // Only an untouched, still empty file may go; anything written into it is kept.
            if kind == UndoKind::MakeFile && vfs.stat(&item.target)?.size != 0 {
                return Err(UndoError::Changed);
            }
            vfs.trash(&item.target)?;
        }
    }
    Ok(())
}
#[cfg(target_os = "linux")]
fn trash_target<'a>(
    entries: &'a [trash::TrashItem],
    original: &VPath,
    identity: (u64, u64),
) -> Result<(VPath, &'a trash::TrashItem)> {
    let mut found = None;
    for entry in entries
        .iter()
        .filter(|e| e.original_path() == original.path())
    {
        // Linux IDs are .trashinfo paths. Keep the actual root and collision suffix.
        let info = std::path::Path::new(&entry.id);
        let root = info
            .parent()
            .and_then(|p| p.parent())
            .ok_or(UndoError::Io)?;
        let target = VPath::local(
            root.join("files")
                .join(info.file_stem().ok_or(UndoError::Io)?),
        )?;
        if stamp(&target).map(|s| (s.0, s.1)) == Some(identity) {
            if found.is_some() {
                return Err(UndoError::Conflict);
            }
            found = Some((target, entry));
        }
    }
    found.ok_or(UndoError::NotFound)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::Path;
    fn p(path: impl AsRef<Path>) -> VPath {
        VPath::local(path).unwrap()
    }
    #[test]
    fn a_copy_whose_name_leads_to_another_file_is_not_recorded() {
        use std::os::unix::fs::MetadataExt;
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("copy");
        std::fs::write(&file, "mine").unwrap();
        let meta = std::fs::metadata(&file).unwrap();
        let path = VPath::local(&file).unwrap();
        let written = HashMap::from([(path.clone(), (meta.dev(), meta.ino()))]);
        let paths = std::slice::from_ref(&path);
        let journal = UndoJournal::new();
        let recorded = journal.record_copy_written(paths, false, Vec::new(), &written);
        assert!(matches!(recorded, Ok(Some(_))));
        std::fs::rename(&file, tmp.path().join("moved")).unwrap();
        std::fs::write(&file, "else").unwrap();
        let recorded = journal.record_copy_written(paths, false, Vec::new(), &written);
        assert_eq!(recorded, Err(UndoError::Changed));
    }

    #[test]
    fn presentation_uses_original_name_and_root_count() {
        let item = |name: &str| Item {
            verified: None,
            target: p(format!("/trash/{name}-internal")),
            original: Some(p(format!("/source/{name}"))),
            fingerprint: Fingerprint {
                kind: EntryKind::File,
                size: 0,
                modified: None,
            },
            done: false,
            back: None,
            trash_identity: None,
        };
        let record = Record {
            entry: UndoEntry {
                id: 1,
                time: SystemTime::UNIX_EPOCH,
                label: String::new(),
                first: String::new(),
                more: 0,
                remote: None,
                blocked: None,
                kind: UndoKind::Trash,
                undone: false,
            },
            items: vec![item("first.txt"), item("second.txt")],
            created_dirs: Vec::new(),
            restore_dirs: HashMap::new(),
            kept_copies: Vec::new(),
        };
        let shown = present_record(&record);
        assert_eq!(shown.first, "first.txt");
        assert_eq!(shown.more, 1);
        assert!(!shown.undone);
    }

    #[test]
    fn missing_targets_and_missing_original_parents_are_distinct() {
        let root = tempfile::tempdir().unwrap();
        let original = root.path().join("original");
        fs::create_dir(&original).unwrap();
        let missing_target = (p(original.join("gone")), p(root.path().join("gone")));
        let missing_parent = (p(original.join("parent")), p(root.path().join("parent")));
        let good = (
            p(root.path().join("restored")),
            p(root.path().join("present")),
        );
        for (_, target) in [&missing_target, &missing_parent, &good] {
            fs::write(target.path(), b"same").unwrap();
        }
        let journal = UndoJournal::new();
        let id = journal
            .record_move(
                &[missing_target.clone(), missing_parent.clone(), good.clone()],
                false,
            )
            .unwrap()
            .unwrap();
        fs::remove_dir(&original).unwrap();
        fs::remove_file(missing_target.1.path()).unwrap();
        let report = journal.undo(id, &LocalVfs, &JobHandle::silent()).unwrap();
        assert_eq!(
            report.failed,
            [
                (missing_target.1, UndoError::NotFound),
                (missing_parent.1, UndoError::Io)
            ]
        );
        assert_eq!(report.done, [good.1]);
        assert_eq!(fs::read(good.0.path()).unwrap(), b"same");
    }

    #[test]
    fn size_only_undo_accepts_an_absent_recorded_timestamp_and_rejects_a_changed_size() {
        let root = tempfile::tempdir().unwrap();
        let (original, target) = moved(root.path(), "sample");
        let journal = UndoJournal::new();
        let id = journal
            .record_pairs_with_stat(
                UndoKind::Move,
                &[(original.clone(), target.clone())],
                false,
                Vec::new(),
                Vec::new(),
                |path| {
                    let mut entry = LocalVfs.stat(path)?;
                    entry.modified = None;
                    Ok(entry)
                },
            )
            .unwrap()
            .unwrap();
        let job = JobHandle::silent();
        assert_eq!(
            journal.undo(id, &LocalVfs, &job).unwrap().failed[0].1,
            UndoError::Changed
        );
        fs::write(target.path(), b"larger").unwrap();
        assert_eq!(
            journal
                .undo_with(id, &LocalVfs, &job, &|_| false)
                .unwrap()
                .failed[0]
                .1,
            UndoError::Changed
        );
        fs::write(target.path(), b"abc").unwrap();
        assert_eq!(
            journal
                .undo_with(id, &LocalVfs, &job, &|_| false)
                .unwrap()
                .done,
            [target]
        );
        assert_eq!(fs::read(original.path()).unwrap(), b"abc");
    }

    #[test]
    fn directory_only_journal_survives_cancellation_and_does_not_trash_replacement() {
        let root = tempfile::tempdir().unwrap();
        let target = p(root.path().join("out"));
        LocalVfs.mkdir(&target).unwrap();
        let own = CreatedDir::capture(target.clone());
        let job = JobHandle::silent();
        job.cancel();
        let source = p(root.path().join("source"));
        fs::write(source.path(), b"payload").unwrap();
        let copied = crate::ops::copy(&LocalVfs, &[source], &LocalVfs, &target, None, &job);
        assert!(copied.cancelled);
        assert!(copied.created.is_empty());
        let journal = UndoJournal::new();
        let id = journal
            .record_copy_with_dirs(&[], false, vec![own])
            .unwrap()
            .unwrap();
        fs::rename(target.path(), root.path().join("old-out")).unwrap();
        LocalVfs.mkdir(&target).unwrap();
        let report = journal.undo(id, &LocalVfs, &JobHandle::silent()).unwrap();
        assert!(report.removed_dirs.is_empty());
        assert!(target.path().is_dir());
        assert!(journal.list()[0].undone);
    }

    #[test]
    fn undo_removes_empty_copied_directories_deepest_first() {
        let root = tempfile::tempdir().unwrap();
        let source = p(root.path().join("tree"));
        let dest = p(root.path().join("out"));
        fs::create_dir_all(source.path().join("empty")).unwrap();
        fs::create_dir(dest.path()).unwrap();
        let job = JobHandle::silent();
        let copied = crate::ops::copy(&LocalVfs, &[source], &LocalVfs, &dest, None, &job);
        assert!(copied.failed.is_empty());
        let journal = UndoJournal::new();
        let paths: Vec<_> = copied.created.into_iter().map(|(_, dest)| dest).collect();
        let id = journal
            .record_copy_with_dirs(&paths, false, copied.created_dirs)
            .unwrap()
            .unwrap();
        let result = journal.undo(id, &LocalVfs, &job).unwrap();
        assert_eq!(
            result.removed_dirs,
            [
                p(dest.path().join("tree/empty")),
                p(dest.path().join("tree"))
            ]
        );
        assert!(dest.path().is_dir());
        assert!(!dest.path().join("tree").exists());
    }

    #[test]
    fn undo_removes_empty_extracted_directory() {
        use crate::archive::{pack, ArchiveVfs, Format};
        let root = tempfile::tempdir().unwrap();
        let empty = p(root.path().join("empty"));
        let archive = p(root.path().join("sample.zip"));
        let dest = p(root.path().join("out"));
        fs::create_dir(empty.path()).unwrap();
        fs::create_dir(dest.path()).unwrap();
        let job = JobHandle::silent();
        assert!(pack(&LocalVfs, &[empty], &archive, Format::Zip, &job)
            .failed
            .is_empty());
        let source = ArchiveVfs::open_local(archive.path()).unwrap();
        let inner = VPath::archive(archive, "/empty").unwrap();
        let report = crate::ops::copy(&source, &[inner], &LocalVfs, &dest, None, &job);
        assert!(report.failed.is_empty());
        let journal = UndoJournal::new();
        let id = journal
            .record_copy_with_dirs(&[], false, report.created_dirs)
            .unwrap()
            .unwrap();
        let result = journal.undo(id, &LocalVfs, &job).unwrap();
        assert_eq!(result.removed_dirs, [p(dest.path().join("empty"))]);
        assert!(!dest.path().join("empty").exists());
    }

    #[test]
    fn copy_journal_filters_directories_without_losing_files() {
        let root = tempfile::tempdir().unwrap();
        let dir = p(root.path().join("existing"));
        fs::create_dir(dir.path()).unwrap();
        let file = p(dir.path().join("ours"));
        fs::write(file.path(), b"payload").unwrap();
        let journal = UndoJournal::new();
        let id = journal
            .record_copy_created(&[dir.clone(), file.clone()], false)
            .unwrap()
            .unwrap();
        let result = journal.undo(id, &LocalVfs, &JobHandle::silent()).unwrap();
        assert_eq!(result.done, [file]);
        assert!(result.removed_dirs.is_empty());
        assert!(dir.path().is_dir());
    }

    #[cfg(unix)]
    #[test]
    fn merged_move_restores_two_files_and_empty_child_without_birth_time() {
        let root = tempfile::tempdir().unwrap();
        let parent = p(root.path().join("original"));
        let empty = p(parent.path().join("empty"));
        let pairs =
            ["one", "two"].map(|name| (p(parent.path().join(name)), p(root.path().join(name))));
        for (_, target) in &pairs {
            fs::write(target.path(), b"payload").unwrap();
        }
        let journal = UndoJournal::new();
        let id = journal
            .record_move_with_dirs(
                &pairs,
                false,
                Vec::new(),
                [&parent, &empty]
                    .map(|path| RemovedDir {
                        path: path.clone(),
                        mode: Some(0o700),
                    })
                    .to_vec(),
            )
            .unwrap()
            .unwrap();
        // Simulate a filesystem without birth time on a previously recreated parent.
        fs::create_dir(parent.path()).unwrap();
        let mut identity = CreatedDir::capture(parent.clone());
        identity.identity.as_mut().unwrap().2 = None;
        journal.state.lock().unwrap().records[0]
            .restore_dirs
            .insert(
                parent,
                RestoreDir {
                    mode: None,
                    created: Some(identity),
                },
            );
        let result = journal.undo(id, &LocalVfs, &JobHandle::silent()).unwrap();
        assert!(result.failed.is_empty());
        assert_eq!(result.done.len(), 2);
        for (original, _) in &pairs {
            assert_eq!(fs::read(original.path()).unwrap(), b"payload");
        }
        assert!(empty.path().is_dir());
        let mode = LocalVfs.stat(&empty).unwrap().mode.unwrap();
        assert_eq!(mode & 0o777, 0o700);
    }

    fn moved(dir: &Path, name: &str) -> (VPath, VPath) {
        let a = p(dir.join(name));
        let b = p(dir.join(format!("{name}-new")));
        fs::write(a.path(), b"abc").unwrap();
        LocalVfs.rename(&a, &b, ReplaceMode::NoReplace).unwrap();
        (a, b)
    }
    #[test]
    fn transfer_report_tracks_actual_targets_and_successful_replacements() {
        use crate::ops::{self, Conflict, ConflictResolver, Resolution};
        struct Choose(Resolution);
        impl ConflictResolver for Choose {
            fn resolve(&self, _: &Conflict) -> Resolution {
                self.0
            }
        }
        let d = tempfile::tempdir().unwrap();
        let source = p(d.path().join("a"));
        let dest = p(d.path().join("dest"));
        fs::write(source.path(), "new").unwrap();
        fs::create_dir(dest.path()).unwrap();
        fs::write(dest.path().join("a"), "old").unwrap();
        let report = ops::copy(
            &LocalVfs,
            std::slice::from_ref(&source),
            &LocalVfs,
            &dest,
            Some(&Choose(Resolution::KeepBoth)),
            &JobHandle::silent(),
        );
        assert!(!report.replaced);
        assert_eq!(
            report.created,
            vec![(source.clone(), p(dest.path().join("a (2)")))]
        );
        let report = ops::copy(
            &LocalVfs,
            std::slice::from_ref(&source),
            &LocalVfs,
            &dest,
            Some(&Choose(Resolution::Overwrite)),
            &JobHandle::silent(),
        );
        assert!(report.replaced);
        assert!(report.created.is_empty());
        let target = p(d.path().join("moved"));
        fs::create_dir(target.path()).unwrap();
        let report = ops::move_with_strategy(
            &LocalVfs,
            std::slice::from_ref(&source),
            &LocalVfs,
            &target,
            None,
            &JobHandle::silent(),
            ops::MoveStrategy::ForceCopy,
        );
        assert_eq!(
            report.created,
            vec![(source.clone(), p(target.path().join("a")))]
        );
        let journal = UndoJournal::new();
        let id = journal
            .record_move(&report.created, report.replaced)
            .unwrap()
            .unwrap();
        assert!(journal
            .undo(id, &LocalVfs, &JobHandle::silent())
            .unwrap()
            .remaining
            .is_empty());
        assert_eq!(fs::read_to_string(source.path()).unwrap(), "new");
    }

    #[test]
    fn panicking_undo_quarantines_only_the_interrupted_record() {
        let d = tempfile::tempdir().unwrap();
        let pairs = [moved(d.path(), "a"), moved(d.path(), "b")];
        let journal = UndoJournal::new();
        let id = journal.record_move(&pairs, false).unwrap().unwrap();
        let mut job = JobHandle::silent();
        job.track_changes();
        let calls = std::cell::Cell::new(0);
        let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            journal.undo_with(id, &LocalVfs, &job, &|_| {
                if calls.replace(1) == 1 {
                    panic!("interrupted after one move");
                }
                true
            })
        }));
        assert!(panic.is_err());
        assert!(!journal.state.is_poisoned());
        assert_eq!(pairs.iter().filter(|(p, _)| p.path().exists()).count(), 1);
        let partial = journal.interrupted_undo(id, &job.interrupted_report().done);
        assert_eq!(partial.done.len(), 1);
        assert_eq!(partial.remaining.len(), 1);
        assert_eq!(partial.items.len(), 1);
        assert!(partial.items[0].original.as_ref().unwrap().path().exists());
        assert_eq!(journal.list()[0].blocked, Some(UndoError::Uncertain));
        assert_eq!(
            journal.undo(id, &LocalVfs, &job).unwrap_err(),
            UndoError::Uncertain
        );
        let pair = moved(d.path(), "c");
        let next = journal.record_move(&[pair], false).unwrap().unwrap();
        assert_eq!(journal.undo(next, &LocalVfs, &job).unwrap().done.len(), 1);
    }

    #[test]
    fn journal_clears_an_existing_poison() {
        let journal = UndoJournal::new();
        let _ = std::panic::catch_unwind(|| {
            let _guard = journal.state.lock().unwrap();
            panic!("poison");
        });
        assert!(journal.state.is_poisoned());
        assert!(journal.list().is_empty());
        assert!(!journal.state.is_poisoned());
    }

    #[test]
    fn move_back_and_double_undo() {
        let d = tempfile::tempdir().unwrap();
        let pair = moved(d.path(), "a");
        let j = UndoJournal::new();
        let id = j
            .record_move(std::slice::from_ref(&pair), false)
            .unwrap()
            .unwrap();
        let r = j.undo(id, &LocalVfs, &JobHandle::silent()).unwrap();
        assert_eq!(r.done, vec![pair.1.clone()]);
        assert!(r.remaining.is_empty());
        assert_eq!(fs::read(pair.0.path()).unwrap(), b"abc");
        assert!(!pair.1.path().exists());
        assert_eq!(
            j.undo(id, &LocalVfs, &JobHandle::silent()).unwrap_err(),
            UndoError::AlreadyUndone
        );
        assert!(j.last_undoable().is_none());
    }
    #[test]
    fn rename_back() {
        let d = tempfile::tempdir().unwrap();
        let (a, b) = moved(d.path(), "a");
        let j = UndoJournal::new();
        let id = j.record_rename(&a, &b, false).unwrap().unwrap();
        assert!(j
            .undo(id, &LocalVfs, &JobHandle::silent())
            .unwrap()
            .failed
            .is_empty());
        assert!(a.path().exists());
    }
    #[test]
    fn changed_size_and_nanosecond_mtime_are_rejected() {
        let d = tempfile::tempdir().unwrap();
        let (a, b) = moved(d.path(), "a");
        let j = UndoJournal::new();
        let t = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000);
        fs::File::open(b.path()).unwrap().set_modified(t).unwrap();
        let id = j.record_rename(&a, &b, false).unwrap().unwrap();
        fs::File::open(b.path())
            .unwrap()
            .set_modified(t + std::time::Duration::from_nanos(1))
            .unwrap();
        let r = j.undo(id, &LocalVfs, &JobHandle::silent()).unwrap();
        assert_eq!(r.failed[0].1, UndoError::Changed);
        fs::write(b.path(), b"longer").unwrap();
        let r = j.undo(id, &LocalVfs, &JobHandle::silent()).unwrap();
        assert_eq!(r.failed[0].1, UndoError::Changed);
        assert!(!a.path().exists());
    }
    #[test]
    fn conflict_partial_failure_and_retry() {
        let d = tempfile::tempdir().unwrap();
        let a = moved(d.path(), "a");
        let b = moved(d.path(), "b");
        let j = UndoJournal::new();
        let id = j
            .record_move(&[a.clone(), b.clone()], false)
            .unwrap()
            .unwrap();
        fs::write(b.0.path(), b"keep").unwrap();
        let r = j.undo(id, &LocalVfs, &JobHandle::silent()).unwrap();
        assert_eq!(r.done, vec![a.1.clone()]);
        assert_eq!(r.failed[0].1, UndoError::Conflict);
        assert_eq!(r.remaining, vec![b.1.clone()]);
        assert!(!j.list()[0].undone);
        assert_eq!(fs::read(b.0.path()).unwrap(), b"keep");
        fs::remove_file(b.0.path()).unwrap();
        let r = j.undo(id, &LocalVfs, &JobHandle::silent()).unwrap();
        assert_eq!(r.done, vec![b.1]);
        assert!(j.list()[0].undone);
    }
    #[test]
    fn nonlocal_and_replacement_skip_entire_batch_before_io() {
        let j = UndoJournal::new();
        let local = p("/does-not-exist");
        let remote = VPath::sftp("test", "/a").unwrap();
        assert_eq!(
            j.record_move(
                &[
                    (local.clone(), local.clone()),
                    (remote.clone(), local.clone())
                ],
                false
            )
            .unwrap(),
            None
        );
        assert_eq!(
            j.record_move(&[(local.clone(), local.clone())], true)
                .unwrap(),
            None
        );
        assert_eq!(j.record_rename(&local, &local, true).unwrap(), None);
        assert_eq!(
            j.record_copy_created(&[local.clone(), remote.clone()], false)
                .unwrap(),
            None
        );
        assert_eq!(j.record_copy_created(&[local], true).unwrap(), None);
        assert_eq!(j.record_make_dir(&remote).unwrap(), None);
        assert_eq!(
            j.record_trash(&OpReport {
                done: vec![remote],
                ..Default::default()
            })
            .unwrap(),
            None
        );
        assert!(j.list().is_empty());
    }
    #[test]
    fn bounded_newest_first_and_missing_id() {
        let d = tempfile::tempdir().unwrap();
        let path = p(d.path());
        let j = UndoJournal::new();
        for _ in 0..201 {
            j.record_make_dir(&path).unwrap();
        }
        let entries = j.list();
        assert_eq!(entries.len(), 200);
        assert_eq!(entries[0].id, 201);
        assert_eq!(entries[199].id, 2);
        assert_eq!(j.last_undoable().unwrap().id, 201);
        assert_eq!(
            j.undo(1, &LocalVfs, &JobHandle::silent()).unwrap_err(),
            UndoError::NotFound
        );
    }
    #[test]
    fn cancellation_preserves_pending_items() {
        let d = tempfile::tempdir().unwrap();
        let pair = moved(d.path(), "a");
        let j = UndoJournal::new();
        let id = j
            .record_move(std::slice::from_ref(&pair), false)
            .unwrap()
            .unwrap();
        let job = JobHandle::silent();
        job.cancel();
        let r = j.undo(id, &LocalVfs, &job).unwrap();
        assert!(r.cancelled);
        assert_eq!(r.remaining, vec![pair.1]);
        assert!(r.done.is_empty());
        assert!(!j.list()[0].undone);
    }
    #[test]
    fn make_dir_rejects_nonempty_directory() {
        let d = tempfile::tempdir().unwrap();
        let j = UndoJournal::new();
        let path = p(d.path());
        let id = j.record_make_dir(&path).unwrap().unwrap();
        fs::write(d.path().join("new"), b"keep").unwrap();
        assert_eq!(
            j.undo(id, &LocalVfs, &JobHandle::silent()).unwrap().failed[0].1,
            UndoError::Changed
        );
    }
    #[test]
    fn make_file_undo_refuses_a_file_that_got_content() {
        let d = tempfile::tempdir().unwrap();
        let j = UndoJournal::new();
        let empty = p(d.path().join("leer.txt"));
        fs::write(empty.path(), b"").unwrap();
        let id = j.record_make_file(&empty).unwrap().unwrap();
        assert_eq!(j.list()[0].label, "Datei anlegen");
        fs::write(empty.path(), b"geschrieben").unwrap();
        assert_eq!(
            j.undo(id, &LocalVfs, &JobHandle::silent()).unwrap().failed[0].1,
            UndoError::Changed
        );
        assert_eq!(fs::read(empty.path()).unwrap(), b"geschrieben");
        // A file that is not empty when recorded is not recorded at all.
        let full = p(d.path().join("voll.txt"));
        fs::write(full.path(), b"x").unwrap();
        assert_eq!(j.record_make_file(&full).unwrap_err(), UndoError::Changed);
        // Remote paths are not journaled.
        let remote = VPath::sftp("test", "/x").unwrap();
        assert_eq!(j.record_make_file(&remote).unwrap(), None);
    }
    #[cfg(target_os = "linux")]
    struct Env(Vec<(&'static str, Option<std::ffi::OsString>)>);
    #[cfg(target_os = "linux")]
    impl Drop for Env {
        fn drop(&mut self) {
            for (k, v) in &self.0 {
                match v {
                    Some(v) => std::env::set_var(k, v),
                    None => std::env::remove_var(k),
                }
            }
        }
    }
    #[cfg(target_os = "linux")]
    fn trash_env(dir: &Path) -> Env {
        let mut old = Vec::new();
        for (key, sub) in [("HOME", "home"), ("XDG_DATA_HOME", "data")] {
            old.push((key, std::env::var_os(key)));
            let path = dir.join(sub);
            fs::create_dir(&path).unwrap();
            std::env::set_var(key, path);
        }
        Env(old)
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn copy_to_trash_then_restore_and_empty_mkdir_to_trash() {
        let _lock = crate::vfs::ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let d = tempfile::tempdir().unwrap();
        let _env = trash_env(d.path());
        let j = UndoJournal::new();
        let file = p(d.path().join("copy"));
        fs::write(file.path(), b"copy").unwrap();
        let id = j
            .record_copy_created(std::slice::from_ref(&file), false)
            .unwrap()
            .unwrap();
        assert!(j
            .undo(id, &LocalVfs, &JobHandle::silent())
            .unwrap()
            .remaining
            .is_empty());
        assert!(!file.path().exists());
        assert!(trash::os_limited::list()
            .unwrap()
            .iter()
            .any(|i| i.original_path() == file.path()));
        crate::ops::restore_from_trash(std::slice::from_ref(&file)).unwrap();
        assert_eq!(fs::read(file.path()).unwrap(), b"copy");
        let folder = p(d.path().join("folder"));
        fs::create_dir(folder.path()).unwrap();
        let id = j.record_make_dir(&folder).unwrap().unwrap();
        assert!(j
            .undo(id, &LocalVfs, &JobHandle::silent())
            .unwrap()
            .remaining
            .is_empty());
        assert!(!folder.path().exists());
        let empty = p(d.path().join("leer.txt"));
        fs::write(empty.path(), b"").unwrap();
        let id = j.record_make_file(&empty).unwrap().unwrap();
        assert!(j
            .undo(id, &LocalVfs, &JobHandle::silent())
            .unwrap()
            .remaining
            .is_empty());
        assert!(!empty.path().exists());
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn trash_conflict_and_changed_payload_are_rejected() {
        let _lock = crate::vfs::ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let d = tempfile::tempdir().unwrap();
        let _env = trash_env(d.path());
        let j = UndoJournal::new();
        let file = p(d.path().join("trash"));
        fs::write(file.path(), b"old").unwrap();
        let trash = || {
            crate::ops::trash_items(&LocalVfs, std::slice::from_ref(&file), &JobHandle::silent())
        };
        let report = trash();
        let id = j.record_trash(&report).unwrap().unwrap();
        fs::write(file.path(), b"keep").unwrap();
        assert_eq!(
            j.undo(id, &LocalVfs, &JobHandle::silent()).unwrap().failed[0].1,
            UndoError::Conflict
        );
        fs::remove_file(file.path()).unwrap();
        let entries = trash::os_limited::list().unwrap();
        let (payload, _) = trash_target(&entries, &file, report.trashed[&file]).unwrap();
        fs::write(payload.path(), b"changed").unwrap();
        assert_eq!(
            j.undo(id, &LocalVfs, &JobHandle::silent()).unwrap().failed[0].1,
            UndoError::Changed
        );
        // Two names for the same inode and original path are ambiguous.
        fs::hard_link(payload.path(), file.path()).unwrap();
        assert_eq!(j.record_trash(&trash()).unwrap_err(), UndoError::Conflict);
        fs::write(file.path(), b"second").unwrap();
        let second = trash();
        fs::write(file.path(), b"third").unwrap();
        let third = trash();
        let id = j.record_trash(&second).unwrap().unwrap();
        assert!(j
            .undo(id, &LocalVfs, &JobHandle::silent())
            .unwrap()
            .failed
            .is_empty());
        assert_eq!(fs::read(file.path()).unwrap(), b"second");
        assert_eq!(fs::read(payload.path()).unwrap(), b"changed");
        assert!(j.record_trash(&third).unwrap().is_some());
    }

    #[test]
    fn a_folder_whose_mode_cannot_be_restored_receives_no_files() {
        use std::os::unix::fs::PermissionsExt;
        let root = tempfile::tempdir().unwrap();
        let parent = p(root.path().join("private"));
        let pairs =
            ["one", "two"].map(|name| (p(parent.path().join(name)), p(root.path().join(name))));
        for (_, target) in &pairs {
            fs::write(target.path(), b"secret").unwrap();
        }
        let journal = UndoJournal::new();
        let removed = RemovedDir {
            path: parent.clone(),
            mode: Some(0o700),
        };
        let id = journal
            .record_move_with_dirs(&pairs, false, Vec::new(), vec![removed])
            .unwrap()
            .unwrap();
        MODE_FAILS.set(true);
        let failed = journal.undo(id, &LocalVfs, &JobHandle::silent()).unwrap();
        MODE_FAILS.set(false);
        assert_eq!(failed.failed.len(), 2);
        assert!(pairs.iter().all(|(_, target)| target.path().exists()));
        let retried = journal.undo(id, &LocalVfs, &JobHandle::silent()).unwrap();
        assert!(retried.failed.is_empty(), "{:?}", retried.failed);
        let mode = fs::metadata(parent.path()).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
        assert_eq!(fs::read(parent.path().join("two")).unwrap(), b"secret");
    }
}

#[cfg(all(test, target_os = "linux"))]
pub(crate) mod drive_tests;
