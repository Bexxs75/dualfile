//! Thumbnail view: batches, concurrency and the cache behind the `thumbnail_*` commands.
//! The decoding itself lives in `dualfile_core::thumbs`.
use crate::similar_space::ThumbnailGate;
use dualfile_core::{
    ops::JobHandle,
    poison::MutexExt,
    thumbs::{self, CacheInfo, ThumbCache, ThumbLimits, ThumbResult, ThumbStatus},
    vfs::{VPath, Vfs},
};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::PathBuf,
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc, Arc, Mutex,
    },
    time::{Duration, Instant},
};

/// Safety net for unreleased UI batches; running requests are never evicted.
const MAX_BATCHES: usize = 4096;
/// Includes active workers, so even simultaneous cancellations cannot exceed this bound.
const MAX_WORKERS: usize = 16;
const MAX_SVG_WORKERS: usize = 4;
/// Retired batch ids remembered (bounded): requests for them answer `cancelled`.
const MAX_RETIRED: usize = 8192;
const MB: u64 = 1 << 20;

/// Limits taken from the settings when a batch starts.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BatchLimits {
    pub max_file_bytes: u64,
    pub cache_limit_bytes: u64,
}
impl BatchLimits {
    pub fn from_settings(s: &dualfile_core::settings::Settings) -> Self {
        Self {
            max_file_bytes: u64::from(s.thumb_max_file_mb) * MB,
            cache_limit_bytes: u64::from(s.thumb_cache_limit_mb) * MB,
        }
    }
}

struct Batch {
    job: JobHandle,
    limits: BatchLimits,
    /// Remote files admitted so far (cache hits count too).
    remote: usize,
    /// Requests of this batch that are waiting or running.
    active: usize,
}

#[derive(Default)]
struct Batches {
    order: VecDeque<u64>,
    map: HashMap<u64, Batch>,
    retired: VecDeque<u64>,
    retired_set: HashSet<u64>,
}
impl Batches {
    /// The state of batch `id`; `None` when the id was retired (its work is cancelled and it
    /// must not start over with fresh counters).
    fn entry(&mut self, id: u64, limits: impl FnOnce() -> BatchLimits) -> Option<&mut Batch> {
        if self.retired_set.contains(&id) {
            return None;
        }
        if !self.map.contains_key(&id) {
            self.enforce_cap();
            self.order.push_back(id);
            self.map.insert(
                id,
                Batch {
                    job: JobHandle::silent(),
                    limits: limits(),
                    remote: 0,
                    active: 0,
                },
            );
        }
        self.map.get_mut(&id)
    }

    /// Makes room: the oldest batches without running requests are cancelled and retired.
    fn enforce_cap(&mut self) {
        while self.map.len() >= MAX_BATCHES {
            let Some(at) = self
                .order
                .iter()
                .position(|id| self.map.get(id).is_none_or(|b| b.active == 0))
            else {
                return;
            };
            let Some(old) = self.order.remove(at) else {
                return;
            };
            self.retire(old);
        }
    }
    fn retire(&mut self, id: u64) {
        if let Some(batch) = self.map.remove(&id) {
            batch.job.cancel();
        }
        self.order.retain(|&other| other != id);
        if self.retired_set.insert(id) {
            self.retired.push_back(id);
        }
        while self.retired.len() > MAX_RETIRED {
            if let Some(oldest) = self.retired.pop_front() {
                self.retired_set.remove(&oldest);
            }
        }
    }
}

/// Counts a request as running for as long as it lives.
struct Running<'a> {
    batches: &'a Mutex<Batches>,
    id: u64,
}
impl Drop for Running<'_> {
    fn drop(&mut self) {
        if let Some(batch) = self.batches.lock_unpoisoned().map.get_mut(&self.id) {
            batch.active = batch.active.saturating_sub(1);
        }
    }
}

struct WorkerCount(Arc<AtomicUsize>);
impl Drop for WorkerCount {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

#[cfg(test)]
type GeneratedHook = Arc<dyn Fn(&ThumbResult) + Send + Sync>;

pub struct ThumbService {
    cache: Arc<ThumbCache>,
    workers: Arc<AtomicUsize>,
    svg_workers: Arc<AtomicUsize>,
    timeout: Duration,
    #[cfg(test)]
    generated: Option<GeneratedHook>,
    #[cfg(test)]
    before_deadline: Option<Mutex<mpsc::Receiver<()>>>,
    gate: ThumbnailGate,
    batches: Mutex<Batches>,
}

impl ThumbService {
    /// At most `min(4, cores)` images are decoded at the same time.
    pub fn new(cache_dir: impl Into<PathBuf>) -> Self {
        let cores = std::thread::available_parallelism().map_or(2, |n| n.get());
        Self::with_limit(cache_dir, cores.min(4))
    }

    fn with_limit(cache_dir: impl Into<PathBuf>, limit: usize) -> Self {
        Self {
            cache: Arc::new(ThumbCache::new(cache_dir)),
            workers: Arc::new(AtomicUsize::new(0)),
            svg_workers: Arc::new(AtomicUsize::new(0)),
            timeout: Duration::from_secs(30),
            #[cfg(test)]
            generated: None,
            #[cfg(test)]
            before_deadline: None,
            gate: ThumbnailGate::with_limit(limit),
            batches: Mutex::new(Batches::default()),
        }
    }

    /// One thumbnail of batch `batch`. A remote file (or a local path on a network mount,
    /// `network_mount`) is only read when `allow_remote` is set, and then at most
    /// `REMOTE_BATCH_MAX` of them per batch (the rest is `remote_off`).
    #[cfg(test)]
    #[allow(clippy::too_many_arguments)]
    pub fn get(
        &self,
        batch: u64,
        vfs: Arc<dyn Vfs>,
        path: &VPath,
        location: &str,
        allow_remote: bool,
        network_mount: bool,
        limits: impl FnOnce() -> BatchLimits,
    ) -> ThumbResult {
        self.get_resolved(
            batch,
            move |_| Some(vfs),
            path,
            location,
            allow_remote,
            network_mount,
            limits,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn get_resolved(
        &self,
        batch: u64,
        resolve: impl FnOnce(&VPath) -> Option<Arc<dyn Vfs>> + Send + 'static,
        path: &VPath,
        location: &str,
        allow_remote: bool,
        network_mount: bool,
        limits: impl FnOnce() -> BatchLimits,
    ) -> ThumbResult {
        let remote = path.scheme().is_remote() || network_mount;
        if remote && !allow_remote {
            return ThumbResult::status(ThumbStatus::RemoteOff);
        }
        let (job, limits, _running) = {
            let mut table = self.batches.lock_unpoisoned();
            let Some(entry) = table.entry(batch, limits) else {
                return ThumbResult::status(ThumbStatus::Cancelled);
            };
            if remote {
                if entry.remote >= thumbs::REMOTE_BATCH_MAX {
                    return ThumbResult::status(ThumbStatus::RemoteOff);
                }
                entry.remote += 1;
            }
            entry.active += 1;
            (
                entry.job.clone(),
                entry.limits,
                Running {
                    batches: &self.batches,
                    id: batch,
                },
            )
        };
        self.cache.begin(limits.cache_limit_bytes);
        let Ok(_permit) = self.gate.acquire(&job) else {
            return ThumbResult::status(ThumbStatus::Cancelled);
        };
        if !remote && !thumbs::is_svg(path.path()) {
            let Some(vfs) = resolve(path) else {
                return ThumbResult::status(ThumbStatus::Unreadable);
            };
            let mut pending = None;
            let result = thumbs::generate_with_store(
                &*vfs,
                path,
                location,
                &ThumbLimits {
                    max_file_bytes: limits.max_file_bytes,
                    allow_remote,
                    cache_limit_bytes: limits.cache_limit_bytes,
                    network_mount,
                },
                &self.cache,
                &job,
                None,
                &mut |key, rendered| pending = Some((key.to_owned(), rendered.clone())),
            );
            #[cfg(test)]
            if let Some(hook) = &self.generated {
                hook(&result);
            }
            drop(_permit);
            if job.is_cancelled() {
                return ThumbResult::status(ThumbStatus::Cancelled);
            }
            if let Some((key, rendered)) = pending {
                self.cache.put(&key, &rendered, limits.cache_limit_bytes);
            }
            return result;
        }
        let (workers, max_workers) = if thumbs::is_svg(path.path()) {
            (&self.svg_workers, MAX_SVG_WORKERS)
        } else {
            (&self.workers, MAX_WORKERS)
        };
        if workers
            .try_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                (n < max_workers).then_some(n + 1)
            })
            .is_err()
        {
            return ThumbResult::status(ThumbStatus::Unreadable);
        }
        let worker_count = WorkerCount(workers.clone());
        let request = JobHandle::silent();
        let worker_job = request.clone();
        let svg_deadline = Arc::new(thumbs::SvgDeadline::default());
        let worker_deadline = svg_deadline.clone();
        let cache = self.cache.clone();
        let path = path.clone();
        let location = location.to_owned();
        let (send, receive) = mpsc::sync_channel(1);
        #[cfg(test)]
        let generated = self.generated.clone();
        let spawned = std::thread::Builder::new()
            .name("thumbnail-source".into())
            .spawn(move || {
                let _count = worker_count;
                let Some(vfs) = resolve(&path) else {
                    let _ = send.send((ThumbResult::status(ThumbStatus::Unreadable), None));
                    return;
                };
                let mut pending = None;
                let result = thumbs::generate_with_store(
                    &*vfs,
                    &path,
                    &location,
                    &ThumbLimits {
                        max_file_bytes: limits.max_file_bytes,
                        allow_remote,
                        cache_limit_bytes: limits.cache_limit_bytes,
                        network_mount,
                    },
                    &cache,
                    &worker_job,
                    Some(&worker_deadline),
                    &mut |key, rendered| {
                        pending = Some((key.to_owned(), rendered.clone()));
                    },
                );
                #[cfg(test)]
                if let Some(hook) = generated {
                    hook(&result);
                }
                let _ = send.send((result, pending));
            });
        if spawned.is_err() {
            return ThumbResult::status(ThumbStatus::Unreadable);
        }
        #[cfg(test)]
        if let Some(ready) = &self.before_deadline {
            ready
                .lock_unpoisoned()
                .recv_timeout(Duration::from_secs(5))
                .unwrap();
        }
        let deadline = Instant::now() + self.timeout;
        loop {
            if job.is_cancelled() || Instant::now() >= deadline {
                if !job.is_cancelled() {
                    svg_deadline.expire(&self.cache);
                }
                request.cancel();
                return ThumbResult::status(if job.is_cancelled() {
                    ThumbStatus::Cancelled
                } else {
                    ThumbStatus::Unreadable
                });
            }
            match receive.recv_timeout(Duration::from_millis(10)) {
                Ok((result, pending)) => {
                    if job.is_cancelled() || Instant::now() >= deadline {
                        if !job.is_cancelled() {
                            svg_deadline.expire(&self.cache);
                        }
                        request.cancel();
                        return ThumbResult::status(if job.is_cancelled() {
                            ThumbStatus::Cancelled
                        } else {
                            ThumbStatus::Unreadable
                        });
                    }
                    drop(_permit);
                    if let Some((key, rendered)) = pending {
                        self.cache.put(&key, &rendered, limits.cache_limit_bytes);
                    }
                    return result;
                }
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    return ThumbResult::status(ThumbStatus::Unreadable)
                }
            }
        }
    }

    /// Stops waiting and running jobs of the batch; jobs that arrive later answer
    /// `cancelled` too.
    pub fn cancel_batch(&self, batch: u64) {
        self.batches.lock_unpoisoned().retire(batch);
    }

    pub fn cache_info(&self) -> CacheInfo {
        self.cache.info()
    }

    pub fn cache_clear(&self) {
        self.cache.clear();
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use dualfile_core::{
        error::{Error, Result},
        vfs::{parse_ipc_path, Caps, Entry, LocalVfs, ReplaceMode, WriteFinish, WriteMode},
    };
    use std::sync::atomic::{AtomicUsize, Ordering};

    const LIMITS: BatchLimits = BatchLimits {
        max_file_bytes: 256 * MB,
        cache_limit_bytes: 64 * MB,
    };

    #[test]
    fn remote_quota_and_denial_precede_archive_resolution() {
        let (_dir, service) = service();
        let path = VPath::archive(VPath::local("/network/photos.zip").unwrap(), "/x.png").unwrap();
        let resolved = Arc::new(AtomicUsize::new(0));
        for (batch, allow, expected) in [(1, false, 0), (2, true, 200)] {
            for _ in 0..201 {
                let counter = resolved.clone();
                service.get_resolved(
                    batch,
                    move |_| {
                        counter.fetch_add(1, Ordering::SeqCst);
                        None
                    },
                    &path,
                    "archive",
                    allow,
                    true,
                    || LIMITS,
                );
            }
            assert_eq!(resolved.load(Ordering::SeqCst), expected);
        }
    }

    /// A server that counts how often it is asked and never serves anything.
    #[derive(Default)]
    struct Silent {
        asked: AtomicUsize,
        block: Option<(mpsc::Sender<()>, Mutex<mpsc::Receiver<()>>)>,
    }
    impl Vfs for Silent {
        fn list(&self, _: &VPath) -> Result<Vec<Entry>> {
            self.asked.fetch_add(1, Ordering::SeqCst);
            Err(Error::Disconnected)
        }
        fn stat(&self, _: &VPath) -> Result<Entry> {
            if let Some((entered, release)) = &self.block {
                entered.send(()).unwrap();
                let _ = release.lock_unpoisoned().recv();
            }
            self.asked.fetch_add(1, Ordering::SeqCst);
            Err(Error::Disconnected)
        }
        fn open_read(&self, _: &VPath) -> Result<Box<dyn std::io::Read + Send>> {
            self.asked.fetch_add(1, Ordering::SeqCst);
            Err(Error::Disconnected)
        }
        fn create_write(&self, _: &VPath, _: WriteMode) -> Result<Box<dyn WriteFinish>> {
            Err(Error::Disconnected)
        }
        fn mkdir(&self, _: &VPath) -> Result<()> {
            Err(Error::Disconnected)
        }
        fn rename(&self, _: &VPath, _: &VPath, _: ReplaceMode) -> Result<()> {
            Err(Error::Disconnected)
        }
        fn read_link(&self, _: &VPath) -> Result<String> {
            Err(Error::Disconnected)
        }
        fn create_symlink(&self, _: &str, _: &VPath) -> Result<()> {
            Err(Error::Disconnected)
        }
        fn trash(&self, _: &VPath) -> Result<()> {
            Err(Error::Disconnected)
        }
        fn remove_permanent(&self, _: &VPath) -> Result<()> {
            Err(Error::Disconnected)
        }
        fn capabilities(&self) -> Caps {
            Caps {
                can_trash: false,
                can_rename_in_place: false,
            }
        }
    }
    fn service() -> (tempfile::TempDir, ThumbService) {
        let dir = tempfile::tempdir().unwrap();
        let service = ThumbService::new(dir.path().join("cache"));
        (dir, service)
    }
    fn picture(dir: &std::path::Path, name: &str) -> VPath {
        let path = dir.join(name);
        image_bytes(&path);
        VPath::local(path).unwrap()
    }
    pub(crate) fn image_bytes(path: &std::path::Path) {
        // A valid 2x2 PNG (this crate has no image dependency of its own).
        const PNG: &[u8] = &[
            0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x02, 0x08, 0x02, 0x00, 0x00,
            0x00, 0xfd, 0xd4, 0x9a, 0x73, 0x00, 0x00, 0x00, 0x11, 0x49, 0x44, 0x41, 0x54, 0x78,
            0x9c, 0x63, 0xf8, 0xcf, 0xc0, 0xc0, 0xf0, 0x1f, 0x8c, 0x80, 0x18, 0x00, 0x1d, 0xf0,
            0x03, 0xfd, 0xd3, 0xd0, 0x7d, 0x26, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44,
            0xae, 0x42, 0x60, 0x82,
        ];
        std::fs::write(path, PNG).unwrap();
    }
    fn get(
        s: &ThumbService,
        batch: u64,
        vfs: Arc<dyn Vfs>,
        path: &VPath,
        allow: bool,
    ) -> ThumbResult {
        s.get(batch, vfs, path, "loc", allow, false, || LIMITS)
    }

    #[test]
    fn unreleased_idle_batches_survive_more_than_256_new_batches() {
        let mut table = Batches::default();
        table.entry(0, || LIMITS).unwrap().remote = 123;
        for id in 1..1000 {
            table.entry(id, || LIMITS);
        }
        assert_eq!(table.entry(0, || LIMITS).unwrap().remote, 123);
        table.retire(0);
        assert!(!table.map.contains_key(&0));
        assert!(table.entry(0, || LIMITS).is_none());
    }

    #[test]
    fn blocked_source_releases_gate_on_cancel_and_timeout_and_workers_are_bounded() {
        let (dir, _) = service();
        let mut s = ThumbService::with_limit(dir.path().join("blocked-cache"), 1);
        let local = picture(dir.path(), "local.png");
        let remote = parse_ipc_path("sftp:c1!/blocked.jpg").unwrap();
        let mut releases = Vec::new();
        for id in 0..MAX_WORKERS {
            s.timeout = if id == 1 {
                Duration::from_millis(100)
            } else {
                Duration::from_secs(30)
            };
            let (entered, waiting) = mpsc::channel();
            let (release, blocked) = mpsc::channel();
            releases.push(release);
            let server = Arc::new(Silent {
                asked: AtomicUsize::new(0),
                block: Some((entered, Mutex::new(blocked))),
            });
            std::thread::scope(|scope| {
                let (finished, result) = mpsc::channel();
                let service = &s;
                let path = &remote;
                let request = scope.spawn(move || {
                    finished
                        .send(get(service, id as u64, server, path, true).status)
                        .unwrap();
                });
                waiting.recv_timeout(Duration::from_secs(2)).unwrap();
                if id != 1 {
                    s.cancel_batch(id as u64);
                } // one request expires without cancellation
                let outcome = result.recv_timeout(Duration::from_secs(2));
                // Release the fake source even on failure, so the regression fails instead of hanging.
                if outcome.is_err() {
                    let _ = releases[id].send(());
                }
                request.join().unwrap();
                assert_eq!(
                    outcome.unwrap(),
                    if id == 1 {
                        ThumbStatus::Unreadable
                    } else {
                        ThumbStatus::Cancelled
                    }
                );
            });
            if id == 0 {
                assert_eq!(
                    get(&s, 100, Arc::new(LocalVfs), &local, false).status,
                    ThumbStatus::Ok
                );
                s.cache_clear();
            }
        }
        let server = Arc::new(Silent::default());
        assert_eq!(
            get(&s, 200, server.clone(), &remote, true).status,
            ThumbStatus::Unreadable
        );
        assert_eq!(server.asked.load(Ordering::SeqCst), 0);
        assert_eq!(s.workers.load(Ordering::SeqCst), MAX_WORKERS);
        assert_eq!(
            get(&s, 202, Arc::new(LocalVfs), &local, false).status,
            ThumbStatus::Ok
        );
        s.cache_clear();
        drop(releases);
        let deadline = Instant::now() + Duration::from_secs(2);
        while s.workers.load(Ordering::SeqCst) != 0 {
            assert!(Instant::now() < deadline);
            std::thread::yield_now();
        }
        assert_eq!(s.cache_info().files, 0);
        assert_eq!(
            get(&s, 201, Arc::new(LocalVfs), &local, false).status,
            ThumbStatus::Ok
        );
    }

    #[test]
    fn completed_worker_after_cancellation_never_publishes_and_local_keeps_gate() {
        for network_mount in [false, true] {
            let (dir, _) = service();
            let mut s = ThumbService::with_limit(dir.path().join("late"), 1);
            s.timeout = if network_mount {
                Duration::from_secs(30)
            } else {
                Duration::from_millis(20)
            };
            let path = picture(dir.path(), "ready.png");
            let (entered, waiting) = mpsc::channel();
            let (release, blocked) = mpsc::channel();
            let blocked = Mutex::new(blocked);
            s.generated = Some(Arc::new(move |result| {
                assert_eq!(result.status, ThumbStatus::Ok);
                entered.send(()).unwrap();
                blocked.lock_unpoisoned().recv().unwrap();
            }));
            std::thread::scope(|scope| {
                let (done, result) = mpsc::channel();
                let service = &s;
                let path = &path;
                let request = scope.spawn(move || {
                    done.send(service.get(
                        1,
                        Arc::new(LocalVfs),
                        path,
                        "late",
                        true,
                        network_mount,
                        || LIMITS,
                    ))
                    .unwrap();
                });
                waiting.recv_timeout(Duration::from_secs(2)).unwrap();
                if !network_mount {
                    // A local decode has neither a deadline nor an abkoppelbarer worker.
                    assert!(result.recv_timeout(Duration::from_millis(60)).is_err());
                    assert_eq!(s.workers.load(Ordering::SeqCst), 0);
                }
                s.cancel_batch(1);
                if network_mount {
                    let outcome = result.recv_timeout(Duration::from_secs(2));
                    release.send(()).unwrap();
                    assert_eq!(outcome.unwrap().status, ThumbStatus::Cancelled);
                } else {
                    assert!(result.recv_timeout(Duration::from_millis(30)).is_err());
                    release.send(()).unwrap();
                    assert_eq!(
                        result.recv_timeout(Duration::from_secs(2)).unwrap().status,
                        ThumbStatus::Cancelled
                    );
                }
                request.join().unwrap();
            });
            let deadline = Instant::now() + Duration::from_secs(2);
            while s.workers.load(Ordering::SeqCst) != 0 {
                assert!(Instant::now() < deadline);
                std::thread::yield_now();
            }
            assert_eq!(s.cache_info().files, 0);
        }
    }

    #[test]
    fn local_svg_deadline_and_cancel_discard_late_results() {
        for cancel in [false, true] {
            let (dir, _) = service();
            let mut s = ThumbService::with_limit(dir.path().join("svg-cache"), 1);
            let source = dir.path().join("late.svg");
            std::fs::write(&source, br#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect width="10" height="10"/></svg>"#).unwrap();
            let path = VPath::local(source).unwrap();
            let (entered, waiting) = mpsc::channel();
            let (release, blocked) = mpsc::channel();
            let blocked = Mutex::new(blocked);
            s.generated = Some(Arc::new(move |result| {
                assert_eq!(result.status, ThumbStatus::Ok);
                entered.send(()).unwrap();
                blocked.lock_unpoisoned().recv().unwrap();
            }));
            let result = if cancel {
                std::thread::scope(|scope| {
                    let request = scope.spawn(|| get(&s, 1, Arc::new(LocalVfs), &path, false));
                    waiting.recv_timeout(Duration::from_secs(5)).unwrap();
                    s.cancel_batch(1);
                    request.join().unwrap()
                })
            } else {
                s.before_deadline = Some(Mutex::new(waiting));
                s.timeout = Duration::ZERO;
                get(&s, 1, Arc::new(LocalVfs), &path, false)
            };
            assert_eq!(
                result.status,
                if cancel {
                    ThumbStatus::Cancelled
                } else {
                    ThumbStatus::Unreadable
                }
            );
            assert_eq!(s.cache_info().files, 0);
            assert_eq!(s.svg_workers.load(Ordering::SeqCst), 1);
            release.send(()).unwrap();
            let deadline = Instant::now() + Duration::from_secs(2);
            while s.svg_workers.load(Ordering::SeqCst) != 0 {
                assert!(Instant::now() < deadline);
                std::thread::yield_now();
            }
            assert_eq!(s.cache_info().files, 0);
            s.generated = None;
            s.before_deadline = None;
            s.timeout = Duration::from_secs(30);
            assert_eq!(
                get(&s, 2, Arc::new(LocalVfs), &path, false).status,
                if cancel {
                    ThumbStatus::Ok
                } else {
                    ThumbStatus::Unreadable
                }
            );
        }
    }

    #[test]
    fn expired_svg_revisions_do_not_restart_and_svg_workers_leave_remote_capacity() {
        let (dir, _) = service();
        let mut s = ThumbService::with_limit(dir.path().join("svg-workers"), 1);
        // Expire only after the worker registered its revision and reached the hook.
        let (entered, waiting) = mpsc::channel();
        s.before_deadline = Some(Mutex::new(waiting));
        s.timeout = Duration::ZERO;
        let calls = Arc::new(AtomicUsize::new(0));
        let observed = calls.clone();
        let (release, blocked) = mpsc::channel::<()>();
        let blocked = Mutex::new(blocked);
        s.generated = Some(Arc::new(move |result| {
            if result.status == ThumbStatus::Ok {
                observed.fetch_add(1, Ordering::SeqCst);
                entered.send(()).unwrap();
                let _ = blocked.lock_unpoisoned().recv();
            }
        }));
        let mut paths = Vec::new();
        for i in 0..MAX_SVG_WORKERS + 1 {
            let source = dir.path().join(format!("{i}.svg"));
            std::fs::write(&source, "<svg xmlns='http://www.w3.org/2000/svg' width='10' height='10'><rect width='10' height='10'/></svg>").unwrap();
            paths.push(VPath::local(source).unwrap());
        }
        for (i, path) in paths.iter().enumerate() {
            assert_eq!(
                s.get(
                    i as u64,
                    Arc::new(LocalVfs),
                    path,
                    &format!("svg-{i}"),
                    false,
                    false,
                    || LIMITS
                )
                .status,
                ThumbStatus::Unreadable
            );
        }
        assert_eq!(calls.load(Ordering::SeqCst), MAX_SVG_WORKERS);
        assert_eq!(s.svg_workers.load(Ordering::SeqCst), MAX_SVG_WORKERS);
        assert_eq!(s.workers.load(Ordering::SeqCst), 0);
        s.before_deadline = None;
        s.timeout = Duration::from_secs(30);
        let server = Arc::new(Silent::default());
        let remote = parse_ipc_path("sftp:c1!/other.png").unwrap();
        assert_eq!(
            get(&s, 100, server.clone(), &remote, true).status,
            ThumbStatus::Unreadable
        );
        assert_eq!(server.asked.load(Ordering::SeqCst), 1);
        drop(release);
        let deadline = Instant::now() + Duration::from_secs(2);
        while s.svg_workers.load(Ordering::SeqCst) != 0 {
            assert!(Instant::now() < deadline);
            std::thread::yield_now();
        }
        // Capacity is free again, but the timed-out revision remains blocked.
        assert_eq!(
            s.get(
                200,
                Arc::new(LocalVfs),
                &paths[0],
                "svg-0",
                false,
                false,
                || LIMITS
            )
            .status,
            ThumbStatus::Unreadable
        );
        assert_eq!(calls.load(Ordering::SeqCst), MAX_SVG_WORKERS);
        assert_eq!(s.cache_info().files, 0);
    }

    #[test]
    fn local_files_are_served_and_cached() {
        let (dir, s) = service();
        let path = picture(dir.path(), "a.png");
        let r = get(&s, 1, Arc::new(LocalVfs), &path, false);
        assert_eq!(r.status, ThumbStatus::Ok, "{r:?}");
        assert_eq!(s.cache_info().files, 1);
        s.cache_clear();
        assert_eq!(s.cache_info(), CacheInfo::default());
    }

    #[test]
    fn remote_without_permission_is_remote_off_and_never_asks_the_server() {
        let (_dir, s) = service();
        let server = Arc::new(Silent::default());
        let path = parse_ipc_path("sftp:c1!/a.jpg").unwrap();
        let r = get(&s, 1, server.clone(), &path, false);
        assert_eq!(r.status, ThumbStatus::RemoteOff);
        assert_eq!(server.asked.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn at_most_200_remote_files_per_batch_and_a_new_batch_starts_again() {
        let (_dir, s) = service();
        let server = Arc::new(Silent::default());
        let path = parse_ipc_path("webdav:c1!/a.jpg").unwrap();
        for n in 0..thumbs::REMOTE_BATCH_MAX {
            let r = get(&s, 7, server.clone(), &path, true);
            assert_eq!(r.status, ThumbStatus::Unreadable, "file {n}");
        }
        assert_eq!(
            server.asked.load(Ordering::SeqCst),
            thumbs::REMOTE_BATCH_MAX
        );
        let over = get(&s, 7, server.clone(), &path, true);
        assert_eq!(over.status, ThumbStatus::RemoteOff);
        assert_eq!(
            server.asked.load(Ordering::SeqCst),
            thumbs::REMOTE_BATCH_MAX
        );
        assert_eq!(
            get(&s, 8, server.clone(), &path, true).status,
            ThumbStatus::Unreadable
        );
    }

    #[test]
    fn local_files_do_not_count_against_the_remote_limit() {
        let (dir, s) = service();
        let path = picture(dir.path(), "a.png");
        for _ in 0..thumbs::REMOTE_BATCH_MAX + 5 {
            assert_eq!(
                get(&s, 1, Arc::new(LocalVfs), &path, true).status,
                ThumbStatus::Ok
            );
        }
    }

    #[test]
    fn a_cancelled_batch_answers_cancelled_now_and_later_but_others_are_unaffected() {
        let (dir, s) = service();
        let path = picture(dir.path(), "a.png");
        s.cancel_batch(3);
        assert_eq!(
            get(&s, 3, Arc::new(LocalVfs), &path, false).status,
            ThumbStatus::Cancelled
        );
        assert_eq!(
            get(&s, 3, Arc::new(LocalVfs), &path, false).status,
            ThumbStatus::Cancelled
        );
        assert_eq!(
            get(&s, 4, Arc::new(LocalVfs), &path, false).status,
            ThumbStatus::Ok
        );
        // Cancelling a batch that already served files stops the rest.
        s.cancel_batch(4);
        assert_eq!(
            get(&s, 4, Arc::new(LocalVfs), &path, false).status,
            ThumbStatus::Cancelled
        );
    }

    #[test]
    fn startup_cleanup_does_not_require_a_decoder_slot() {
        let (dir, _) = service();
        let path = picture(dir.path(), "a.png");
        let s = ThumbService::with_limit(dir.path().join("cache2"), 1);
        std::fs::create_dir_all(s.cache.dir()).unwrap();
        let legacy = s
            .cache
            .dir()
            .join(format!("{}-{}.t", "a".repeat(16), "b".repeat(64)));
        std::fs::write(&legacy, b"old").unwrap();
        let held = s.gate.acquire(&JobHandle::silent()).unwrap();
        s.batches
            .lock_unpoisoned()
            .entry(5, || LIMITS)
            .unwrap()
            .job
            .cancel();
        assert_eq!(
            get(&s, 5, Arc::new(LocalVfs), &path, false).status,
            ThumbStatus::Cancelled
        );
        assert!(!legacy.exists());
        drop(held);
    }

    #[test]
    fn cancelling_wakes_jobs_that_wait_for_a_free_decoder() {
        let (dir, _unused) = service();
        let path = picture(dir.path(), "a.png");
        let s = ThumbService::with_limit(dir.path().join("cache2"), 1);
        let held = s.gate.acquire(&JobHandle::silent()).unwrap();
        let job = s
            .batches
            .lock_unpoisoned()
            .entry(5, || LIMITS)
            .unwrap()
            .job
            .clone();
        std::thread::scope(|scope| {
            let waiter = scope.spawn(|| get(&s, 5, Arc::new(LocalVfs), &path, false).status);
            std::thread::sleep(std::time::Duration::from_millis(60));
            job.cancel();
            assert_eq!(waiter.join().unwrap(), ThumbStatus::Cancelled);
        });
        drop(held);
        // With the slot free again another batch is served.
        assert_eq!(
            get(&s, 6, Arc::new(LocalVfs), &path, false).status,
            ThumbStatus::Ok
        );
    }

    #[test]
    fn the_oldest_idle_batches_are_retired_and_cancelled_and_never_restart() {
        let mut table = Batches::default();
        let first = table.entry(0, || LIMITS).unwrap().job.clone();
        for id in 1..(MAX_BATCHES as u64 + 10) {
            table.entry(id, || LIMITS);
        }
        assert_eq!(table.map.len(), MAX_BATCHES);
        assert!(!table.map.contains_key(&0));
        assert!(table.map.contains_key(&(MAX_BATCHES as u64 + 9)));
        assert!(first.is_cancelled(), "the retired batch is cancelled");
        assert!(table.entry(0, || LIMITS).is_none(), "and stays retired");
    }

    #[test]
    fn a_batch_with_running_requests_is_not_retired() {
        let mut table = Batches::default();
        table.entry(0, || LIMITS).unwrap().active = 1;
        for id in 1..(MAX_BATCHES as u64 + 10) {
            table.entry(id, || LIMITS);
        }
        assert!(table.map.contains_key(&0));
        assert!(!table.map[&0].job.is_cancelled());
        assert!(!table.map.contains_key(&1), "an idle one went instead");
    }

    #[test]
    fn a_retired_batch_does_not_get_a_fresh_remote_quota_and_cancel_still_works() {
        let (_dir, s) = service();
        let server = Arc::new(Silent::default());
        let path = parse_ipc_path("webdav:c1!/a.jpg").unwrap();
        for _ in 0..thumbs::REMOTE_BATCH_MAX {
            get(&s, 0, server.clone(), &path, true);
        }
        for id in 1..(MAX_BATCHES as u64 + 5) {
            get(
                &s,
                id,
                Arc::new(LocalVfs),
                &VPath::local("/nonexistent/a.txt").unwrap(),
                false,
            );
        }
        let asked = server.asked.load(Ordering::SeqCst);
        assert_eq!(asked, thumbs::REMOTE_BATCH_MAX);
        let r = get(&s, 0, server.clone(), &path, true);
        assert_eq!(r.status, ThumbStatus::Cancelled);
        assert_eq!(server.asked.load(Ordering::SeqCst), asked);
        s.cancel_batch(0);
    }

    #[test]
    fn local_paths_on_a_network_mount_obey_the_remote_rules() {
        let (dir, s) = service();
        let path = picture(dir.path(), "a.png");
        let net = |s: &ThumbService, batch, allow| {
            s.get(batch, Arc::new(LocalVfs), &path, "loc", allow, true, || {
                LIMITS
            })
        };
        assert_eq!(net(&s, 1, false).status, ThumbStatus::RemoteOff);
        assert_eq!(s.cache_info().files, 0);
        for n in 0..thumbs::REMOTE_BATCH_MAX {
            assert_eq!(net(&s, 2, true).status, ThumbStatus::Ok, "file {n}");
        }
        assert_eq!(net(&s, 2, true).status, ThumbStatus::RemoteOff);
        assert_eq!(net(&s, 3, true).status, ThumbStatus::Ok);
    }

    #[test]
    fn limits_come_from_the_settings() {
        let mut s = dualfile_core::settings::Settings::default();
        assert_eq!(
            BatchLimits::from_settings(&s),
            BatchLimits {
                max_file_bytes: 256 * MB,
                cache_limit_bytes: 512 * MB
            }
        );
        s.thumb_max_file_mb = 64;
        s.thumb_cache_limit_mb = 128;
        assert_eq!(BatchLimits::from_settings(&s).max_file_bytes, 64 * MB);
        assert_eq!(BatchLimits::from_settings(&s).cache_limit_bytes, 128 * MB);
    }
}
