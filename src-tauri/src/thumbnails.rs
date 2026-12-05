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
    collections::{HashMap, VecDeque},
    path::PathBuf,
    sync::Mutex,
};

/// Batches remembered (running or cancelled); the oldest are forgotten beyond this.
const MAX_BATCHES: usize = 256;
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
}

#[derive(Default)]
struct Batches {
    order: VecDeque<u64>,
    map: HashMap<u64, Batch>,
}
impl Batches {
    fn entry(&mut self, id: u64, limits: impl FnOnce() -> BatchLimits) -> &mut Batch {
        if !self.map.contains_key(&id) {
            if self.order.len() >= MAX_BATCHES {
                if let Some(old) = self.order.pop_front() {
                    self.map.remove(&old);
                }
            }
            self.order.push_back(id);
            self.map.insert(
                id,
                Batch {
                    job: JobHandle::silent(),
                    limits: limits(),
                    remote: 0,
                },
            );
        }
        self.map.get_mut(&id).expect("batch was just inserted")
    }
}

pub struct ThumbService {
    cache: ThumbCache,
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
            cache: ThumbCache::new(cache_dir),
            gate: ThumbnailGate::with_limit(limit),
            batches: Mutex::new(Batches::default()),
        }
    }

    /// One thumbnail of batch `batch`. A remote file is only read when `allow_remote` is
    /// set, and then at most `REMOTE_BATCH_MAX` of them per batch (the rest is `remote_off`).
    pub fn get(
        &self,
        batch: u64,
        vfs: &dyn Vfs,
        path: &VPath,
        location: &str,
        allow_remote: bool,
        limits: impl FnOnce() -> BatchLimits,
    ) -> ThumbResult {
        let remote = path.scheme().is_remote();
        if remote && !allow_remote {
            return ThumbResult::status(ThumbStatus::RemoteOff);
        }
        let (job, limits) = {
            let mut table = self.batches.lock_unpoisoned();
            let entry = table.entry(batch, limits);
            if remote {
                if entry.remote >= thumbs::REMOTE_BATCH_MAX {
                    return ThumbResult::status(ThumbStatus::RemoteOff);
                }
                entry.remote += 1;
            }
            (entry.job.clone(), entry.limits)
        };
        let Ok(_permit) = self.gate.acquire(&job) else {
            return ThumbResult::status(ThumbStatus::Cancelled);
        };
        thumbs::generate(
            vfs,
            path,
            location,
            &ThumbLimits {
                max_file_bytes: limits.max_file_bytes,
                allow_remote,
                cache_limit_bytes: limits.cache_limit_bytes,
            },
            &self.cache,
            &job,
        )
    }

    /// Stops waiting and running jobs of the batch; jobs that arrive later answer
    /// `cancelled` too.
    pub fn cancel_batch(&self, batch: u64, limits: impl FnOnce() -> BatchLimits) {
        self.batches
            .lock_unpoisoned()
            .entry(batch, limits)
            .job
            .cancel();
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

    /// A server that counts how often it is asked and never serves anything.
    #[derive(Default)]
    struct Silent {
        asked: AtomicUsize,
    }
    impl Vfs for Silent {
        fn list(&self, _: &VPath) -> Result<Vec<Entry>> {
            self.asked.fetch_add(1, Ordering::SeqCst);
            Err(Error::Disconnected)
        }
        fn stat(&self, _: &VPath) -> Result<Entry> {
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
    fn get(s: &ThumbService, batch: u64, vfs: &dyn Vfs, path: &VPath, allow: bool) -> ThumbResult {
        s.get(batch, vfs, path, "loc", allow, || LIMITS)
    }

    #[test]
    fn local_files_are_served_and_cached() {
        let (dir, s) = service();
        let path = picture(dir.path(), "a.png");
        let r = get(&s, 1, &LocalVfs, &path, false);
        assert_eq!(r.status, ThumbStatus::Ok, "{r:?}");
        assert_eq!(s.cache_info().files, 1);
        s.cache_clear();
        assert_eq!(s.cache_info(), CacheInfo::default());
    }

    #[test]
    fn remote_without_permission_is_remote_off_and_never_asks_the_server() {
        let (_dir, s) = service();
        let server = Silent::default();
        let path = parse_ipc_path("sftp:c1!/a.jpg").unwrap();
        let r = get(&s, 1, &server, &path, false);
        assert_eq!(r.status, ThumbStatus::RemoteOff);
        assert_eq!(server.asked.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn at_most_200_remote_files_per_batch_and_a_new_batch_starts_again() {
        let (_dir, s) = service();
        let server = Silent::default();
        let path = parse_ipc_path("webdav:c1!/a.jpg").unwrap();
        for n in 0..thumbs::REMOTE_BATCH_MAX {
            let r = get(&s, 7, &server, &path, true);
            assert_eq!(r.status, ThumbStatus::Unreadable, "file {n}");
        }
        assert_eq!(
            server.asked.load(Ordering::SeqCst),
            thumbs::REMOTE_BATCH_MAX
        );
        let over = get(&s, 7, &server, &path, true);
        assert_eq!(over.status, ThumbStatus::RemoteOff);
        assert_eq!(
            server.asked.load(Ordering::SeqCst),
            thumbs::REMOTE_BATCH_MAX
        );
        assert_eq!(
            get(&s, 8, &server, &path, true).status,
            ThumbStatus::Unreadable
        );
    }

    #[test]
    fn local_files_do_not_count_against_the_remote_limit() {
        let (dir, s) = service();
        let path = picture(dir.path(), "a.png");
        for _ in 0..thumbs::REMOTE_BATCH_MAX + 5 {
            assert_eq!(get(&s, 1, &LocalVfs, &path, true).status, ThumbStatus::Ok);
        }
    }

    #[test]
    fn a_cancelled_batch_answers_cancelled_now_and_later_but_others_are_unaffected() {
        let (dir, s) = service();
        let path = picture(dir.path(), "a.png");
        s.cancel_batch(3, || LIMITS);
        assert_eq!(
            get(&s, 3, &LocalVfs, &path, false).status,
            ThumbStatus::Cancelled
        );
        assert_eq!(
            get(&s, 3, &LocalVfs, &path, false).status,
            ThumbStatus::Cancelled
        );
        assert_eq!(get(&s, 4, &LocalVfs, &path, false).status, ThumbStatus::Ok);
        // Cancelling a batch that already served files stops the rest.
        s.cancel_batch(4, || LIMITS);
        assert_eq!(
            get(&s, 4, &LocalVfs, &path, false).status,
            ThumbStatus::Cancelled
        );
    }

    #[test]
    fn cancelling_wakes_jobs_that_wait_for_a_free_decoder() {
        let (dir, _unused) = service();
        let path = picture(dir.path(), "a.png");
        let s = ThumbService::with_limit(dir.path().join("cache2"), 1);
        let held = s.gate.acquire(&JobHandle::silent()).unwrap();
        let job = s.batches.lock_unpoisoned().entry(5, || LIMITS).job.clone();
        std::thread::scope(|scope| {
            let waiter = scope.spawn(|| get(&s, 5, &LocalVfs, &path, false).status);
            std::thread::sleep(std::time::Duration::from_millis(60));
            job.cancel();
            assert_eq!(waiter.join().unwrap(), ThumbStatus::Cancelled);
        });
        drop(held);
        // With the slot free again another batch is served.
        assert_eq!(get(&s, 6, &LocalVfs, &path, false).status, ThumbStatus::Ok);
    }

    #[test]
    fn the_oldest_batches_are_forgotten() {
        let mut table = Batches::default();
        for id in 0..(MAX_BATCHES as u64 + 10) {
            table.entry(id, || LIMITS);
        }
        assert_eq!(table.map.len(), MAX_BATCHES);
        assert!(!table.map.contains_key(&0));
        assert!(table.map.contains_key(&(MAX_BATCHES as u64 + 9)));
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
