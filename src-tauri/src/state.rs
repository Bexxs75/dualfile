//! Application state and the logic behind every command. No Tauri types in here: the
//! commands module only forwards, so everything is testable with a channel as event sink.

use crate::compare::{CompareStore, SyncStore};
use crate::conflict::{BridgeResolver, ConflictBridge, JobIdCell};
use crate::connections::{ConnectionState, RemoteParts};
use crate::convert::{
    delete_plan_dto, entry_dto, file_info_dto, io_error, job_status_dto, path_text, token_text,
    vpath_text, ConflictAnswerDto, CoreEventDto, DeletePlanDto, DeletePlanInput, DirectionDto,
    FileInfoDto, JobStatusDto, JobTitleDto, ListingDto, LoadedSettingsDto, PackFormatDto,
    RenameDto, RenameItemDto, SearchResultDto, SettingsDto, SkippedTrashDto, TrashEmptyDto,
    UiError,
};
use crate::plans::PlanStore;
use crate::plugins::{PluginParts, PluginState};
use crate::search::SearchStore;
use crate::validate::{
    check_name, parse_path, parse_paths_with, reject_archive_writes, reject_remote, reject_root,
    reject_roots, validate_settings, MAX_ITEMS, MAX_WATCHED, MSG_NO_REMOTE_TRASH,
};
use crate::watch::{WatchService, DEBOUNCE};
use dualfile_core::archive::{self, ArchiveLimits, ArchiveVfs, Budget};
use dualfile_core::connections::PROFILE_PATH_PREFIX;
use dualfile_core::jobs::{JobEvent, JobManager, JobSink, JobState, JobStatus};
use dualfile_core::lister;
use dualfile_core::multirename;
use dualfile_core::names::{check_batch, profile_for, validate_name_for, NameProfile};
use dualfile_core::ops::{self, JobHandle, OpReport};
use dualfile_core::poison::MutexExt;
use dualfile_core::settings;
use dualfile_core::undo::{RemoteOperation, UndoError, UndoKind};
use dualfile_core::vfs::{EntryKind, LocalVfs, Scheme, VPath, Vfs};
use dualfile_core::VfsRouter;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, Weak};
use std::time::{Duration, Instant};

/// Receives every event for the UI. Production: Tauri `emit("core-event", …)`.
pub trait EventSink: Send + Sync {
    fn emit(&self, event: CoreEventDto);
}

/// Progress events arrive per copied block; the UI gets at most one per interval and job.
pub const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);

#[derive(Default)]
pub struct Throttle {
    last: HashMap<u64, Instant>,
}

impl Throttle {
    pub fn allow(&mut self, job: u64, now: Instant, interval: Duration) -> bool {
        match self.last.get(&job) {
            Some(last) if now.saturating_duration_since(*last) < interval => false,
            _ => {
                self.last.insert(job, now);
                true
            }
        }
    }

    pub fn forget(&mut self, job: u64) {
        self.last.remove(&job);
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// A job over thousands of files must not flood the log with one line per file.
const MAX_LOGGED_FAILURES: usize = 20;

type JobWork = Box<dyn FnOnce(&JobHandle) -> OpReport + Send>;

/// Filesystem admission is separate from notification/log metadata.
struct JobPaths {
    dirs: Vec<String>,
    touched: Vec<String>,
}
impl From<Vec<String>> for JobPaths {
    fn from(dirs: Vec<String>) -> Self {
        Self {
            touched: dirs.clone(),
            dirs,
        }
    }
}
impl JobPaths {
    fn read(touched: Vec<String>) -> Self {
        Self {
            dirs: Vec::new(),
            touched,
        }
    }
}

struct JobMeta {
    name: String,
    title: Option<JobTitleDto>,
    /// Folders whose content a finished job may have changed (as the UI knows them: a local
    /// path or `ftp:<id>!<path>`).
    dirs: Vec<String>,
    undo: bool,
}

struct PendingJob {
    meta: JobMeta,
    cell: Arc<JobIdCell>,
}

/// The job sink of the core: turns core events into UI events.
struct Shared {
    sink: Arc<dyn EventSink>,
    conflicts: Arc<ConflictBridge>,
    errors: Arc<crate::item_error::ErrorBridge>,
    metas: Mutex<HashMap<u64, JobMeta>>,
    /// Name and folders of the job being submitted; picked up by its `Queued` event.
    pending: Mutex<Option<PendingJob>>,
    manager: OnceLock<Weak<JobManager>>,
    throttle: Mutex<Throttle>,
}

impl Shared {
    fn name_of(&self, id: u64) -> String {
        lock(&self.metas)
            .get(&id)
            .map(|meta| meta.name.clone())
            .unwrap_or_default()
    }

    fn status_dto(&self, id: u64, status: &JobStatus) -> JobStatusDto {
        let mut dto = job_status_dto(id, &self.name_of(id), status);
        dto.title = lock(&self.metas)
            .get(&id)
            .and_then(|meta| meta.title.clone());
        let undo = lock(&self.metas).get(&id).is_some_and(|meta| meta.undo);
        if let Some(paths) = status
            .report
            .as_ref()
            .and_then(|r| r.panic_changes.as_ref())
        {
            // Undo status is count-only. Never expose the journal's paths in job events.
            dto.panic_changes = Some(if undo {
                Vec::new()
            } else {
                paths.iter().map(vpath_text).collect()
            });
        }
        if (!undo && dto.panic_changes.is_some())
            || status.report.as_ref().is_some_and(|r| r.reviewed_transfer)
            || dto.title.as_ref().is_some_and(|title| {
                matches!(
                    title.kind.as_str(),
                    "rename" | "sync" | "trash" | "dupesTrash" | "sort"
                )
            })
        {
            if let Some(report) = status.report.as_ref() {
                dto.done_paths = report.done.iter().map(vpath_text).collect();
            }
        }
        if undo {
            if let Some(report) = status.report.as_ref() {
                dto.failed = report
                    .failed
                    .iter()
                    .map(|(_, error)| crate::convert::PathMessage {
                        kind: None,
                        path: String::new(),
                        message: match error {
                            dualfile_core::Error::Unsupported(code) => (*code).to_owned(),
                            _ => "io".into(),
                        },
                    })
                    .collect();
            }
        }
        dto
    }
    fn emit_status(&self, id: u64, status: &JobStatus) {
        self.sink.emit(CoreEventDto::Job {
            status: Box::new(self.status_dto(id, status)),
        });
    }

    /// Every item a finished job could not handle goes into the log with its cause. Only paths
    /// and the core's error texts are written, which never carry credentials.
    fn log_failures(&self, id: u64) {
        let Some(report) = self
            .manager
            .get()
            .and_then(Weak::upgrade)
            .and_then(|m| m.status(id))
            .and_then(|status| status.report)
        else {
            return;
        };
        let failed: Vec<_> = report
            .failed
            .iter()
            .filter(|(_, error)| !matches!(error, dualfile_core::Error::Cancelled))
            .collect();
        if failed.is_empty() {
            return;
        }
        let undo = lock(&self.metas).get(&id).is_some_and(|meta| meta.undo);
        let private = failed.iter().any(|(_, error)| {
            matches!(
                error,
                dualfile_core::Error::NameRejected { .. }
                    | dualfile_core::Error::NameScanIncomplete
                    | dualfile_core::Error::InvalidName(_)
            )
        });
        if undo || private {
            for (_, error) in failed.iter().take(MAX_LOGGED_FAILURES) {
                let code = match error {
                    dualfile_core::Error::Unsupported(code) if undo => code,
                    _ => crate::convert::error_kind(error),
                };
                log::error!("Auftrag {id} fehlgeschlagen: {code}");
            }
            return;
        }
        let (name, dirs) = {
            let metas = lock(&self.metas);
            metas.get(&id).map_or_else(
                || (String::new(), Vec::new()),
                |meta| (meta.name.clone(), meta.dirs.clone()),
            )
        };
        log::error!(
            "Auftrag \"{name}\" mit {} Fehler(n) beendet; betroffene Ordner: {}",
            failed.len(),
            dirs.join(", ")
        );
        for (path, error) in failed.iter().take(MAX_LOGGED_FAILURES) {
            log::error!("  {} fehlgeschlagen. Ursache: {error}", vpath_text(path));
        }
        if failed.len() > MAX_LOGGED_FAILURES {
            log::error!("  … und {} weitere", failed.len() - MAX_LOGGED_FAILURES);
        }
    }

    fn emit_current(&self, id: u64) {
        let manager = self.manager.get().and_then(Weak::upgrade);
        if let Some(status) = manager.and_then(|m| m.status(id)) {
            self.emit_status(id, &status);
        }
    }
}

impl JobSink for Shared {
    fn event(&self, event: JobEvent) {
        match event {
            JobEvent::Queued(id) => {
                if let Some(pending) = lock(&self.pending).take() {
                    pending.cell.set(id);
                    lock(&self.metas).insert(id, pending.meta);
                }
                self.emit_current(id);
            }
            JobEvent::Started(id) => self.emit_current(id),
            JobEvent::Progress(id, status) => {
                // Zustandswechsel (Pause, Warten) dürfen nie von der Drosselung verschluckt werden:
                // ein pausierter Worker sendet danach keine Ereignisse mehr.
                if bypasses_throttle(status.state)
                    || lock(&self.throttle).allow(id, Instant::now(), PROGRESS_INTERVAL)
                {
                    self.emit_status(id, &status);
                }
            }
            JobEvent::Finished(id, _) => {
                self.conflicts.forget(id);
                self.errors.forget(id);
                lock(&self.throttle).forget(id);
                self.log_failures(id);
                self.emit_current(id);
                let dirs = lock(&self.metas)
                    .get(&id)
                    .map(|meta| meta.dirs.clone())
                    .unwrap_or_default();
                for dir in dirs {
                    self.sink.emit(CoreEventDto::DirChanged { path: dir });
                }
            }
        }
    }
}

/// Nur laufende Fortschrittsmeldungen werden gedrosselt; jeder andere Zustand geht sofort raus.
fn bypasses_throttle(state: JobState) -> bool {
    state != JobState::Running
}

/// `Kopieren: name (+2)`, like the mock API.
pub fn describe(verb: &str, paths: &[VPath]) -> String {
    let first = first_name(paths);
    match paths.len() {
        0 | 1 => format!("{verb}: {first}"),
        more => format!("{verb}: {first} (+{})", more - 1),
    }
}

fn first_name(paths: &[VPath]) -> String {
    paths
        .first()
        .and_then(|path| path.path().file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Language-neutral counterpart of [`describe`] (`kind` is the key the UI translates).
pub fn title_of(kind: &str, paths: &[VPath]) -> JobTitleDto {
    JobTitleDto::new(kind, first_name(paths), paths.len().saturating_sub(1))
}

/// Server locations have no watcher; the UI reloads them by hand (and gets a `dirChanged` for
/// what its own jobs changed).
fn is_remote_text(raw: &str) -> bool {
    [
        "ftp:",
        "sftp:",
        "smb:",
        "webdav:",
        "plugin:",
        PROFILE_PATH_PREFIX,
    ]
    .iter()
    .any(|prefix| raw.starts_with(prefix))
}

/// What to watch for a location: the folder itself, or for a location inside an archive the
/// folder of the outermost archive file (a change of the archive file is reported as a change
/// of that folder).
fn watch_target(path: &VPath) -> PathBuf {
    let mut outermost = path;
    while let Some(outer) = outermost.outer() {
        outermost = outer;
    }
    if path.scheme() == Scheme::Archive {
        outermost
            .path()
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| outermost.path().to_path_buf())
    } else {
        outermost.path().to_path_buf()
    }
}

fn parent_dirs(paths: &[VPath]) -> Vec<String> {
    let set: BTreeSet<String> = paths
        .iter()
        .filter_map(VPath::parent)
        .map(|parent| vpath_text(&parent))
        .collect();
    set.into_iter().collect()
}

/// True if both locations lie in the same place: the same folder tree, the same archive or
/// the same server connection.
fn same_place(a: &VPath, b: &VPath) -> bool {
    a.scheme() == b.scheme() && a.conn_id() == b.conn_id() && a.outer() == b.outer()
}

/// `xdg-open <path>` as an argument list (no shell). The path is absolute, so it can never
/// be taken for an option.
pub fn xdg_open_command(path: &Path) -> Command {
    let mut command = Command::new("xdg-open");
    dualfile_core::appenv::apply_clean_env(&mut command);
    dualfile_core::appenv::apply_external_current_dir(&mut command);
    command
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
}

/// Start the opener and surface an immediate failure instead of silently doing nothing.
/// `xdg-open` exits non-zero at once when it finds no handler (e.g. the desktop environment was
/// not detected, or no default application is set); previously its exit code and stderr were
/// discarded, so a failed open produced no feedback at all. A handler that keeps running — the
/// normal case — is detached after a short grace, exactly as before.
pub(crate) fn open_with_system(path: &Path) -> Result<(), UiError> {
    if dualfile_core::packaging::packaging() == dualfile_core::packaging::Packaging::Flatpak {
        // The runtime xdg-open forwards to OpenURI. Await its result, including a
        // delayed portal rejection; the native opener's short grace is insufficient.
        return open_flatpak_reporting(xdg_open_command(path));
    }
    spawn_opener_reporting(xdg_open_command(path))
}

/// Wait for the portal/host helper, retaining a bounded diagnostic on failure.
pub(crate) fn open_flatpak_reporting(command: Command) -> Result<(), UiError> {
    dualfile_core::places_pool::helpers()
        .run(std::time::Duration::from_millis(120_200), move || {
            wait_for_flatpak_opener(command)
        })
        .unwrap_or_else(|| {
            Err(UiError::new(
                "unsupported",
                "Öffnen fehlgeschlagen / Opening failed: timeout",
            ))
        })
}

fn wait_for_flatpak_opener(mut command: Command) -> Result<(), UiError> {
    use std::io::Read;
    use std::os::unix::process::CommandExt;
    use std::time::{Duration, Instant};
    command.process_group(0);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|error| {
        UiError::new(
            "unsupported",
            format!("Öffnen fehlgeschlagen / Opening failed: {error}"),
        )
    })?;
    let stderr = child.stderr.take().unwrap();
    let detail = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let captured = detail.clone();
    let (done, finished) = std::sync::mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let mut stderr = stderr;
        let mut buffer = [0; 1024];
        while let Ok(n) = stderr.read(&mut buffer) {
            if n == 0 {
                break;
            }
            let mut text = captured.lock().unwrap_or_else(|e| e.into_inner());
            let keep = n.min(1024 - text.len());
            text.extend_from_slice(&buffer[..keep]);
        }
        let _ = done.send(());
    });
    let deadline = Instant::now() + Duration::from_secs(120);
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(()),
            Ok(Some(status)) => {
                // Give the reader a short grace, without waiting on inherited pipe handles.
                let _ = finished.recv_timeout(Duration::from_millis(100));
                let text = detail.lock().unwrap_or_else(|e| e.into_inner());
                let text = String::from_utf8_lossy(&text);
                return Err(UiError::new(
                    "unsupported",
                    format!(
                        "Öffnen fehlgeschlagen / Opening failed ({status}): {}",
                        text.trim(),
                    ),
                ));
            }
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            result => {
                // SAFETY: the child owns a dedicated process group.
                unsafe {
                    libc::kill(-(child.id() as i32), libc::SIGKILL);
                }
                let _ = child.kill();
                let _ = child.wait();
                return Err(UiError::new(
                    "unsupported",
                    format!(
                        "Öffnen fehlgeschlagen / Opening failed: {}",
                        result
                            .err()
                            .map_or_else(|| "timeout".into(), |e| e.to_string()),
                    ),
                ));
            }
        }
    }
}

fn spawn_opener_reporting(mut command: Command) -> Result<(), UiError> {
    use std::io::Read;
    command.stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|error| {
        let kind = if error.kind() == std::io::ErrorKind::NotFound {
            "xdgMissing"
        } else {
            "unsupported"
        };
        UiError::new(kind, "xdg-open konnte nicht gestartet werden")
    })?;
    for _ in 0..8 {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => {
                // The opener may already be gone while the app it started (a browser) still
                // writes to the inherited pipe: closing it here would kill that app by SIGPIPE.
                if let Some(mut err) = child.stderr.take() {
                    std::thread::spawn(move || {
                        let _ = std::io::copy(&mut err, &mut std::io::sink());
                    });
                }
                return Ok(());
            }
            Ok(Some(status)) => {
                // A handler's child (e.g. a browser) may inherit the pipe and keep it open, so
                // the read gets a deadline instead of blocking until that child exits.
                let (tx, rx) = std::sync::mpsc::channel();
                if let Some(mut err) = child.stderr.take() {
                    std::thread::spawn(move || {
                        let mut text = String::new();
                        let _ = err.read_to_string(&mut text);
                        let _ = tx.send(text);
                    });
                }
                let detail = rx
                    .recv_timeout(std::time::Duration::from_millis(300))
                    .unwrap_or_default();
                let detail = detail.trim();
                let msg = if detail.is_empty() {
                    let code = status
                        .code()
                        .map_or_else(|| "abgebrochen".to_string(), |c| format!("Code {c}"));
                    format!("Öffnen fehlgeschlagen ({code}); evtl. ist für diesen Dateityp kein Standardprogramm gesetzt")
                } else {
                    format!("Öffnen fehlgeschlagen: {detail}")
                };
                return Err(UiError::new("unsupported", msg));
            }
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(100)),
            Err(_) => break,
        }
    }
    // Still running after the grace: a real application opened. Detach, draining stderr so a
    // chatty handler can never fill the pipe and block.
    // Reaped on its own thread: a grandchild holding the pipe open must not delay the wait.
    if let Some(mut err) = child.stderr.take() {
        std::thread::spawn(move || {
            let _ = std::io::copy(&mut err, &mut std::io::sink());
        });
    }
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// Largest remote file opened by copying it locally first. Bigger files should be fetched with
/// a deliberate copy job rather than silently streamed into temp.
const MAX_OPEN_EXTERNAL_BYTES: u64 = 512 << 20;

/// Total size of retained temp copies of opened remote files before the oldest are removed.
/// Bounds disk use when many files are opened in one session (the runtime dir is often a small
/// tmpfs). At least the newest copy is always kept.
const OPEN_TEMP_BUDGET: u64 = 2 << 30;

/// Base directory for the private temp copies of opened remote files: the per-user runtime dir
/// when the session provides one (the OS clears it at logout), otherwise the system temp dir.
fn open_temp_base() -> PathBuf {
    match std::env::var_os("XDG_RUNTIME_DIR") {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir),
        _ => std::env::temp_dir(),
    }
}

/// Local file name for an opened remote file: the last path component with any directory
/// separators stripped, so the system opener keeps the original extension and nothing can
/// escape the temp directory. Falls back to a neutral name.
fn remote_open_name(path: &dualfile_core::vfs::VPath) -> String {
    let name = path
        .path()
        .file_name()
        .and_then(|n| n.to_str())
        .map(|n| n.trim_matches(|c| c == '/' || c == '\\'))
        .filter(|n| !n.is_empty() && n != &"." && n != &"..")
        .unwrap_or("datei");
    // The local copy is handed to xdg-open: a `.desktop` entry would be *launched* (its Exec=
    // line run) instead of shown. Neutralise that extension so the copy opens as plain text.
    if dualfile_core::run_file::launcher_name(name) {
        format!("{name}.txt")
    } else {
        name.to_string()
    }
}

/// Copies a remote file into a fresh private temp directory (0700) as a 0600 file and returns
/// the directory handle; the caller keeps it alive and dropping it removes the copy. `max` is
/// enforced both against the reported size and while streaming, so a server that under-reports
/// the size cannot make us write an unbounded file.
fn fetch_remote_to_temp(
    vfs: &dyn dualfile_core::vfs::Vfs,
    path: &dualfile_core::vfs::VPath,
    max: u64,
) -> Result<(tempfile::TempDir, u64), UiError> {
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;

    if vfs.stat(path)?.size > max {
        return Err(UiError::new(
            "unsupported",
            "Die Datei ist zu groß zum direkten Öffnen; bitte erst herunterladen",
        ));
    }
    let base = open_temp_base();
    let dir = tempfile::Builder::new()
        .prefix("dualfile-open-")
        .tempdir_in(&base)
        .map_err(|error| io_error("Das Temp-Verzeichnis", &base, &error))?;
    let local = dir.path().join(remote_open_name(path));
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&local)
        .map_err(|error| io_error("Die lokale Kopie", &local, &error))?;
    let mut reader = vfs.open_read(path)?;
    // Stream with a hard ceiling in case `stat` under-reported the size.
    let copied = std::io::copy(&mut reader.by_ref().take(max + 1), &mut file)
        .map_err(|error| io_error("Die lokale Kopie", &local, &error))?;
    if copied > max {
        return Err(UiError::new(
            "unsupported",
            "Die Datei ist größer als gemeldet; Öffnen abgebrochen",
        ));
    }
    file.sync_all().ok();
    Ok((dir, copied))
}

/// Decompression budget of one search inside an archive.
const SEARCH_BYTES: u64 = 8 << 30;
const SEARCH_TIME: Duration = Duration::from_secs(120);

mod compare_impl;
mod connection_impl;
mod filekinds_impl;
mod plugin_impl;
mod search_impl;
mod similar_impl;
mod sort_impl;
mod space_impl;
mod thumbs_impl;
mod transfer_impl;
pub use transfer_impl::SearchSources;
mod undo_impl;

/// Where previews are cached: the app's cache folder when the configuration is in its normal
/// place; a configuration folder given explicitly (tests, portable setups) keeps its cache
/// beside it, so nothing outside it is written.
fn thumb_cache_dir(config_dir: &Path) -> PathBuf {
    if config_dir == settings::config_dir() {
        dualfile_core::thumbs::default_cache_dir()
    } else {
        config_dir.join("cache").join("thumbnails")
    }
}

#[cfg(test)]
#[derive(Clone, Copy, PartialEq, Eq)]
enum TransferCheckpoint {
    AfterNameScan,
    AfterMkdir,
}

/// The running folder measurement, and a cancel that arrived before its start.
#[derive(Default)]
struct FolderSizeSlot {
    active: Option<(u64, JobHandle)>,
    cancelled: Option<u64>,
}

pub struct AppState {
    #[cfg(test)]
    mount_override: Option<Arc<str>>,
    #[cfg(test)]
    name_scan_limits: (usize, usize),
    #[cfg(test)]
    transfer_checkpoint: Option<fn(TransferCheckpoint, &JobHandle)>,
    pub(crate) discovery: Arc<crate::discovery::Discovery>,
    undo: Arc<dualfile_core::undo::UndoJournal>,
    undo_dirs: Arc<Mutex<HashMap<u64, Vec<String>>>>,
    home: PathBuf,
    config_dir: PathBuf,
    jobs: Arc<JobManager>,
    shared: Arc<Shared>,
    transfers: transfer_impl::Store,
    plans: PlanStore,
    folder_size_job: Mutex<FolderSizeSlot>,
    usage: crate::space::ScanStore<dualfile_core::usage::UsageResult>,
    dupes: crate::space::ScanStore<dualfile_core::dupes::DupeResult>,
    similar: crate::space::ScanStore<dualfile_core::similar::SimilarResult>,
    thumbnails: crate::similar_space::ThumbnailGate,
    /// Thumbnail view: batches, decoder limit and the disk cache (see `state/thumbs_impl.rs`).
    thumbs: crate::thumbnails::ThumbService,
    compares: Arc<CompareStore>,
    /// Results of the search over many files (see `state/search_impl.rs`).
    searches: Arc<SearchStore>,
    syncs: SyncStore,
    sorts: crate::sort::SortPlanStore,
    submit_lock: Mutex<()>,
    watcher: Option<WatchService>,
    router: Arc<VfsRouter>,
    /// External tools as the UI last loaded or saved them. Starts use this list, never the
    /// file: a file changed behind the UI must not start something the UI does not show.
    tools: Mutex<Vec<dualfile_core::external_tool::ExternalTool>>,
    /// Server connections: profiles, secrets, trust (see `state/connection_impl.rs`).
    connections: ConnectionState,
    /// Plugins: runtime and the ones switched on (see `state/plugin_impl.rs`).
    plugins: PluginState,
    /// Cancel flag of the running lister search; one search at a time (a new one cancels it).
    search: Mutex<Option<Arc<AtomicBool>>>,
    /// Temp copies of remote files opened externally, with each copy's size. Kept (the external
    /// program may still have the file open) until the app exits or the total exceeds
    /// `OPEN_TEMP_BUDGET`, when the oldest are removed. Cleared in `shutdown`. See `open_external`.
    open_temp: Mutex<Vec<(tempfile::TempDir, u64)>>,
}

/// Below a GVfs MTP mount of this session (`$XDG_RUNTIME_DIR/gvfs/mtp:host=…`).
fn on_phone(path: &Path, runtime: &Path) -> bool {
    path.strip_prefix(runtime.join("gvfs"))
        .ok()
        .and_then(|below| below.components().next())
        .is_some_and(|mount| mount.as_os_str().to_string_lossy().starts_with("mtp:host="))
}

impl AppState {
    #[cfg(any(test, not(unix)))]
    pub fn new(sink: Arc<dyn EventSink>, home: PathBuf, config_dir: PathBuf) -> Self {
        Self::with_remote(sink, home, config_dir, RemoteParts::production())
    }

    /// Like `new`, with the secret store and the server connectors given (tests plug in fake
    /// servers and a fake keychain). Nothing connects by itself, here or later: a server is
    /// only contacted by `connection_connect`.
    pub fn with_remote(
        sink: Arc<dyn EventSink>,
        home: PathBuf,
        config_dir: PathBuf,
        remote: RemoteParts,
    ) -> Self {
        Self::with_parts(sink, home, config_dir, remote, PluginParts::production())
    }

    /// Like `with_remote`, with the plugin folder and runtime settings given (tests use their
    /// own folder). Plugins confirmed earlier are registered, but no plugin process starts
    /// here: that happens at first use.
    pub fn with_parts(
        sink: Arc<dyn EventSink>,
        home: PathBuf,
        config_dir: PathBuf,
        remote: RemoteParts,
        plugins: PluginParts,
    ) -> Self {
        let conflicts = Arc::new(ConflictBridge::default());
        let shared = Arc::new(Shared {
            sink: sink.clone(),
            conflicts,
            errors: Arc::default(),
            metas: Mutex::default(),
            pending: Mutex::default(),
            manager: OnceLock::new(),
            throttle: Mutex::default(),
        });
        let jobs = Arc::new(JobManager::new(2, shared.clone()));
        let _ = shared.manager.set(Arc::downgrade(&jobs));
        let router = Arc::new(VfsRouter::new());
        let thumb_cache = thumb_cache_dir(&config_dir);
        let state = Self {
            #[cfg(test)]
            mount_override: None,
            #[cfg(test)]
            name_scan_limits: ops::NAME_SCAN_LIMITS,
            #[cfg(test)]
            transfer_checkpoint: None,
            discovery: Arc::default(),
            undo: Arc::default(),
            undo_dirs: Arc::default(),
            home,
            config_dir,
            tools: Mutex::default(),
            jobs,
            shared,
            transfers: Default::default(),
            plans: PlanStore::default(),
            folder_size_job: Mutex::default(),
            usage: Default::default(),
            dupes: Default::default(),
            similar: Default::default(),
            thumbnails: Default::default(),
            thumbs: crate::thumbnails::ThumbService::new(thumb_cache),
            compares: Arc::default(),
            searches: Arc::default(),
            syncs: SyncStore::default(),
            sorts: Default::default(),
            connections: ConnectionState::new(remote, router.clone()),
            router,
            submit_lock: Mutex::new(()),
            search: Mutex::new(None),
            open_temp: Mutex::new(Vec::new()),
            // Without a watcher (e.g. no inotify) everything else keeps working.
            watcher: WatchService::new(sink, DEBOUNCE).ok(),
            plugins: PluginState::new(plugins),
        };
        state.restore_plugins();
        state
    }

    /// A location from the UI: a local path, an archive entry, a server location of an open
    /// connection (`ftp:<id>!<path>`), or the persistent form `conn:<profile id>!<path>`,
    /// which only resolves while that profile is connected (`disconnected` otherwise; no
    /// connection is ever opened here).
    fn path(&self, raw: &str) -> Result<VPath, UiError> {
        if raw.starts_with(PROFILE_PATH_PREFIX) {
            return self.resolve_profile_path(raw);
        }
        parse_path(raw, &self.home)
    }

    pub fn space_free(&self, raw: &str) -> Option<dualfile_core::vfs::SpaceFree> {
        let path = self.path(raw).ok()?;
        if !matches!(
            path.scheme(),
            dualfile_core::vfs::Scheme::Local | dualfile_core::vfs::Scheme::Sftp
        ) {
            return None;
        }
        self.vfs(&path).ok()?.space_free(&path)
    }

    fn paths(&self, raw: &[String]) -> Result<Vec<VPath>, UiError> {
        parse_paths_with(raw, |text| self.path(text))
    }

    /// The `Vfs` that serves `path`: the local file system or the (cached) archive it lies in.
    fn vfs(&self, path: &VPath) -> Result<Arc<dyn Vfs>, UiError> {
        self.apply_plugin_failures();
        Ok(self.router.vfs_for(path)?)
    }

    /// Like `vfs`, for a job (copy, pack source): an archive starts the job with a fresh
    /// cost budget (the cached instance is shared and would otherwise add up over jobs).
    fn vfs_for_job(&self, path: &VPath) -> Result<Arc<dyn Vfs>, UiError> {
        let vfs = self.vfs(path)?;
        if let Some(archive) = self.archive_of(path)? {
            archive.reset_job_budget();
        }
        Ok(vfs)
    }

    /// The archive instance behind an archive location (`None` for local paths).
    fn archive_of(&self, path: &VPath) -> Result<Option<Arc<ArchiveVfs>>, UiError> {
        let Some(file) = path.outer() else {
            return Ok(None);
        };
        let budget = ArchiveVfs::new_index_budget(&ArchiveLimits::default());
        Ok(Some(self.router.archive_for(file, &budget)?))
    }

    /// Reading for the viewer: the shared cost budget is renewed once half of it is spent,
    /// so sequential reading keeps its decoder position but never runs into the job limit.
    fn vfs_for_read(&self, path: &VPath) -> Result<Arc<dyn Vfs>, UiError> {
        let vfs = self.vfs(path)?;
        if let Some(archive) = self.archive_of(path)? {
            if archive.cost().0 > ArchiveLimits::default().job_bytes / 2 {
                archive.reset_job_budget();
            }
        }
        Ok(vfs)
    }

    /// All sources must lie in the same place (the same folder tree or the same archive):
    /// one operation reads through one `Vfs`.
    fn source_vfs(&self, sources: &[VPath]) -> Result<Arc<dyn Vfs>, UiError> {
        let first = sources
            .first()
            .ok_or_else(|| UiError::new("invalidInput", "Keine Einträge angegeben"))?;
        if sources.iter().any(|source| !same_place(source, first)) {
            return Err(UiError::new(
                "invalidInput",
                "Die Einträge liegen nicht im selben Ordner, Archiv oder auf demselben Server",
            ));
        }
        self.vfs_for_job(first)
    }

    fn announce_dir(&self, dir: &str) {
        self.shared.sink.emit(CoreEventDto::DirChanged {
            path: dir.to_owned(),
        });
    }

    fn submit_job(
        &self,
        name: String,
        paths: impl Into<JobPaths>,
        build: impl FnOnce(BridgeResolver) -> JobWork,
    ) -> Result<u64, UiError> {
        self.submit_job_with_lane(name, None, paths, None, build)
    }

    fn submit_job_titled(
        &self,
        name: String,
        title: JobTitleDto,
        paths: impl Into<JobPaths>,
        build: impl FnOnce(BridgeResolver) -> JobWork,
    ) -> Result<u64, UiError> {
        self.submit_job_with_lane(name, Some(title), paths, None, build)
    }

    fn submit_job_with_lane(
        &self,
        name: String,
        title: Option<JobTitleDto>,
        paths: impl Into<JobPaths>,
        lane: Option<String>,
        build: impl FnOnce(BridgeResolver) -> JobWork,
    ) -> Result<u64, UiError> {
        // One submission at a time: the `Queued` event picks up exactly this job's metadata.
        let mut paths = paths.into();
        if name == "Rückgängig"
            || title
                .as_ref()
                .is_some_and(|t| matches!(t.kind.as_str(), "trash" | "dupesTrash"))
        {
            paths.touched.push(
                dualfile_core::system_places::DiscoveryPaths::system()
                    .data
                    .join("Trash")
                    .to_string_lossy()
                    .into_owned(),
            );
        }
        let lease = crate::mount_guard::job(&paths.touched)?;
        let _guard = lock(&self.submit_lock);
        let cell = Arc::new(JobIdCell::default());
        *lock(&self.shared.pending) = Some(PendingJob {
            meta: JobMeta {
                undo: name == "Rückgängig",
                name: name.clone(),
                title,
                dirs: paths.dirs,
            },
            cell: cell.clone(),
        });
        let work = build(BridgeResolver {
            job: cell,
            bridge: self.shared.conflicts.clone(),
            sink: self.shared.sink.clone(),
        });
        Ok(self.jobs.submit_with_lane(
            name,
            lane,
            Box::new(move |job| {
                let _lease = lease;
                work(job)
            }),
        ))
    }

    // ---------------------------------------------------------------- Commands

    pub fn list(&self, path: &str) -> Result<ListingDto, UiError> {
        let path = self.path(path)?;
        let entries = self.vfs(&path)?.list(&path)?;
        Ok(ListingDto {
            path: vpath_text(&path),
            entries: entries
                .iter()
                .map(|entry| {
                    let mut dto = entry_dto(entry);
                    if path.scheme() == dualfile_core::vfs::Scheme::Local {
                        dto.owner_name = entry
                            .uid
                            .and_then(|id| dualfile_core::vfs::local_owner_name(id, false));
                        dto.group_name = entry
                            .gid
                            .and_then(|id| dualfile_core::vfs::local_owner_name(id, true));
                    }
                    dto
                })
                .collect(),
        })
    }

    pub fn file_info(&self, path: &str) -> Result<FileInfoDto, UiError> {
        let path = self.path(path)?;
        let vfs = self.vfs_for_read(&path)?;
        Ok(file_info_dto(&lister::file_info(&*vfs, &path)?))
    }

    /// Reads EXIF/ID3 tags for the given files, for the multi-rename placeholders. Only local
    /// files are read (metadata parsing needs a real path); remote, archive or unreadable paths
    /// yield empty tags, and the batch never fails as a whole.
    pub fn media_tags(&self, paths: Vec<String>) -> Vec<dualfile_core::mediatags::MediaTags> {
        paths
            .into_iter()
            .map(|raw| match self.path(&raw) {
                Ok(path) if path.scheme() == Scheme::Local => {
                    dualfile_core::mediatags::read_tags(path.path())
                }
                _ => dualfile_core::mediatags::MediaTags::default(),
            })
            .collect()
    }

    /// The core cuts `len` to `lister::MAX_BLOCK`; the UI's idea of sizes is never trusted.
    pub fn read_block(&self, path: &str, offset: u64, len: u64) -> Result<Vec<u8>, UiError> {
        let path = self.path(path)?;
        let len = usize::try_from(len).unwrap_or(usize::MAX);
        let vfs = self.vfs_for_read(&path)?;
        Ok(lister::read_block(&*vfs, &path, offset, len)?)
    }

    pub fn find_in_file(
        &self,
        path: &str,
        needle: &[u8],
        start: u64,
        direction: DirectionDto,
        ignore_case: bool,
    ) -> Result<SearchResultDto, UiError> {
        let path = self.path(path)?;
        let vfs = self.vfs(&path)?;
        if let Some(archive) = self.archive_of(&path)? {
            // One search, one budget: decompressed bytes and time are counted for all of it.
            archive.set_job_budget(Budget::new(SEARCH_BYTES, Some(SEARCH_TIME)));
        }
        let cancel = Arc::new(AtomicBool::new(false));
        // A newer search replaces (and so cancels) the one still running.
        if let Some(previous) = lock(&self.search).replace(Arc::clone(&cancel)) {
            previous.store(true, Ordering::Relaxed);
        }
        let result = lister::find_in_file(
            &*vfs,
            &path,
            needle,
            start,
            direction.into(),
            ignore_case,
            &cancel,
        );
        let mut current = lock(&self.search);
        if current.as_ref().is_some_and(|c| Arc::ptr_eq(c, &cancel)) {
            *current = None;
        }
        Ok(result?.into())
    }

    /// Stops the running search (it ends with the error kind `cancelled`); no search is fine.
    pub fn cancel_search(&self) {
        if let Some(flag) = lock(&self.search).as_ref() {
            flag.store(true, Ordering::Relaxed);
        }
    }

    pub fn home_dir(&self) -> String {
        path_text(&self.home)
    }

    /// The destination of an operation must be an existing folder. Local folders keep their
    /// specific messages; on a server the back end answers.
    fn require_dir(&self, destination: &VPath, vfs: &dyn Vfs) -> Result<(), UiError> {
        if destination.scheme() == Scheme::Local {
            return match std::fs::metadata(destination.path()) {
                Ok(meta) if meta.is_dir() => Ok(()),
                Ok(_) => Err(UiError::new(
                    "notDirectory",
                    format!("Der Pfad ist kein Ordner: {}", destination.path().display()),
                )),
                Err(error) => Err(io_error("Der Zielordner", destination.path(), &error)),
            };
        }
        if vfs.stat(destination)?.kind == EntryKind::Dir {
            Ok(())
        } else {
            Err(UiError::new(
                "notDirectory",
                format!("Der Pfad ist kein Ordner: {}", destination.path().display()),
            ))
        }
    }

    pub fn check_names(
        &self,
        parent: &str,
        names: &[String],
    ) -> Result<crate::convert::NameCheckDto, UiError> {
        if names.len() > MAX_ITEMS {
            return Err(UiError::new("invalidInput", "Zu viele Einträge"));
        }
        let profile = self.name_profile(&self.path(parent)?);
        Ok(crate::convert::NameCheckDto {
            profile: profile.code(),
            issues: check_batch(names, profile)
                .into_iter()
                .map(|issue| issue.map(|i| i.code()))
                .collect(),
        })
    }

    fn exclusion_root(&self, path: &VPath) -> dualfile_core::exclude::ScanRoot {
        use dualfile_core::{exclude::ScanRoot, vfs::Scheme};
        if path.scheme() == Scheme::Local {
            return ScanRoot::local(path.path());
        }
        let Some(id) = path.conn_id() else {
            return ScanRoot::Other;
        };
        self.exclusion_profile(id)
            .map_or(ScanRoot::Other, |profile| ScanRoot::Server {
                profile,
                path: path.path().into(),
            })
    }

    pub fn exclusion_status(
        &self,
        roots: &[String],
    ) -> Result<crate::exclusions::ExclusionStatusDto, UiError> {
        use dualfile_core::{
            connections::parse_profile_path,
            exclude::{ExclusionSet, ScanRoot},
        };
        if roots.len() > 64 {
            return Err(crate::space::invalid());
        }
        let roots = roots
            .iter()
            .map(|raw| {
                if raw.starts_with(PROFILE_PATH_PREFIX) {
                    let (profile, path) =
                        parse_profile_path(raw).map_err(|_| crate::space::invalid())?;
                    return Ok(if self.resolve_profile_path(raw).is_ok() {
                        ScanRoot::Server {
                            profile,
                            path: path.into(),
                        }
                    } else {
                        ScanRoot::Other
                    });
                }
                let path = self.path(raw).map_err(|_| crate::space::invalid())?;
                Ok(self.exclusion_root(&path))
            })
            .collect::<Result<Vec<_>, UiError>>()?;
        let (_, report) = ExclusionSet::compile(&self.load_core_settings().0.exclusions, &roots);
        Ok(crate::exclusions::ExclusionStatusDto {
            rules_active: report.active,
            rules_invalid: report.invalid.len() as u32,
        })
    }

    fn mount_table(&self) -> Option<Arc<str>> {
        #[cfg(test)]
        if let Some(table) = self.mount_override.as_ref() {
            return Some(table.clone());
        }
        crate::places::current_mount_table()
    }

    fn name_profile(&self, path: &VPath) -> NameProfile {
        profile_for(path, self.mount_table().as_deref())
    }

    fn transfer(
        &self,
        sources: &[String],
        destination: &str,
        moving: bool,
        new_folder: Option<&str>,
        reviewed: Option<transfer_impl::Stored>,
        extraction: Option<SearchSources>,
    ) -> Result<u64, UiError> {
        let sources = self.paths(sources)?;
        reject_roots(&sources)?;
        let destination = self.path(destination)?;
        // Into an archive and out of an archive by moving would write or delete there.
        reject_archive_writes(std::slice::from_ref(&destination))?;
        if moving {
            reject_archive_writes(&sources)?;
            self.require_writable(&sources)?;
        }
        self.require_writable(std::slice::from_ref(&destination))?;
        // Source and destination each get their own back end (local, archive or server).
        let source_vfs = self.source_vfs(&sources)?;
        let dest_vfs = self.vfs(&destination)?;
        if let Some(search) = &extraction {
            let names = sources
                .iter()
                .map(|p| {
                    p.path()
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned()
                })
                .collect::<Vec<_>>();
            if sources[0].scheme() != Scheme::Archive
                || moving
                || check_batch(&names, self.name_profile(&destination))
                    .iter()
                    .any(Option::is_some)
            {
                return Err(UiError::new("invalidInput", "Ungültige Archivauswahl"));
            }
            self.validate_hits(&sources, search, &*source_vfs)?;
        }
        if let Some(stored) = &reviewed {
            if !stored.source.ptr_eq(&Arc::downgrade(&source_vfs))
                || !stored.target.ptr_eq(&Arc::downgrade(&dest_vfs))
                || stored.plan.destination != destination
                || !stored
                    .plan
                    .rows
                    .iter()
                    .map(|r| &r.source)
                    .eq(sources.iter())
            {
                return Err(UiError::new(
                    "invalidInput",
                    "Übertragungsziel hat sich geändert",
                ));
            }
        } else {
            self.require_dir(&destination, &*dest_vfs)?;
        }
        let profile = self.name_profile(&destination);
        let subfolder = new_folder
            .filter(|name| !name.is_empty())
            .map(|name| {
                validate_name_for(name, profile)?;
                destination.join(name)
            })
            .transpose()?;
        let transfer_profile = subfolder
            .as_ref()
            .map_or(profile, |folder| self.name_profile(folder));
        let mut dirs = vec![vpath_text(&destination)];
        if let Some(path) = &subfolder {
            dirs.push(vpath_text(path));
        }
        if moving {
            dirs.extend(parent_dirs(&sources));
        }
        let to_server = destination.scheme().is_remote();
        let (verb, kind) = match (moving, sources[0].scheme()) {
            (true, _) => ("Verschieben", "move"),
            (false, Scheme::Archive) => ("Entpacken", "extract"),
            (false, Scheme::Ftp | Scheme::Sftp | Scheme::Smb | Scheme::Webdav | Scheme::Plugin)
                if to_server =>
            {
                ("Kopieren", "copy")
            }
            (
                false,
                Scheme::Ftp
                | Scheme::Sftp
                | Scheme::Smb
                | Scheme::Webdav
                | Scheme::Nfs
                | Scheme::Plugin,
            ) => ("Herunterladen", "download"),
            (false, Scheme::Local) if to_server => ("Hochladen", "upload"),
            (false, Scheme::Local) => ("Kopieren", "copy"),
        };
        let name = describe(verb, &sources);
        let title = title_of(kind, &sources);
        let recorder = self.undo_recorder(dirs.clone());
        let remote = self
            .undo_location(&destination)
            .or_else(|| moving.then(|| self.undo_location(&sources[0])).flatten());
        let local = destination.scheme() == Scheme::Local
            && (!moving || sources.iter().all(|p| p.scheme() == Scheme::Local));
        let lane = crate::lanes::destination_lane(&destination);
        let errors = self.shared.errors.clone();
        let config_dir = self.config_dir.clone();
        let verify = match &reviewed {
            Some(stored) => stored.plan.verify,
            None => {
                let policy = self.load_core_settings().0.verify_policy;
                crate::verification::mode(&destination, policy)
            }
        };
        #[cfg(test)]
        let scan_limits = self.name_scan_limits;
        #[cfg(not(test))]
        let scan_limits = ops::NAME_SCAN_LIMITS;
        #[cfg(test)]
        let checkpoint = self.transfer_checkpoint;
        self.submit_job_with_lane(
            name,
            Some(title),
            JobPaths {
                dirs,
                touched: sources
                    .iter()
                    .map(vpath_text)
                    .chain([vpath_text(&destination)])
                    .collect(),
            },
            lane,
            move |resolver| {
                Box::new(move |job| {
                    let job = job.with_error_resolver(Some(Arc::new(
                        crate::item_error::BridgeErrorResolver {
                            job: resolver.job.clone(),
                            bridge: errors,
                            sink: resolver.sink.clone(),
                        },
                    )));
                    let job = match extraction {
                        Some(search) => job.with_search_ids(&sources, search.identities),
                        None => job,
                    };
                    let job = if reviewed.is_none() && transfer_profile == NameProfile::Compatible {
                        let scan = ops::scan_names(
                            &*source_vfs,
                            &sources,
                            transfer_profile,
                            scan_limits,
                            &job,
                        );
                        #[cfg(test)]
                        if let Some(checkpoint) = checkpoint {
                            checkpoint(TransferCheckpoint::AfterNameScan, &job);
                        }
                        if scan.rejected(&job) {
                            return scan.into_failure(&job).expect("rejected scan");
                        }
                        job.with_checked_names(scan)
                    } else {
                        job
                    };
                    let mut created_dirs = Vec::new();
                    let mut remote_dir = None;
                    let destination = if let Some(folder) = subfolder {
                        if job.checkpoint() {
                            return OpReport {
                                cancelled: true,
                                ..OpReport::default()
                            };
                        }
                        let result = match dest_vfs.mkdir(&folder) {
                            Ok(()) => {
                                job.record_change(&folder);
                                if remote.is_some() && !local {
                                    remote_dir = Some(folder.clone());
                                }
                                if local {
                                    created_dirs.push(dualfile_core::vfs::CreatedDir::capture(
                                        folder.clone(),
                                    ));
                                }
                                #[cfg(test)]
                                if let Some(checkpoint) = checkpoint {
                                    checkpoint(TransferCheckpoint::AfterMkdir, &job);
                                }
                                Ok(())
                            }
                            Err(dualfile_core::Error::Exists(_)) => match dest_vfs.stat(&folder) {
                                Ok(entry) if entry.kind == EntryKind::Dir => Ok(()),
                                Ok(_) => Err(dualfile_core::Error::NotADirectory(
                                    folder.path().to_path_buf(),
                                )),
                                Err(error) => Err(error),
                            },
                            Err(error) => Err(error),
                        };
                        if let Err(error) = result {
                            return OpReport {
                                failed: vec![(folder, error)],
                                ..OpReport::default()
                            };
                        }
                        folder
                    } else {
                        destination
                    };
                    let mut report = if let Some(stored) = reviewed {
                        stored.plan.run(
                            &*source_vfs,
                            &*dest_vfs,
                            &settings::load(&config_dir).0.exclusions,
                            &job,
                        )
                    } else if moving {
                        ops::move_verified(
                            &*source_vfs,
                            &sources,
                            &*dest_vfs,
                            &destination,
                            Some(&resolver),
                            &job,
                            verify,
                        )
                    } else {
                        ops::copy_verified(
                            &*source_vfs,
                            &sources,
                            &*dest_vfs,
                            &destination,
                            Some(&resolver),
                            &job,
                            verify,
                        )
                    };
                    report.created_dirs.extend(created_dirs);
                    if let Some(location) = remote {
                        if moving {
                            let roots = undo_impl::roots(&report.created);
                            let safe = undo_impl::can_move_back(&report, &roots, &sources)
                                && remote_dir.is_none();
                            let op = if safe {
                                RemoteOperation::Move(&roots)
                            } else {
                                RemoteOperation::Unavailable(
                                    UndoKind::Move,
                                    &report.done,
                                    UndoError::Unsupported,
                                )
                            };
                            recorder.remote(location, &*dest_vfs, op);
                        } else if report.replaced {
                            recorder.remote(
                                location,
                                &*dest_vfs,
                                RemoteOperation::Unavailable(
                                    UndoKind::Copy,
                                    &report.done,
                                    UndoError::Unsupported,
                                ),
                            );
                        } else {
                            if let Some(folder) = remote_dir {
                                report
                                    .remote_created
                                    .push((folder, EntryKind::Dir, 0, None));
                            }
                            recorder.remote(
                                location,
                                &*dest_vfs,
                                RemoteOperation::Copy(&report.remote_created),
                            );
                        }
                    } else if local && moving {
                        let pairs = undo_impl::roots(&report.created);
                        let mut report_dirs = report.created_dirs.clone();
                        if pairs.iter().all(|(source, _)| sources.contains(source))
                            && report.removed_source_dirs.iter().all(|dir| {
                                pairs
                                    .iter()
                                    .any(|(source, _)| dir.path.path().starts_with(source.path()))
                            })
                        {
                            report_dirs.retain(|dir| {
                                !pairs
                                    .iter()
                                    .any(|(_, target)| dir.path.path().starts_with(target.path()))
                            });
                            recorder.record_move(
                                recorder.journal.record_move_with_dirs(
                                    &pairs,
                                    report.replaced,
                                    report_dirs,
                                    Vec::new(),
                                ),
                                &report,
                            );
                        } else {
                            // `created` lists only what left its source, also after a failure.
                            let directories: std::collections::HashSet<_> =
                                report_dirs.iter().map(|dir| &dir.path).collect();
                            let files = report
                                .created
                                .iter()
                                .filter(|(_, target)| !directories.contains(target))
                                .cloned()
                                .collect::<Vec<_>>();
                            recorder.record_move(
                                recorder.journal.record_move_with_dirs(
                                    &files,
                                    report.replaced,
                                    report_dirs,
                                    report.removed_source_dirs.clone(),
                                ),
                                &report,
                            );
                        }
                    } else if local
                        && sources
                            .iter()
                            .all(|p| matches!(p.scheme(), Scheme::Local | Scheme::Archive))
                    {
                        recorder.record_copy(&report);
                    }
                    report
                })
            },
        )
    }

    /// Packs the sources into a new archive `name` inside the local folder `destination`, as
    /// a job. An existing file of that name is never replaced; the answer is the error kind
    /// `exists` (the UI offers a new name). Sources may also come from one archive.
    pub fn pack_archive(
        &self,
        sources: &[String],
        destination: &str,
        name: &str,
        format: PackFormatDto,
    ) -> Result<u64, UiError> {
        let sources = self.paths(sources)?;
        reject_roots(&sources)?;
        let destination = self.path(destination)?;
        reject_archive_writes(std::slice::from_ref(&destination))?;
        // Packing reads from anywhere but writes the new archive in a local folder only.
        if destination.scheme().is_remote() {
            return Err(UiError::new(
                "unsupported",
                "Archive werden nur in lokale Ordner gepackt, nicht auf einen Server",
            ));
        }
        validate_name_for(name, self.name_profile(&destination))?;
        match std::fs::metadata(destination.path()) {
            Ok(meta) if meta.is_dir() => {}
            Ok(_) => {
                return Err(UiError::new(
                    "notDirectory",
                    format!("Der Pfad ist kein Ordner: {}", destination.path().display()),
                ))
            }
            Err(error) => return Err(io_error("Der Zielordner", destination.path(), &error)),
        }
        let target = destination.join(name)?;
        if std::fs::symlink_metadata(target.path()).is_ok() {
            return Err(UiError::new(
                "exists",
                format!(
                    "Die Datei oder der Ordner ist bereits vorhanden: {}",
                    target.path().display()
                ),
            ));
        }
        let source_vfs = self.source_vfs(&sources)?;
        let job_name = describe("Packen", &sources);
        let title = title_of("pack", &sources);
        let dirs = vec![vpath_text(&destination)];
        let format = format.to_core();
        self.submit_job_with_lane(
            job_name,
            Some(title),
            JobPaths {
                dirs,
                touched: sources
                    .iter()
                    .map(vpath_text)
                    .chain([vpath_text(&destination)])
                    .collect(),
            },
            crate::lanes::destination_lane(&destination),
            move |_| {
                Box::new(move |job| archive::pack(&*source_vfs, &sources, &target, format, job))
            },
        )
    }

    pub fn copy(&self, sources: &[String], destination: &str) -> Result<u64, UiError> {
        self.copy_with_folder(sources, destination, None)
    }

    pub fn copy_with_folder(
        &self,
        sources: &[String],
        destination: &str,
        new_folder: Option<&str>,
    ) -> Result<u64, UiError> {
        self.transfer(sources, destination, false, new_folder, None, None)
    }

    /// "Duplicate here" (#46): copies each source into its own folder under a free name
    /// (`name_copy`, `name_copy2`, ...), without conflict questions. Undo works like for a copy.
    pub fn duplicate(&self, sources: &[String]) -> Result<u64, UiError> {
        let sources = self.paths(sources)?;
        reject_roots(&sources)?;
        // Into an archive nothing is written; out of one, "copy" means extract (another path).
        reject_archive_writes(&sources)?;
        self.require_writable(&sources)?;
        let vfs = self.source_vfs(&sources)?;
        let dirs = parent_dirs(&sources);
        let name = describe("Duplizieren", &sources);
        let title = title_of("copy", &sources);
        let recorder = self.undo_recorder(dirs.clone());
        let remote = self.undo_location(&sources[0]);
        let local = sources.iter().all(|p| p.scheme() == Scheme::Local);
        let lane = sources
            .first()
            .and_then(VPath::parent)
            .map(|dir| crate::lanes::destination_lane(&dir))
            .ok_or_else(|| UiError::new("invalidPath", "Ungültiger Pfad"))?;
        let mount_table = self.mount_table();
        let errors = self.shared.errors.clone();
        // On a server only a copy that was read back can be taken back later.
        let policy = self.load_core_settings().0.verify_policy;
        let verify = crate::verification::mode(&sources[0], policy);
        self.submit_job_with_lane(
            name,
            Some(title),
            JobPaths {
                dirs,
                touched: sources.iter().map(vpath_text).collect(),
            },
            lane,
            move |resolver| {
                Box::new(move |job| {
                    let job = job.with_verify(verify).with_error_resolver(Some(Arc::new(
                        crate::item_error::BridgeErrorResolver {
                            job: resolver.job.clone(),
                            bridge: errors,
                            sink: resolver.sink.clone(),
                        },
                    )));
                    let report = ops::duplicate_checked(&*vfs, &sources, &job, |parent| {
                        profile_for(parent, mount_table.as_deref())
                    });
                    if let Some(location) = remote {
                        recorder.remote(
                            location,
                            &*vfs,
                            RemoteOperation::Copy(&report.remote_created),
                        );
                    } else if local {
                        recorder.record_copy(&report);
                    }
                    report
                })
            },
        )
    }

    pub fn move_items(&self, sources: &[String], destination: &str) -> Result<u64, UiError> {
        self.transfer(sources, destination, true, None, None, None)
    }

    pub fn trash_empty(&self) -> Result<TrashEmptyDto, UiError> {
        let table = dualfile_core::packaging::read_host_file(
            std::path::Path::new("/proc/self/mountinfo"),
            4 * 1024 * 1024,
        )
        .map_err(|_| UiError::new("timeout", "timeout"))?;
        let discovery = dualfile_core::trash_empty::discover_report(
            &table,
            &dualfile_core::system_places::DiscoveryPaths::system().data,
        )
        .map_err(UiError::from)?;
        let skipped = discovery
            .skipped
            .iter()
            .map(|s| SkippedTrashDto {
                path: s.path.to_string_lossy().into_owned(),
                reason: match s.reason {
                    dualfile_core::trash_empty::SkipReason::OtherWritable => "otherWritable",
                    dualfile_core::trash_empty::SkipReason::NoAccess => "noAccess",
                },
                mode: s.mode,
            })
            .collect();
        let dirs = discovery.found;
        let touched: Vec<_> = dirs
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        // This second lease is retained by isolated deletion workers even after a response timeout.
        let lease = Arc::new(crate::mount_guard::job(&touched)?);
        let id = self.submit_job_titled(
            "Empty trash".into(),
            JobTitleDto::new("emptyTrash", "", 0),
            JobPaths::read(touched),
            move |_| Box::new(move |job| dualfile_core::trash_empty::empty(dirs, job, lease)),
        )?;
        Ok(TrashEmptyDto { id, skipped })
    }

    #[cfg(test)]
    pub fn trash(&self, items: &[String]) -> Result<u64, UiError> {
        self.trash_checked(items, None)
    }

    pub fn trash_checked(
        &self,
        items: &[String],
        search: Option<&SearchSources>,
    ) -> Result<u64, UiError> {
        let items = self.paths(items)?;
        reject_archive_writes(&items)?;
        // A server has no trash; it is never replaced by deleting for good (that needs the
        // delete plan and its confirmation).
        reject_remote(&items, MSG_NO_REMOTE_TRASH)?;
        // A phone (MTP through GVfs) has no trash either; the job would fail with "not found".
        let runtime = dualfile_core::system_places::DiscoveryPaths::system().runtime;
        if items.iter().any(|p| on_phone(p.path(), &runtime)) {
            return Err(UiError::new("unsupported", MSG_NO_REMOTE_TRASH));
        }
        reject_roots(&items)?;
        let expected = if let Some(search) = search {
            let root = self.path(&search.root)?;
            if root.scheme() != Scheme::Local || items.len() != search.identities.len() {
                return Err(UiError::new("invalidInput", "Ungültige Auswahl"));
            }
            Some((root, search.identities.clone()))
        } else {
            None
        };
        let name = describe("Papierkorb", &items);
        let title = title_of("trash", &items);
        let dirs = parent_dirs(&items);
        let recorder = self.undo_recorder(dirs.clone());
        self.submit_job_titled(name, title, dirs, move |_| {
            Box::new(move |job| {
                let mut report = ops::trash_with_search(
                    &LocalVfs,
                    &items,
                    job,
                    &mut |_| None,
                    expected.as_ref(),
                );
                let recorded = recorder.journal.record_trash(&report);
                if matches!(recorded, Ok(Some(_))) {
                    report
                        .warnings
                        .push((report.done[0].clone(), "undoRecorded".into()));
                }
                recorder.record(recorded);
                report
            })
        })
    }

    pub fn trash_list(&self) -> Result<dualfile_core::trash_view::TrashList, UiError> {
        let _lease = crate::mount_guard::job(&[trash_data_dir()])?;
        Ok(dualfile_core::trash_view::list()?)
    }

    /// Restores trash items by id; returns the restored original paths.
    pub fn trash_restore(&self, ids: &[String]) -> Result<Vec<String>, UiError> {
        let _lease = crate::mount_guard::job(&[trash_data_dir()])?;
        let paths = dualfile_core::trash_view::restore(ids)?;
        for path in &paths {
            if let Some(parent) = std::path::Path::new(path).parent() {
                self.announce_dir(&parent.to_string_lossy());
            }
        }
        Ok(paths)
    }

    /// Deletes trash items for good by id; the UI asks for confirmation first.
    pub fn trash_purge(&self, ids: &[String]) -> Result<usize, UiError> {
        let _lease = crate::mount_guard::job(&[trash_data_dir()])?;
        Ok(dualfile_core::trash_view::purge(ids)?)
    }

    pub fn restore_from_trash(&self, items: &[String]) -> Result<(), UiError> {
        let items = self.paths(items)?;
        reject_archive_writes(&items)?;
        reject_remote(&items, MSG_NO_REMOTE_TRASH)?;
        let mut touched: Vec<_> = items.iter().map(vpath_text).collect();
        touched.push(
            dualfile_core::system_places::DiscoveryPaths::system()
                .data
                .join("Trash")
                .to_string_lossy()
                .into_owned(),
        );
        let _lease = crate::mount_guard::job(&touched)?;
        let report = ops::restore_from_trash(&items)?;
        if report.done.len() < items.len() {
            return Err(UiError::new(
                "notFound",
                "Nicht alle Einträge sind im Papierkorb vorhanden",
            ));
        }
        for dir in parent_dirs(&items) {
            self.announce_dir(&dir);
        }
        Ok(())
    }

    #[cfg(test)]
    pub fn plan_delete(&self, items: &[String]) -> Result<DeletePlanDto, UiError> {
        self.plan_delete_checked(items, None)
    }

    pub fn plan_delete_checked(
        &self,
        items: &[String],
        search: Option<&SearchSources>,
    ) -> Result<DeletePlanDto, UiError> {
        let items = self.paths(items)?;
        reject_archive_writes(&items)?;
        reject_roots(&items)?;
        self.require_writable(&items)?;
        // One plan, one place: a plan on a server is bound to that connection.
        let vfs = self.source_vfs(&items)?;
        if let Some(search) = search {
            reject_remote(&items, MSG_NO_REMOTE_TRASH)?;
            self.validate_hits(&items, search, &*vfs)?;
        }
        let mut plan = ops::plan_delete(&*vfs, &items);
        if let Some(search) = search {
            plan.bind_search(&*vfs, self.path(&search.root)?, &items, &search.identities)?;
        }
        let dto = delete_plan_dto(&plan);
        let place = items[0]
            .conn_id()
            .map(|id| (items[0].scheme(), id.to_owned()));
        self.plans.insert(
            plan,
            describe("Löschen", &items),
            title_of("delete", &items),
            parent_dirs(&items),
            place,
        );
        Ok(dto)
    }

    /// Permanent delete: only with the token of a stored plan, and a plan counts once. A
    /// plan made on a server connection only runs on that connection; if it is gone (even if
    /// the same server was connected again, which gets a new connection id) the token is
    /// refused and nothing is deleted.
    pub fn delete_permanent(
        &self,
        plan: &DeletePlanInput,
        confirmed_token: &str,
    ) -> Result<u64, UiError> {
        let mismatch = || {
            UiError::new(
                "invalidToken",
                "Die Bestätigung gehört nicht zu diesem Löschplan",
            )
        };
        if plan.token != confirmed_token {
            return Err(mismatch());
        }
        let stored = self.plans.take(confirmed_token).ok_or_else(mismatch)?;
        let token = stored.plan.token;
        debug_assert_eq!(token_text(token), confirmed_token);
        let vfs: Arc<dyn Vfs> = match &stored.place {
            None => Arc::new(LocalVfs),
            Some((scheme, id)) => {
                let root = match scheme {
                    Scheme::Sftp => VPath::sftp(id, "/"),
                    Scheme::Smb => VPath::smb(id, "/"),
                    Scheme::Webdav => VPath::webdav(id, "/"),
                    Scheme::Plugin => VPath::plugin(id, "/"),
                    _ => VPath::ftp(id, "/"),
                }
                .map_err(|_| mismatch())?;
                self.router.vfs_for(&root).map_err(|_| mismatch())?
            }
        };
        let remote = vfs
            .remote_endpoint()
            .and_then(|(scheme, id)| self.undo_endpoint(scheme, id));
        let recorder = self.undo_recorder(stored.dirs.clone());
        self.submit_job_titled(stored.name, stored.title, stored.dirs, move |_| {
            Box::new(move |job| {
                let report = ops::delete_permanent(&*vfs, &stored.plan, token, job);
                if let Some(location) = remote {
                    recorder.remote(
                        location,
                        &*vfs,
                        RemoteOperation::Unavailable(
                            UndoKind::Delete,
                            &report.done,
                            UndoError::NoTrash,
                        ),
                    );
                }
                report
            })
        })
    }

    #[cfg(test)]
    pub fn rename(&self, path: &str, new_name: &str) -> Result<RenameDto, UiError> {
        self.rename_checked(path, new_name, None)
    }

    pub fn rename_checked(
        &self,
        path: &str,
        new_name: &str,
        search: Option<&SearchSources>,
    ) -> Result<RenameDto, UiError> {
        let path = self.path(path)?;
        reject_archive_writes(std::slice::from_ref(&path))?;
        reject_root(&path)?;
        self.require_writable(std::slice::from_ref(&path))?;
        let parent = path
            .parent()
            .ok_or_else(|| UiError::new("invalidPath", "Ungültiger Pfad"))?;
        validate_name_for(new_name, self.name_profile(&parent))?;
        let vfs = self.vfs(&path)?;
        let old_path = vpath_text(&path);
        if path.path().file_name().and_then(|n| n.to_str()) == Some(new_name) {
            return Ok(RenameDto {
                new_path: old_path.clone(),
                old_path,
            });
        }
        let _lease = crate::mount_guard::job(&[vpath_text(&path)])?;
        let remote = self.undo_location(&path);
        if let Some(search) = search {
            reject_remote(std::slice::from_ref(&path), MSG_NO_REMOTE_TRASH)?;
            self.validate_hits(std::slice::from_ref(&path), search, &*vfs)?;
        }
        let result = ops::rename_entry(&*vfs, &path, new_name)?;
        let recorder = self.undo_recorder(parent_dirs(std::slice::from_ref(&path)));
        if let Some(location) = remote {
            recorder.remote(
                location,
                &*vfs,
                RemoteOperation::Rename(&[(path.clone(), result.new.clone())]),
            );
        } else {
            recorder.record(self.undo.record_rename(&path, &result.new, false));
        }
        if let Some(parent) = path.parent() {
            self.announce_dir(&vpath_text(&parent));
        }
        Ok(RenameDto {
            old_path,
            new_path: vpath_text(&result.new),
        })
    }

    /// Renames several entries of one folder as a job. Names are checked here for a quick
    /// answer and again by the core, which also checks duplicates, collisions and sources.
    /// The job's `failed` list holds old paths; `done` the new ones.
    pub fn rename_many(&self, folder: &str, items: &[RenameItemDto]) -> Result<u64, UiError> {
        self.rename_many_reviewed(folder, items, &[])
    }

    pub fn rename_many_reviewed(
        &self,
        folder: &str,
        items: &[RenameItemDto],
        expected: &[crate::convert::RenameExpectedDto],
    ) -> Result<u64, UiError> {
        if items.is_empty() {
            return Err(UiError::new(
                "invalidInput",
                "Keine Einträge zum Umbenennen",
            ));
        }
        if items.len() > MAX_ITEMS {
            return Err(UiError::new("invalidInput", "Zu viele Einträge"));
        }
        let folder = self.path(folder)?;
        reject_archive_writes(std::slice::from_ref(&folder))?;
        self.require_writable(std::slice::from_ref(&folder))?;
        let vfs = self.vfs(&folder)?;
        let profile = self.name_profile(&folder);
        let names = items
            .iter()
            .map(|item| item.new_name.clone())
            .collect::<Vec<_>>();
        let issues = check_batch(&names, profile);
        if issues.iter().any(|issue| {
            issue.is_some_and(|issue| issue != dualfile_core::names::NameIssue::Duplicate)
        }) {
            return Err(UiError::new("invalidName", "Ungültiger Name"));
        }
        let mut old_paths = Vec::with_capacity(items.len());
        let mut pairs = Vec::with_capacity(items.len());
        for item in items {
            check_name(&item.old_name)?;
            old_paths.push(folder.join(&item.old_name)?);
            pairs.push((item.old_name.clone(), item.new_name.clone()));
        }
        if !expected.is_empty() && expected.len() != items.len() {
            return Err(UiError::new(
                "invalidInput",
                "Quellversionen sind unvollständig",
            ));
        }
        let expected = items
            .iter()
            .zip(expected)
            .map(|(item, version)| (item.old_name.clone(), version.clone()))
            .collect::<std::collections::HashMap<_, _>>();
        let name = describe("Umbenennen", &old_paths);
        let title = title_of("rename", &old_paths);
        let dirs = vec![vpath_text(&folder)];
        let remote = self.undo_location(&folder);
        let recorder = self.undo_recorder(dirs.clone());
        self.submit_job_titled(name, title, dirs, move |_| {
            Box::new(move |job| {
                let staying = if profile == NameProfile::Compatible {
                    let moving: std::collections::HashSet<_> = pairs
                        .iter()
                        .filter(|(old, new)| old != new)
                        .map(|(old, _)| old.as_str())
                        .collect();
                    match vfs.list(&folder) {
                        Ok(entries) => entries
                            .into_iter()
                            .filter(|entry| !moving.contains(entry.name.as_str()))
                            .map(|entry| entry.name.to_lowercase())
                            .collect::<std::collections::HashSet<_>>(),
                        Err(error) => {
                            return OpReport {
                                failed: vec![(folder, error)],
                                ..OpReport::default()
                            }
                        }
                    }
                } else {
                    std::collections::HashSet::new()
                };
                let duplicates = old_paths
                    .into_iter()
                    .zip(&pairs)
                    .zip(issues)
                    .filter(|((_, (old, new)), issue)| {
                        *issue == Some(dualfile_core::names::NameIssue::Duplicate)
                            || (old != new && staying.contains(&new.to_lowercase()))
                    })
                    .map(|((path, (_, name)), _)| {
                        (path, dualfile_core::Error::InvalidName(name.clone()))
                    })
                    .collect::<Vec<_>>();
                if !duplicates.is_empty() {
                    return OpReport {
                        failed: duplicates,
                        ..OpReport::default()
                    };
                }
                let check_source = |old: &str, entry: &dualfile_core::vfs::Entry| {
                    expected.get(old).is_some_and(|version| {
                        version.kind == crate::convert::kind_name(entry.kind)
                            && version.size == entry.size
                            && version.modified == entry.modified.map(crate::convert::millis)
                    })
                };
                let result = if expected.is_empty() {
                    multirename::rename_many(&*vfs, &folder, &pairs, job)
                } else {
                    multirename::rename_reviewed(
                        &*vfs,
                        &folder,
                        &pairs,
                        job,
                        &check_source,
                        profile == NameProfile::Compatible,
                    )
                };
                match result {
                    Ok(report) => {
                        let pairs = report
                            .renamed
                            .iter()
                            .map(|r| (r.old.clone(), r.new.clone()))
                            .collect::<Vec<_>>();
                        if let Some(location) = remote {
                            recorder.remote(location, &*vfs, RemoteOperation::Rename(&pairs));
                        } else {
                            recorder.record(recorder.journal.record_renames(&pairs));
                        }
                        report.into_op_report()
                    }
                    Err(error) => OpReport {
                        failed: vec![(folder, error)],
                        ..OpReport::default()
                    },
                }
            })
        })
    }

    pub fn make_dir(&self, parent: &str, name: &str) -> Result<String, UiError> {
        let parent = self.path(parent)?;
        reject_archive_writes(std::slice::from_ref(&parent))?;
        self.require_writable(std::slice::from_ref(&parent))?;
        validate_name_for(name, self.name_profile(&parent))?;
        let vfs = self.vfs(&parent)?;
        let _lease = crate::mount_guard::job(&[vpath_text(&parent)])?;
        let remote = self.undo_location(&parent);
        let created = ops::make_dir(&*vfs, &parent, name)?;
        let recorder = self.undo_recorder(vec![vpath_text(&parent)]);
        if let Some(location) = remote {
            recorder.remote(location, &*vfs, RemoteOperation::MakeDir(&created));
        } else {
            recorder.record(self.undo.record_make_dir(&created));
        }
        self.announce_dir(&vpath_text(&parent));
        Ok(vpath_text(&created))
    }

    pub fn make_file(&self, parent: &str, name: &str) -> Result<String, UiError> {
        let parent = self.path(parent)?;
        reject_archive_writes(std::slice::from_ref(&parent))?;
        self.require_writable(std::slice::from_ref(&parent))?;
        validate_name_for(name, self.name_profile(&parent))?;
        let vfs = self.vfs(&parent)?;
        let _lease = crate::mount_guard::job(&[vpath_text(&parent)])?;
        let remote = self.undo_location(&parent);
        let created = ops::make_file(&*vfs, &parent, name)?;
        let recorder = self.undo_recorder(vec![vpath_text(&parent)]);
        if let Some(location) = remote {
            recorder.remote(location, &*vfs, RemoteOperation::MakeFile(&created));
        } else {
            recorder.record(self.undo.record_make_file(&created));
        }
        self.announce_dir(&vpath_text(&parent));
        Ok(vpath_text(&created))
    }

    pub fn open_external(&self, path: &str) -> Result<(), UiError> {
        let path = self.path(path)?;
        if path.scheme().is_remote() || path.scheme() == Scheme::Archive {
            // Archive/server/plugin files cannot be handed to xdg-open directly: copy the file into a
            // private temp directory first, then open that local copy.
            let vfs = self.vfs_for_read(&path)?;
            let (dir, bytes) = fetch_remote_to_temp(vfs.as_ref(), &path, MAX_OPEN_EXTERNAL_BYTES)?;
            let local = dir.path().join(remote_open_name(&path));
            spawn_opener_reporting(xdg_open_command(&local))?;
            // Keep the copy (the opened program may still have it open), bounded by a total budget:
            // the oldest copies are dropped (their files removed) once the budget is exceeded.
            {
                let mut kept = self.open_temp.lock_unpoisoned();
                kept.push((dir, bytes));
                let mut total: u64 = kept.iter().map(|(_, b)| *b).sum();
                while total > OPEN_TEMP_BUDGET && kept.len() > 1 {
                    let (_, b) = kept.remove(0);
                    total -= b;
                }
            }
            return Ok(());
        }
        std::fs::metadata(path.path())
            .map_err(|error| io_error("Die Datei", path.path(), &error))?;
        if dualfile_core::run_file::is_launcher(path.path()) {
            return Err(UiError::new("launcherNotOpened", ""));
        }
        spawn_opener_reporting(xdg_open_command(path.path()))
    }

    pub fn job_pause(&self, id: u64) -> Result<(), UiError> {
        if !self.jobs.status(id).is_some_and(|s| {
            matches!(
                s.state,
                JobState::Queued | JobState::Running | JobState::Paused
            )
        }) {
            return Err(UiError::new(
                "invalidInput",
                "Der Auftrag kann nicht pausiert werden",
            ));
        }
        self.jobs
            .pause(id)
            .then_some(())
            .ok_or_else(|| UiError::new("invalidInput", "Der Auftrag kann nicht pausiert werden"))
    }

    pub fn job_resume(&self, id: u64) -> Result<(), UiError> {
        if !self.jobs.status(id).is_some_and(|s| {
            matches!(
                s.state,
                JobState::Queued | JobState::Running | JobState::Paused
            )
        }) {
            return Err(UiError::new(
                "invalidInput",
                "Der Auftrag kann nicht fortgesetzt werden",
            ));
        }
        self.jobs.resume(id).then_some(()).ok_or_else(|| {
            UiError::new("invalidInput", "Der Auftrag kann nicht fortgesetzt werden")
        })
    }

    pub fn cancel_job(&self, id: u64) -> Result<(), UiError> {
        let Some(status) = self.jobs.status(id) else {
            return Err(UiError::new(
                "notFound",
                format!("Auftrag {id} nicht gefunden"),
            ));
        };
        if matches!(
            status.state,
            JobState::Queued | JobState::Running | JobState::Paused
        ) {
            self.jobs.cancel(id);
            self.shared.conflicts.cancel(id);
            self.shared.errors.cancel(id);
        }
        Ok(())
    }

    pub fn active_jobs_count(&self) -> usize {
        self.jobs
            .list()
            .iter()
            .filter(|(_, s)| active_job(s.state))
            .count()
    }
    pub fn answer_item_error(
        &self,
        id: u64,
        decision: crate::item_error::ErrorDecisionDto,
    ) -> Result<(), UiError> {
        if self.shared.errors.answer(id, decision.core()) {
            Ok(())
        } else {
            Err(UiError::new("notFound", "Keine offene Fehlerfrage"))
        }
    }
    pub fn answer_conflict(&self, job_id: u64, answer: ConflictAnswerDto) -> Result<(), UiError> {
        if self.shared.conflicts.answer(job_id, answer.to_core()) {
            Ok(())
        } else {
            Err(UiError::new(
                "notFound",
                format!("Auftrag {job_id} wartet auf keine Antwort"),
            ))
        }
    }

    pub fn jobs(&self) -> Vec<JobStatusDto> {
        self.jobs
            .list()
            .iter()
            .map(|(id, status)| self.shared.status_dto(*id, status))
            .collect()
    }

    fn load_core_settings(&self) -> (settings::Settings, settings::LoadOutcome) {
        settings::load_with_diagnostics(&self.config_dir, |message| log::warn!("{message}"))
    }

    pub fn load_settings(&self) -> LoadedSettingsDto {
        let (loaded, outcome) = self.load_core_settings();
        *lock(&self.tools) = loaded.external_tools.clone();
        LoadedSettingsDto {
            interrupted_moves: dualfile_core::sort::interrupted_moves(),
            settings: SettingsDto::from(&loaded),
            outcome: outcome.into(),
        }
    }

    /// Leaves the accepted tools alone: only what the UI shows may be started.
    pub fn terminal_shell(&self) -> String {
        self.load_core_settings().0.terminal_shell
    }

    /// The profile list is not part of what the UI saves: the stored profiles (with their
    /// pins) are kept as they are, and the file is written as the current version.
    pub fn save_settings(&self, new: &SettingsDto) -> Result<(), UiError> {
        validate_settings(new)?;
        // Revoking network activity must not wait for settings IO or depend on a successful save.
        if !new.sidebar_discovery {
            self.discovery.set_enabled(false, self.shared.sink.as_ref());
        }
        let _guard = lock(&self.connections.settings_lock);
        let (current, _) = self.load_core_settings();
        let mut updated = settings::Settings::from(new);
        updated.connections = current.connections;
        updated.plugins = current.plugins;
        updated.version = settings::SETTINGS_VERSION;
        settings::save(&self.config_dir, &updated, false)?;
        *lock(&self.tools) = updated.external_tools;
        self.discovery
            .set_enabled(updated.sidebar_discovery, self.shared.sink.as_ref());
        Ok(())
    }

    /// Starts a user-defined program. The UI names only the tool and the paths.
    pub fn external_tool_run(
        &self,
        id: &str,
        context: &dualfile_core::external_tool::ToolContext,
    ) -> Result<(), UiError> {
        use dualfile_core::external_tool::{start, ToolError};
        let tool = lock(&self.tools)
            .iter()
            .find(|t| t.id == id)
            .cloned()
            .ok_or_else(|| UiError::new("toolUnknown", ""))?;
        // The sandbox sees other files under the same paths, so nothing is started from there.
        if dualfile_core::packaging::packaging() == dualfile_core::packaging::Packaging::Flatpak {
            return Err(UiError::new("toolFlatpak", ""));
        }
        start(&tool, context, &self.home).map_err(|error| {
            log::warn!("External tool {id}: {}", error.kind());
            UiError {
                kind: error.kind().into(),
                message: match &error {
                    ToolError::Start(reason) => reason.clone(),
                    _ => tool.program.clone(),
                },
                label: error.side().map(|side| side.as_str().into()),
            }
        })
    }

    /// The local file behind `path`, if it may be started at all.
    fn program_path(&self, path: &str) -> Result<Option<PathBuf>, UiError> {
        let path = self.path(path)?;
        // U+FFFD may stand for other bytes: the listing cannot say which file is meant.
        let local = path.scheme() == Scheme::Local && !vpath_text(&path).contains('\u{fffd}');
        Ok(local.then(|| path.path().to_path_buf()))
    }

    /// What to start when `path` is opened, or `None` for everything that is opened normally.
    pub fn program_check(
        &self,
        path: &str,
    ) -> Result<Option<dualfile_core::run_file::Program>, UiError> {
        use dualfile_core::packaging::{packaging, Packaging};
        use dualfile_core::run_file::ProgramKind;
        let found = self
            .program_path(path)?
            .and_then(|path| dualfile_core::run_file::check(&path));
        // Like for the user's own tools: the sandbox is not the system the file is meant for.
        // Scripts still open as text there.
        match found {
            Some(program) if packaging() == Packaging::Flatpak => match program.kind {
                ProgramKind::Binary => Err(UiError::new("runFlatpak", "")),
                ProgramKind::Script => Ok(None),
            },
            found => Ok(found),
        }
    }

    /// Starts the program the UI was given `token` for. `make_executable` is the user's consent
    /// to add the missing permission.
    pub fn program_run(
        &self,
        path: &str,
        token: &str,
        make_executable: bool,
    ) -> Result<(), UiError> {
        use dualfile_core::packaging::{packaging, Packaging};
        use dualfile_core::run_file::RunError;
        if packaging() == Packaging::Flatpak {
            return Err(UiError::new("runFlatpak", ""));
        }
        let changed = || UiError::new("runChanged", "");
        let path = self.program_path(path)?.ok_or_else(changed)?;
        dualfile_core::run_file::run(&path, token, make_executable).map_err(|error| {
            log::warn!("Program start failed: {error:?}");
            match error {
                RunError::Changed => changed(),
                RunError::NotExecutable => UiError::new("runNotExecutable", ""),
                RunError::Permission(reason) => UiError::new("runPermission", reason),
                RunError::Drive => UiError::new("runDrive", ""),
                RunError::Interpreter => UiError::new("runInterpreter", ""),
                RunError::Format => UiError::new("runFormat", ""),
                RunError::Start(reason) => UiError::new("runStart", reason),
                RunError::Ended(reason) => UiError::new("runEnded", reason),
            }
        })
    }

    /// Replaces the set of watched folders. An empty list stops watching.
    pub fn watch(&self, paths: &[String]) -> Result<(), UiError> {
        if paths.len() > MAX_WATCHED {
            return Err(UiError::new(
                "invalidPath",
                "Zu viele Ordner zum Beobachten",
            ));
        }
        // Servers have no watcher: their locations are skipped (the UI reloads them by hand).
        let wanted = paths
            .iter()
            .filter(|raw| !is_remote_text(raw))
            .map(|raw| self.path(raw).map(|p| watch_target(&p)))
            .collect::<Result<BTreeSet<_>, _>>()?;
        let Some(watcher) = &self.watcher else {
            return Err(UiError::new(
                "unsupported",
                "Die Ordnerbeobachtung ist nicht verfügbar",
            ));
        };
        // Folders that cannot be watched are simply not reported; refresh stays manual there.
        let _unwatchable = watcher.set_paths(&wanted);
        Ok(())
    }

    /// App exit: cancel all jobs (open questions count as `Cancel`) and wait until they have
    /// cleaned up their temporary files.
    pub fn shutdown(&self) {
        self.discovery.stop();
        self.shared.conflicts.cancel_all();
        self.shared.errors.close();
        let active: Vec<u64> = self
            .jobs
            .list()
            .into_iter()
            .filter(|(_, status)| {
                matches!(
                    status.state,
                    JobState::Queued | JobState::Running | JobState::Paused
                )
            })
            .map(|(id, _)| id)
            .collect();
        for id in &active {
            self.jobs.cancel(*id);
            self.shared.conflicts.cancel(*id);
        }
        for id in active {
            let _ = self.jobs.wait(id);
        }
        // Remove the temp copies of remotely opened files (dropping each TempDir deletes it).
        self.open_temp.lock_unpoisoned().clear();
        self.close_connections();
        self.close_plugins();
    }
}

pub(crate) fn active_job(state: JobState) -> bool {
    matches!(
        state,
        JobState::Queued | JobState::Running | JobState::Paused
    )
}

fn trash_data_dir() -> String {
    dualfile_core::system_places::DiscoveryPaths::system()
        .data
        .join("Trash")
        .to_string_lossy()
        .into_owned()
}

#[cfg(test)]
mod tests;
