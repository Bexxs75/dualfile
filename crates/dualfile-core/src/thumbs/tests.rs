use super::*;
use crate::{
    error::{Error, Result},
    similar::MAX_DIMENSION,
    vfs::{parse_ipc_path, Caps, Entry, EntryKind, LocalVfs, ReplaceMode, WriteFinish, WriteMode},
};
use image::{ImageBuffer, Rgb, Rgba};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

const MB: u64 = 1 << 20;

fn limits(max_mb: u64, allow_remote: bool) -> ThumbLimits {
    ThumbLimits {
        max_file_bytes: max_mb * MB,
        allow_remote,
        cache_limit_bytes: 64 * MB,
        network_mount: false,
    }
}
fn jpeg(path: &Path, w: u32, h: u32) {
    ImageBuffer::from_fn(w, h, |x, y| Rgb([(x % 256) as u8, (y % 256) as u8, 90u8]))
        .save(path)
        .unwrap();
}
fn png_alpha(path: &Path, w: u32, h: u32) {
    ImageBuffer::from_fn(w, h, |x, _| Rgba([200u8, 10, 10, (x % 256) as u8]))
        .save(path)
        .unwrap();
}
fn local(path: &Path) -> VPath {
    VPath::local(path).unwrap()
}
fn run(path: &Path, limits: &ThumbLimits, cache: &ThumbCache) -> ThumbResult {
    generate(
        &LocalVfs,
        &local(path),
        &path.to_string_lossy(),
        limits,
        cache,
        &JobHandle::silent(),
    )
}
fn cache_in(dir: &Path) -> ThumbCache {
    ThumbCache::new(dir.join("cache/thumbnails"))
}
fn status(r: &ThumbResult) -> ThumbStatus {
    r.status
}

/// A server location held in memory that counts every access.
struct Remote {
    data: Vec<u8>,
    claimed_size: u64,
    stats: AtomicUsize,
    opens: AtomicUsize,
    cancel_on_open: Option<JobHandle>,
    modified: Option<SystemTime>,
}
impl Remote {
    fn new(data: Vec<u8>) -> Arc<Self> {
        let claimed_size = data.len() as u64;
        Arc::new(Self {
            data,
            claimed_size,
            stats: AtomicUsize::new(0),
            opens: AtomicUsize::new(0),
            cancel_on_open: None,
            modified: Some(SystemTime::UNIX_EPOCH + Duration::from_secs(1000)),
        })
    }
}
impl Vfs for Arc<Remote> {
    fn list(&self, _: &VPath) -> Result<Vec<Entry>> {
        Err(Error::Unsupported("list"))
    }
    fn stat(&self, p: &VPath) -> Result<Entry> {
        self.stats.fetch_add(1, Ordering::SeqCst);
        Ok(Entry {
            name: p.path().file_name().unwrap().to_string_lossy().into_owned(),
            kind: EntryKind::File,
            size: self.claimed_size,
            modified: self.modified,
            mode: None,
            uid: None,
            gid: None,
            hidden: false,
            link_target: None,
            broken_link: false,
            target_kind: None,
            error: None,
        })
    }
    fn open_read(&self, _: &VPath) -> Result<Box<dyn Read + Send>> {
        self.opens.fetch_add(1, Ordering::SeqCst);
        if let Some(job) = &self.cancel_on_open {
            job.cancel();
        }
        Ok(Box::new(Cursor::new(self.data.clone())))
    }
    fn create_write(&self, _: &VPath, _: WriteMode) -> Result<Box<dyn WriteFinish>> {
        Err(Error::Unsupported("write"))
    }
    fn mkdir(&self, _: &VPath) -> Result<()> {
        Err(Error::Unsupported("mkdir"))
    }
    fn rename(&self, _: &VPath, _: &VPath, _: ReplaceMode) -> Result<()> {
        Err(Error::Unsupported("rename"))
    }
    fn read_link(&self, _: &VPath) -> Result<String> {
        Err(Error::Unsupported("link"))
    }
    fn create_symlink(&self, _: &str, _: &VPath) -> Result<()> {
        Err(Error::Unsupported("symlink"))
    }
    fn trash(&self, _: &VPath) -> Result<()> {
        Err(Error::Unsupported("trash"))
    }
    fn remove_permanent(&self, _: &VPath) -> Result<()> {
        Err(Error::Unsupported("remove"))
    }
    fn capabilities(&self) -> Caps {
        Caps {
            can_trash: false,
            can_rename_in_place: false,
        }
    }
}
fn sftp(name: &str) -> VPath {
    parse_ipc_path(&format!("sftp:c1!/pics/{name}")).unwrap()
}
fn small_jpeg_bytes() -> Vec<u8> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.jpg");
    jpeg(&path, 400, 300);
    fs::read(path).unwrap()
}
fn remote_run(
    remote: &Arc<Remote>,
    name: &str,
    limits: &ThumbLimits,
    cache: &ThumbCache,
    job: &JobHandle,
) -> ThumbResult {
    generate(
        remote,
        &sftp(name),
        &format!("sftp:c1!/pics/{name}"),
        limits,
        cache,
        job,
    )
}

#[test]
fn key_changes_with_place_path_mtime_size_and_is_stable() {
    let t = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    let base = ThumbCache::key("/a/b.jpg", Some(t), 100).unwrap();
    assert_eq!(
        Some(&base),
        ThumbCache::key("/a/b.jpg", Some(t), 100).as_ref()
    );
    assert_eq!(base.len(), 81);
    assert_ne!(
        Some(base.clone()),
        ThumbCache::key("/a/c.jpg", Some(t), 100)
    );
    assert_ne!(
        Some(base.clone()),
        ThumbCache::key("sftp:c1!/a/b.jpg", Some(t), 100)
    );
    assert_ne!(
        Some(base.clone()),
        ThumbCache::key("/a/b.jpg", Some(t), 101)
    );
    assert_ne!(
        Some(base),
        ThumbCache::key("/a/b.jpg", Some(t + Duration::from_nanos(1)), 100)
    );
    assert_eq!(ThumbCache::key("/a/b.jpg", None, 100), None);
}

#[test]
fn local_jpeg_gets_a_320_jpeg_and_the_second_call_comes_from_the_cache() {
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("big.jpg");
    jpeg(&src, 1000, 500);
    let cache = cache_in(d.path());
    let first = run(&src, &limits(256, false), &cache);
    assert_eq!(status(&first), ThumbStatus::Ok);
    assert_eq!(first.mime, Some("image/jpeg"));
    assert_eq!((first.width, first.height), (Some(320), Some(160)));
    let bytes = first.bytes.clone().unwrap();
    assert_eq!(&bytes[..2], [0xff, 0xd8]);
    assert_eq!(cache.info().files, 1);
    let second = run(&src, &limits(256, false), &cache);
    assert_eq!(second, first);
    assert_eq!(cache.info().files, 1);
}

#[test]
fn a_changed_file_gets_a_new_preview_and_small_images_are_not_enlarged() {
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("p.jpg");
    jpeg(&src, 100, 50);
    let cache = cache_in(d.path());
    let a = run(&src, &limits(256, false), &cache);
    assert_eq!((a.width, a.height), (Some(100), Some(50)));
    jpeg(&src, 200, 100);
    let b = run(&src, &limits(256, false), &cache);
    assert_eq!((b.width, b.height), (Some(200), Some(100)));
    assert_eq!(cache.info().files, 1);
}

#[test]
fn alpha_png_stays_png_and_opaque_png_becomes_jpeg() {
    let d = tempfile::tempdir().unwrap();
    let cache = cache_in(d.path());
    let alpha = d.path().join("a.png");
    png_alpha(&alpha, 640, 480);
    let r = run(&alpha, &limits(256, false), &cache);
    assert_eq!(r.mime, Some("image/png"));
    assert_eq!(&r.bytes.unwrap()[1..4], b"PNG");
    let opaque = d.path().join("o.png");
    ImageBuffer::from_fn(64, 64, |_, _| Rgb([1u8, 2, 3]))
        .save(&opaque)
        .unwrap();
    assert_eq!(
        run(&opaque, &limits(256, false), &cache).mime,
        Some("image/jpeg")
    );
}

#[test]
fn too_large_is_answered_without_reading_the_file() {
    let d = tempfile::tempdir().unwrap();
    let cache = cache_in(d.path());
    // 2 MB of garbage with a 1 MB limit: too_large, not unreadable (nothing was decoded).
    let big = d.path().join("big.jpg");
    fs::write(&big, vec![7u8; (2 * MB) as usize]).unwrap();
    let tight = ThumbLimits {
        max_file_bytes: MB,
        ..limits(256, false)
    };
    assert_eq!(status(&run(&big, &tight, &cache)), ThumbStatus::TooLarge);
    assert_eq!(cache.info().files, 0);
    // A server file above the limit is not even opened.
    let mut remote = Remote::new(small_jpeg_bytes());
    Arc::get_mut(&mut remote).unwrap().claimed_size = 2 * MB;
    let tight_remote = ThumbLimits {
        allow_remote: true,
        ..tight
    };
    let r = remote_run(
        &remote,
        "x.jpg",
        &tight_remote,
        &cache,
        &JobHandle::silent(),
    );
    assert_eq!(status(&r), ThumbStatus::TooLarge);
    assert_eq!(remote.opens.load(Ordering::SeqCst), 0);
}

#[test]
fn broken_and_unknown_files_are_unreadable_or_unsupported() {
    let d = tempfile::tempdir().unwrap();
    let cache = cache_in(d.path());
    let broken = d.path().join("broken.jpg");
    fs::write(&broken, b"this is not a jpeg").unwrap();
    assert_eq!(
        status(&run(&broken, &limits(256, false), &cache)),
        ThumbStatus::Unreadable
    );
    let truncated = d.path().join("cut.png");
    fs::write(&truncated, [0x89, b'P', b'N', b'G', 13, 10, 26, 10, 0, 0]).unwrap();
    assert_eq!(
        status(&run(&truncated, &limits(256, false), &cache)),
        ThumbStatus::Unreadable
    );
    for name in ["note.txt", "pic.heic", "clip.wmv", "noext"] {
        let p = d.path().join(name);
        fs::write(&p, b"x").unwrap();
        assert_eq!(
            status(&run(&p, &limits(256, false), &cache)),
            ThumbStatus::Unsupported,
            "{name}"
        );
    }
    let missing = d.path().join("gone.jpg");
    assert_eq!(
        status(&run(&missing, &limits(256, false), &cache)),
        ThumbStatus::Unreadable
    );
    let folder = d.path().join("dir.jpg");
    fs::create_dir(&folder).unwrap();
    assert_eq!(
        status(&run(&folder, &limits(256, false), &cache)),
        ThumbStatus::Unreadable
    );
    assert_eq!(cache.info().files, 0);
}

fn chunk(output: &mut Vec<u8>, name: &[u8; 4], data: &[u8]) {
    output.extend_from_slice(&(data.len() as u32).to_be_bytes());
    output.extend_from_slice(name);
    output.extend_from_slice(data);
    let mut crc = crc32fast::Hasher::new();
    crc.update(name);
    crc.update(data);
    output.extend_from_slice(&crc.finalize().to_be_bytes());
}

#[test]
fn a_decompression_bomb_is_unreadable() {
    let d = tempfile::tempdir().unwrap();
    let mut bomb = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut header = Vec::new();
    header.extend_from_slice(&(MAX_DIMENSION + 1).to_be_bytes());
    header.extend_from_slice(&1u32.to_be_bytes());
    header.extend_from_slice(&[8, 2, 0, 0, 0]);
    chunk(&mut bomb, b"IHDR", &header);
    chunk(&mut bomb, b"IDAT", &[]);
    chunk(&mut bomb, b"IEND", &[]);
    let path = d.path().join("bomb.png");
    fs::write(&path, bomb).unwrap();
    let cache = cache_in(d.path());
    assert_eq!(
        status(&run(&path, &limits(256, false), &cache)),
        ThumbStatus::Unreadable
    );
    // Many pixels within the per-axis limit but above the allocation budget.
    let mut wide = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut header = Vec::new();
    header.extend_from_slice(&16_000u32.to_be_bytes());
    header.extend_from_slice(&16_000u32.to_be_bytes());
    header.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(&mut wide, b"IHDR", &header);
    chunk(&mut wide, b"IDAT", &[]);
    chunk(&mut wide, b"IEND", &[]);
    let path = d.path().join("wide.png");
    fs::write(&path, wide).unwrap();
    assert_eq!(
        status(&run(&path, &limits(256, false), &cache)),
        ThumbStatus::Unreadable
    );
}

#[test]
fn remote_without_permission_answers_remote_off_without_any_access() {
    let d = tempfile::tempdir().unwrap();
    let cache = cache_in(d.path());
    let remote = Remote::new(small_jpeg_bytes());
    for name in ["a.jpg", "notes.txt"] {
        let r = remote_run(
            &remote,
            name,
            &limits(256, false),
            &cache,
            &JobHandle::silent(),
        );
        assert_eq!(status(&r), ThumbStatus::RemoteOff, "{name}");
    }
    assert_eq!(remote.stats.load(Ordering::SeqCst), 0);
    assert_eq!(remote.opens.load(Ordering::SeqCst), 0);
    assert!(!cache.dir().exists());
}

#[test]
fn remote_with_permission_loads_small_files_only() {
    let d = tempfile::tempdir().unwrap();
    let cache = cache_in(d.path());
    let remote = Remote::new(small_jpeg_bytes());
    let ok = remote_run(
        &remote,
        "a.jpg",
        &limits(256, true),
        &cache,
        &JobHandle::silent(),
    );
    assert_eq!(status(&ok), ThumbStatus::Ok);
    assert_eq!((ok.width, ok.height), (Some(320), Some(240)));
    assert_eq!(remote.opens.load(Ordering::SeqCst), 1);
    // Second time from the cache: still one download.
    remote_run(
        &remote,
        "a.jpg",
        &limits(256, true),
        &cache,
        &JobHandle::silent(),
    );
    assert_eq!(remote.opens.load(Ordering::SeqCst), 1);
    // The 5 MB limit applies even when the setting allows more.
    let mut big = Remote::new(small_jpeg_bytes());
    Arc::get_mut(&mut big).unwrap().claimed_size = REMOTE_MAX_BYTES + 1;
    let r = remote_run(
        &big,
        "b.jpg",
        &limits(1024, true),
        &cache,
        &JobHandle::silent(),
    );
    assert_eq!(status(&r), ThumbStatus::TooLarge);
    assert_eq!(big.opens.load(Ordering::SeqCst), 0);
    // Exactly 5 MB is allowed (it is then smaller than the data we claim: refused as changed).
    let mut edge = Remote::new(small_jpeg_bytes());
    Arc::get_mut(&mut edge).unwrap().claimed_size = REMOTE_MAX_BYTES;
    let r = remote_run(
        &edge,
        "c.jpg",
        &limits(1024, true),
        &cache,
        &JobHandle::silent(),
    );
    assert_eq!(status(&r), ThumbStatus::Unreadable);
    assert_eq!(edge.opens.load(Ordering::SeqCst), 1);
}

#[test]
fn cancellation_before_and_during_the_read() {
    let d = tempfile::tempdir().unwrap();
    let cache = cache_in(d.path());
    let src = d.path().join("a.jpg");
    jpeg(&src, 300, 200);
    let job = JobHandle::silent();
    job.cancel();
    let r = generate(
        &LocalVfs,
        &local(&src),
        "x",
        &limits(256, false),
        &cache,
        &job,
    );
    assert_eq!(status(&r), ThumbStatus::Cancelled);
    let job = JobHandle::silent();
    let mut remote = Remote::new(small_jpeg_bytes());
    Arc::get_mut(&mut remote).unwrap().cancel_on_open = Some(job.clone());
    let r = remote_run(&remote, "a.jpg", &limits(256, true), &cache, &job);
    assert_eq!(status(&r), ThumbStatus::Cancelled);
    assert_eq!(cache.info().files, 0);
}

#[test]
fn a_link_to_an_image_is_followed() {
    let d = tempfile::tempdir().unwrap();
    let src = d.path().join("real.jpg");
    jpeg(&src, 64, 64);
    let link = d.path().join("link.jpg");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&src, &link).unwrap();
    #[cfg(unix)]
    assert_eq!(
        status(&run(&link, &limits(256, false), &cache_in(d.path()))),
        ThumbStatus::Ok
    );
}

fn put(cache: &ThumbCache, name: &str, size: usize, age_secs: u64) -> String {
    let key = ThumbCache::key(name, Some(SystemTime::UNIX_EPOCH), size as u64).unwrap();
    cache.put(
        &key,
        &Rendered {
            mime: "image/jpeg",
            bytes: vec![1u8; size],
            width: 10,
            height: 10,
        },
        u64::MAX,
    );
    let file = fs::File::options()
        .write(true)
        .open(cache.file(&key).unwrap())
        .unwrap();
    file.set_modified(SystemTime::now() - Duration::from_secs(age_secs))
        .unwrap();
    key
}

#[test]
fn pruning_removes_the_least_recently_used_first_and_a_hit_counts_as_use() {
    let d = tempfile::tempdir().unwrap();
    let cache = cache_in(d.path());
    let oldest = put(&cache, "a", 1000, 400);
    let older = put(&cache, "b", 1000, 300);
    let newer = put(&cache, "c", 1000, 200);
    let newest = put(&cache, "d", 1000, 100);
    // Using the oldest one makes it the newest.
    assert!(cache.get(&oldest).is_some());
    let total = cache.info().bytes;
    assert_eq!(cache.info().files, 4);
    cache.prune(total - 1);
    assert!(
        cache.get(&older).is_none(),
        "least recently used goes first"
    );
    assert!(cache.get(&oldest).is_some());
    cache.prune(2 * (HEADER as u64 + 1000 + FILE_OVERHEAD));
    assert_eq!(cache.info().files, 2);
    assert!(cache.get(&newest).is_some());
    assert!(cache.get(&oldest).is_some());
    assert!(cache.get(&newer).is_none());
    cache.prune(0);
    assert_eq!(cache.info(), CacheInfo::default());
}

#[test]
fn writing_only_scans_when_the_size_exceeds_the_headroom() {
    let d = tempfile::tempdir().unwrap();
    let cache = cache_in(d.path());
    cache.begin(u64::MAX);
    let scans = Arc::new(AtomicUsize::new(0));
    let counted = scans.clone();
    HOOK.with(|h| {
        *h.borrow_mut() = Some(Box::new(move |stage| {
            if stage == "cache_scan" {
                counted.fetch_add(1, Ordering::Relaxed);
            }
        }))
    });
    let rendered = Rendered {
        mime: "image/jpeg",
        bytes: vec![0; 100],
        width: 4,
        height: 4,
    };
    let one = HEADER as u64 + 100 + FILE_OVERHEAD;
    let limit = 200 * one;
    for n in 0..210 {
        cache.put(
            &ThumbCache::key(&format!("f{n}"), Some(SystemTime::UNIX_EPOCH), 1).unwrap(),
            &rendered,
            limit,
        );
    }
    assert_eq!(scans.load(Ordering::Relaxed), 0);
    cache.put(
        &ThumbCache::key("overflow", Some(SystemTime::UNIX_EPOCH), 1).unwrap(),
        &rendered,
        limit,
    );
    assert_eq!(scans.load(Ordering::Relaxed), 1);
    HOOK.with(|h| *h.borrow_mut() = None);
    assert_eq!(
        cache.info(),
        CacheInfo {
            bytes: limit,
            files: 200
        }
    );
    assert_eq!(cache.total.load(Ordering::Relaxed), limit);
}

#[test]
fn accounting_includes_overhead_and_tracks_replacements_and_clear() {
    let d = tempfile::tempdir().unwrap();
    let cache = cache_in(d.path());
    put(&cache, "a", 100, 1);
    put(&cache, "a", 100, 1);
    put(&cache, "a", 200, 1);
    let one = HEADER as u64 + 200 + FILE_OVERHEAD;
    assert_eq!(
        cache.info(),
        CacheInfo {
            bytes: one,
            files: 1
        }
    );
    assert_eq!(cache.total.load(Ordering::Relaxed), one);
    cache.prune(one - 1);
    assert_eq!(cache.total.load(Ordering::Relaxed), 0);
    put(&cache, "b", 100, 1);
    cache.clear();
    assert_eq!(cache.total.load(Ordering::Relaxed), 0);
}

#[test]
fn pruning_scans_without_holding_the_writing_lock() {
    let d = tempfile::tempdir().unwrap();
    let cache = Arc::new(cache_in(d.path()));
    put(&cache, "a", 100, 1);
    let checked = cache.clone();
    HOOK.with(|h| {
        *h.borrow_mut() = Some(Box::new(move |stage| {
            if stage == "cache_scan" || stage == "cache_scanned" {
                assert!(checked.writing.try_lock().is_ok());
            }
        }))
    });
    cache.prune(0);
    HOOK.with(|h| *h.borrow_mut() = None);
    assert_eq!(cache.info().files, 0);
}

#[test]
fn clear_scans_under_the_writing_lock() {
    let d = tempfile::tempdir().unwrap();
    let cache = Arc::new(cache_in(d.path()));
    put(&cache, "a", 100, 1);
    let checked = cache.clone();
    HOOK.with(|h| {
        *h.borrow_mut() = Some(Box::new(move |stage| {
            if stage == "cache_scan" {
                assert!(checked.writing.try_lock().is_err());
            }
        }))
    });
    cache.clear();
    HOOK.with(|h| *h.borrow_mut() = None);
    assert_eq!(cache.info().files, 0);
}

#[test]
fn pruning_and_clearing_preserve_foreign_files() {
    let d = tempfile::tempdir().unwrap();
    let cache = cache_in(d.path());
    let key = put(&cache, "a", 100, 1);
    let source = cache.file(&key).unwrap().parent().unwrap().to_path_buf();
    let foreign = [
        cache.dir().join("notes.t"),
        cache.dir().join(format!("{}.t", "a".repeat(64))),
        source.join("notes.txt"),
    ];
    for path in &foreign {
        fs::write(path, b"keep").unwrap();
    }
    cache.prune(0);
    cache.clear();
    for path in &foreign {
        assert_eq!(fs::read(path).unwrap(), b"keep");
    }
    assert!(source.is_dir());
}

#[test]
fn the_first_job_prunes_once() {
    let d = tempfile::tempdir().unwrap();
    let cache = cache_in(d.path());
    for n in 0..5 {
        put(&cache, &format!("f{n}"), 500, 10 + n);
    }
    let cache = cache_in(d.path());
    cache.begin(0);
    assert_eq!(cache.info().files, 0);
    put(&cache, "again", 500, 1);
    cache.begin(0);
    assert_eq!(cache.info().files, 1, "only the first begin cleans up");
}

#[test]
fn damaged_cache_files_are_misses_and_removed_and_clear_empties_the_folder() {
    let d = tempfile::tempdir().unwrap();
    let cache = cache_in(d.path());
    let key = put(&cache, "a", 100, 1);
    let file = cache.file(&key).unwrap();
    fs::write(&file, b"junk").unwrap();
    assert!(cache.get(&key).is_none());
    assert!(!file.exists());
    put(&cache, "b", 100, 1);
    put(&cache, "c", 100, 1);
    fs::write(cache.dir().join(".tmp-1-1"), b"left over").unwrap();
    assert_eq!(cache.info().files, 2);
    cache.clear();
    assert_eq!(cache.info(), CacheInfo::default());
    assert_eq!(fs::read_dir(cache.dir()).unwrap().count(), 0);
}

#[test]
fn stale_temporary_files_are_pruned_but_fresh_ones_are_kept() {
    let d = tempfile::tempdir().unwrap();
    let cache = cache_in(d.path());
    put(&cache, "a", 100, 1);
    let stale = cache.dir().join(".tmp-9-1");
    let fresh = cache.dir().join(".tmp-9-2");
    fs::write(&stale, b"x").unwrap();
    fs::write(&fresh, b"x").unwrap();
    fs::File::options()
        .write(true)
        .open(&stale)
        .unwrap()
        .set_modified(SystemTime::now() - 2 * STALE_TMP)
        .unwrap();
    cache.prune(u64::MAX);
    assert!(!stale.exists());
    assert!(fresh.exists());
}

#[cfg(unix)]
#[test]
fn cache_files_and_folder_are_private() {
    use std::os::unix::fs::PermissionsExt;
    let d = tempfile::tempdir().unwrap();
    let cache = cache_in(d.path());
    let key = put(&cache, "a", 100, 1);
    let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(cache.dir()), 0o700);
    assert_eq!(mode(cache.file(&key).unwrap().parent().unwrap()), 0o700);
    assert_eq!(mode(&cache.file(&key).unwrap()), 0o600);
}

#[test]
fn keys_cannot_address_other_paths() {
    let d = tempfile::tempdir().unwrap();
    let outside = d.path().join("secret.t");
    fs::write(&outside, b"data").unwrap();
    let cache = cache_in(d.path());
    for key in [
        "../../secret",
        "../secret",
        "/etc/passwd",
        "",
        "ZZ",
        &"a".repeat(63),
        &"a".repeat(64),
        &format!("{}-{}", "a".repeat(16), "z".repeat(64)),
        &"../".repeat(30),
        &format!("{}/x", "a".repeat(62)),
    ] {
        assert!(cache.file(key).is_none(), "{key}");
        assert!(cache.get(key).is_none());
        cache.put(
            key,
            &Rendered {
                mime: "image/jpeg",
                bytes: vec![1],
                width: 1,
                height: 1,
            },
            u64::MAX,
        );
    }
    assert!(outside.exists());
    assert!(!cache.dir().exists());
    assert!(cache
        .file(&format!("{}-{}", "a".repeat(16), "a".repeat(64)))
        .unwrap()
        .starts_with(cache.dir()));
}

#[test]
fn results_serialize_the_way_the_ui_expects() {
    let none = serde_json::to_value(ThumbResult::status(ThumbStatus::TooLarge)).unwrap();
    assert_eq!(none, serde_json::json!({"status": "too_large"}));
    let ok = serde_json::to_value(ThumbResult {
        status: ThumbStatus::Ok,
        mime: Some("image/png"),
        bytes: Some(vec![1, 2]),
        width: Some(3),
        height: Some(4),
    })
    .unwrap();
    assert_eq!(
        ok,
        serde_json::json!({"status":"ok","mime":"image/png","bytes":[1,2],"width":3,"height":4})
    );
    for (s, text) in [
        (ThumbStatus::Unsupported, "unsupported"),
        (ThumbStatus::Unreadable, "unreadable"),
        (ThumbStatus::RemoteOff, "remote_off"),
        (ThumbStatus::Cancelled, "cancelled"),
    ] {
        assert_eq!(serde_json::to_value(s).unwrap(), text);
    }
}

/// Runs `f` while `hook` is called at every step of `generate` (test seam).
fn with_hook<T>(hook: impl Fn(&str) + 'static, f: impl FnOnce() -> T) -> T {
    HOOK.with(|h| *h.borrow_mut() = Some(Box::new(hook)));
    let out = f();
    HOOK.with(|h| *h.borrow_mut() = None);
    out
}

const TABLE_NFS: &str = "36 1 8:1 / / rw - ext4 /dev/sda1 rw\n\
40 36 0:40 / MNT rw - nfs4 server:/x rw\n";
fn table_for(mount: &Path) -> String {
    TABLE_NFS.replace("MNT", &mount.to_string_lossy())
}

// THUMB-001
#[test]
fn network_mounts_are_found_by_path_table_links_and_archives() {
    let d = tempfile::tempdir().unwrap();
    let mnt = d.path().join("net");
    let loc = d.path().join("disk");
    fs::create_dir_all(&mnt).unwrap();
    fs::create_dir_all(&loc).unwrap();
    let table = table_for(&mnt);
    assert!(is_network_location(&local(&mnt.join("a/b.jpg")), &table));
    assert!(!is_network_location(&local(&loc.join("b.jpg")), &table));
    // A mount point whose name only starts like another one is not inside it.
    assert!(!is_network_location(
        &local(&d.path().join("network/b.jpg")),
        &table
    ));
    #[cfg(unix)]
    {
        let link = loc.join("to-net");
        std::os::unix::fs::symlink(&mnt, &link).unwrap();
        assert!(is_network_location(&local(&link.join("b.jpg")), &table));
        let rel = loc.join("rel");
        std::os::unix::fs::symlink("../net/x.jpg", &rel).unwrap();
        assert!(is_network_location(&local(&rel), &table));
        let chain = loc.join("chain");
        std::os::unix::fs::symlink(&link, &chain).unwrap();
        assert!(is_network_location(&local(&chain), &table));
        let fine = loc.join("fine");
        std::os::unix::fs::symlink(loc.join("b.jpg"), &fine).unwrap();
        assert!(!is_network_location(&local(&fine), &table));
    }
    let on_net = VPath::archive(local(&mnt.join("pack.zip")), "/x.png").unwrap();
    assert!(is_network_location(&on_net, &table));
    let on_disk = VPath::archive(local(&loc.join("pack.zip")), "/x.png").unwrap();
    assert!(!is_network_location(&on_disk, &table));
    // FUSE bridges count, FUSE drivers for local disks do not.
    let fuse = |fs: &str| format!("1 0 0:1 / / rw - {fs} x rw\n");
    for (fs, network) in [
        ("fuse.sshfs", true),
        ("fuse.gvfsd-fuse", true),
        ("cifs", true),
        ("autofs", true),
        ("fuse.ntfs-3g", false),
        ("ext4", false),
    ] {
        assert_eq!(
            is_network_location(&local(Path::new("/a/b.jpg")), &fuse(fs)),
            network,
            "{fs}"
        );
    }
}

// THUMB-001
#[test]
fn a_local_path_on_a_network_mount_follows_the_remote_rules() {
    let d = tempfile::tempdir().unwrap();
    let cache = cache_in(d.path());
    let small = d.path().join("a.jpg");
    jpeg(&small, 64, 64);
    let mut net = limits(1024, false);
    net.network_mount = true;
    assert_eq!(status(&run(&small, &net, &cache)), ThumbStatus::RemoteOff);
    assert!(!cache.dir().exists());
    net.allow_remote = true;
    assert_eq!(status(&run(&small, &net, &cache)), ThumbStatus::Ok);
    let big = d.path().join("b.jpg");
    fs::write(&big, vec![0u8; REMOTE_MAX_BYTES as usize + 1]).unwrap();
    assert_eq!(status(&run(&big, &net, &cache)), ThumbStatus::TooLarge);
    // The same file on a local disk is only limited by the setting (then undecodable).
    assert_eq!(
        status(&run(&big, &limits(1024, false), &cache)),
        ThumbStatus::Unreadable
    );
}

// THUMB-002
#[cfg(unix)]
#[test]
fn the_opened_file_is_decoded_even_when_the_path_is_swapped_for_a_pipe() {
    let d = tempfile::tempdir().unwrap();
    let cache = cache_in(d.path());
    let src = d.path().join("a.jpg");
    jpeg(&src, 64, 48);
    let path = src.clone();
    let r = with_hook(
        move |stage| {
            if stage == "opened" {
                fs::remove_file(&path).unwrap();
                assert!(std::process::Command::new("mkfifo")
                    .arg(&path)
                    .status()
                    .unwrap()
                    .success());
            }
        },
        || run(&src, &limits(256, false), &cache),
    );
    assert_eq!(status(&r), ThumbStatus::Ok);
    assert_eq!((r.width, r.height), (Some(64), Some(48)));
}

// THUMB-002
#[test]
fn a_file_changed_while_it_is_read_is_not_cached() {
    let d = tempfile::tempdir().unwrap();
    let cache = cache_in(d.path());
    let src = d.path().join("a.jpg");
    jpeg(&src, 64, 48);
    let path = src.clone();
    let r = with_hook(
        move |stage| {
            if stage == "encoded" {
                let mut f = fs::OpenOptions::new().append(true).open(&path).unwrap();
                std::io::Write::write_all(&mut f, b"x").unwrap();
            }
        },
        || run(&src, &limits(256, false), &cache),
    );
    assert_ne!(status(&r), ThumbStatus::Ok);
    assert_eq!(cache.info().files, 0);
}

// THUMB-003
#[test]
fn a_file_without_modification_time_is_never_cached_or_served_from_the_cache() {
    let d = tempfile::tempdir().unwrap();
    let cache = cache_in(d.path());
    let mut remote = Remote::new(small_jpeg_bytes());
    Arc::get_mut(&mut remote).unwrap().modified = None;
    for round in 1..=2 {
        let r = remote_run(
            &remote,
            "a.jpg",
            &limits(256, true),
            &cache,
            &JobHandle::silent(),
        );
        assert_eq!(status(&r), ThumbStatus::Ok);
        assert_eq!(remote.opens.load(Ordering::SeqCst), round);
        assert_eq!(cache.info().files, 0);
    }
}

// THUMB-005
#[test]
fn cancelling_before_a_cache_hit_or_after_encoding_answers_cancelled() {
    let d = tempfile::tempdir().unwrap();
    let cache = cache_in(d.path());
    let src = d.path().join("a.jpg");
    jpeg(&src, 300, 200);
    let lim = limits(256, false);
    let run_with = |stage: &'static str, job: JobHandle| {
        let (src, cache, lim) = (&src, &cache, &lim);
        let hook_job = job.clone();
        with_hook(
            move |s| {
                if s == stage {
                    hook_job.cancel();
                }
            },
            || generate(&LocalVfs, &local(src), "x", lim, cache, &job),
        )
    };
    // After encoding, before the cache write.
    let r = run_with("encoded", JobHandle::silent());
    assert_eq!(status(&r), ThumbStatus::Cancelled);
    assert_eq!(cache.info().files, 0);
    // A cache hit that is cancelled meanwhile.
    assert_eq!(status(&run(&src, &lim, &cache)), ThumbStatus::Ok);
    assert_eq!(cache.info().files, 1);
    let r = run_with("looked_up", JobHandle::silent());
    assert_eq!(status(&r), ThumbStatus::Cancelled);
}

#[test]
fn old_cache_names_are_removed_even_below_the_size_limit() {
    let d = tempfile::tempdir().unwrap();
    let cache = cache_in(d.path());
    cache.ensure_dir().unwrap();
    let old = cache
        .dir()
        .join(format!("{}-{}.t", "b".repeat(16), "a".repeat(64)));
    fs::write(&old, b"old preview").unwrap();
    cache.prune(64 * MB);
    assert!(!old.exists());
}

#[test]
fn put_only_visits_its_source_among_twenty_thousand_sources() {
    let d = tempfile::tempdir().unwrap();
    let cache = cache_in(d.path());
    cache.ensure_dir().unwrap();
    for n in 0..20_000 {
        let source = cache.dir().join(format!("{n:016x}"));
        fs::create_dir(&source).unwrap();
        fs::write(source.join(format!("{}.t", "a".repeat(64))), b"preview").unwrap();
    }
    cache.begin(u64::MAX);
    CACHE_STATS.with(|n| n.set(0));
    let key = put(&cache, "fresh", 100, 0);
    assert!(CACHE_STATS.with(|n| n.get()) < 10);
    assert_eq!(
        cache
            .file(&key)
            .unwrap()
            .parent()
            .unwrap()
            .file_name()
            .unwrap()
            .len(),
        16
    );
}

#[cfg(unix)]
#[test]
fn cache_never_follows_unknown_directories_or_symlinks() {
    use std::os::unix::fs::symlink;
    let d = tempfile::tempdir().unwrap();
    let cache = cache_in(d.path());
    cache.ensure_dir().unwrap();
    let outside = d.path().join("outside");
    fs::create_dir(&outside).unwrap();
    let key = ThumbCache::key("linked", Some(SystemTime::UNIX_EPOCH), 1).unwrap();
    let file = outside.join(format!("{}.t", &key[17..]));
    fs::write(&file, b"untouched").unwrap();
    symlink(&outside, cache.dir().join(&key[..16])).unwrap();
    fs::create_dir(cache.dir().join("unknown")).unwrap();
    fs::write(cache.dir().join("unknown/keep.t"), b"keep").unwrap();
    assert!(cache.get(&key).is_none());
    cache.put(
        &key,
        &Rendered {
            mime: "image/jpeg",
            bytes: vec![1],
            width: 1,
            height: 1,
        },
        0,
    );
    cache.prune(0);
    cache.clear();
    assert_eq!(fs::read(file).unwrap(), b"untouched");
    assert!(cache.dir().join("unknown/keep.t").exists());
    assert_eq!(cache.info().files, 0);
}

#[test]
fn svg_preview_is_bounded_transparent_cached_and_remote_gated() {
    let d = tempfile::tempdir().unwrap();
    let cache = cache_in(d.path());
    let data = br#"<svg xmlns="http://www.w3.org/2000/svg" width="640" height="320"><rect width="640" height="320" fill="red" opacity="0.5"/></svg>"#;
    let path = d.path().join("preview.SVG");
    fs::write(&path, data).unwrap();
    let result = run(&path, &limits(256, false), &cache);
    assert_eq!(result.status, ThumbStatus::Ok);
    assert_eq!(
        (result.width, result.height, result.mime),
        (Some(320), Some(160), Some("image/png"))
    );
    let image = image::load_from_memory(result.bytes.as_ref().unwrap())
        .unwrap()
        .to_rgba8();
    assert_eq!(image.get_pixel(10, 10).0, [255, 0, 0, 128]);
    assert_eq!(cache.info().files, 1);
    assert_eq!(run(&path, &limits(256, false), &cache), result);
    let remote = Remote::new(data.to_vec());
    assert_eq!(
        remote_run(
            &remote,
            "preview.svg",
            &limits(256, false),
            &cache,
            &JobHandle::silent()
        )
        .status,
        ThumbStatus::RemoteOff
    );
    assert_eq!(remote.opens.load(Ordering::SeqCst), 0);
    assert_eq!(
        remote_run(
            &remote,
            "preview.svg",
            &limits(256, true),
            &cache,
            &JobHandle::silent()
        )
        .status,
        ThumbStatus::Ok
    );
    let job = JobHandle::silent();
    job.cancel();
    assert_eq!(
        remote_run(&remote, "cancel.svg", &limits(256, true), &cache, &job).status,
        ThumbStatus::Cancelled
    );
}

#[test]
fn svg_rejects_bombs_resources_entities_and_malformed_documents() {
    let d = tempfile::tempdir().unwrap();
    let cache = cache_in(d.path());
    let bodies = [
        "<g>".repeat(40) + &"</g>".repeat(40),
        "<rect/>".repeat(2100),
        "<image href='file:///etc/passwd'/>".into(),
        "<image href='https://example.invalid/a.png'/>".into(),
        "<image href='data:image/png;base64,AAAA'/>".into(),
        "<use href='#loop' id='loop'/>".into(),
        "<style>@import 'https://example.invalid/a.css';</style>".into(),
        "<rect style='fill:url(file:///etc/passwd)'/>".into(),
        "<script>alert(1)</script>".into(),
        "<filter id='huge'><feGaussianBlur stdDeviation='10000'/></filter>".into(),
        "<text>&#65;</text>".into(),
        "<rect onclick='alert(1)'/>".into(),
    ];
    let mut documents: Vec<String> = bodies
        .into_iter()
        .map(|body| {
            format!("<svg xmlns='http://www.w3.org/2000/svg' width='10' height='10'>{body}</svg>")
        })
        .collect();
    documents.extend([
        "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 1e30 1e30'/>".into(),
        "<!DOCTYPE svg [<!ENTITY x SYSTEM 'file:///etc/passwd'>]><svg xmlns='http://www.w3.org/2000/svg'>&x;</svg>".into(),
        "<svg".into(),
        " ".repeat(svg::MAX_DOCUMENT_BYTES as usize + 1),
        format!("<svg xmlns='http://www.w3.org/2000/svg'><path d='{}'/></svg>", "M0 0 ".repeat(7000)),
    ]);
    for (i, document) in documents.iter().enumerate() {
        let path = d.path().join(format!("bad{i}.svg"));
        fs::write(&path, document).unwrap();
        assert_eq!(
            run(&path, &limits(256, false), &cache).status,
            ThumbStatus::Unreadable,
            "document {i}"
        );
    }
    assert_eq!(cache.info().files, 0);
}

// A tiny uncompressed classic TIFF. Values exceeding four bytes live after the IFD.
#[allow(clippy::too_many_arguments)]
fn tiny_tiff(
    width: u32,
    height: u32,
    channels: u32,
    bits: u16,
    photometric: u32,
    sample_format: u16,
    payload: &[u8],
    tiled: bool,
) -> Vec<u8> {
    let tags = if tiled { 12u16 } else { 11u16 };
    let mut data = b"II\x2a\0\x08\0\0\0".to_vec();
    data.extend(tags.to_le_bytes());
    let mut extra = Vec::new();
    let extra_start = 8 + 2 + u32::from(tags) * 12 + 4;
    let mut entries = Vec::new();
    let mut shorts = |tag: u16, value: u16| {
        let values = vec![value; channels as usize];
        let bytes: Vec<_> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
        let offset = if bytes.len() <= 4 {
            let mut inline = [0; 4];
            inline[..bytes.len()].copy_from_slice(&bytes);
            u32::from_le_bytes(inline)
        } else {
            let offset = extra_start + extra.len() as u32;
            extra.extend(bytes);
            offset
        };
        (tag, 3u16, channels, offset)
    };
    entries.push(shorts(258, bits));
    entries.push(shorts(339, sample_format));
    let pixel_offset = extra_start + extra.len() as u32;
    entries.extend([
        (256, 4, 1, width),
        (257, 4, 1, height),
        (259, 3, 1, 1),
        (262, 3, 1, photometric),
        (277, 3, 1, channels),
        (284, 3, 1, 1),
        (if tiled { 324 } else { 273 }, 4, 1, pixel_offset),
        (if tiled { 322 } else { 278 }, 4, 1, height),
        (if tiled { 325 } else { 279 }, 4, 1, payload.len() as u32),
    ]);
    if tiled {
        entries.push((323, 4, 1, height));
    }
    entries.sort_by_key(|e| e.0);
    for (tag, kind, count, value) in entries {
        data.extend(tag.to_le_bytes());
        data.extend(kind.to_le_bytes());
        data.extend(count.to_le_bytes());
        data.extend(value.to_le_bytes());
    }
    data.extend(0u32.to_le_bytes());
    data.extend(extra);
    data.extend(payload);
    data
}

#[test]
fn tiff_first_page_16_bit_cmyk_and_float_are_safe() {
    let d = tempfile::tempdir().unwrap();
    let cache = cache_in(d.path());
    let fixtures = [
        tiny_tiff(1, 1, 1, 8, 1, 1, &[200], false),
        tiny_tiff(1, 1, 1, 16, 1, 1, &65535u16.to_le_bytes(), false),
        tiny_tiff(1, 1, 4, 8, 5, 1, &[0, 255, 255, 0], false),
        tiny_tiff(
            1,
            1,
            3,
            32,
            2,
            3,
            &[1.0f32, 0.0, 0.0]
                .into_iter()
                .flat_map(f32::to_le_bytes)
                .collect::<Vec<_>>(),
            false,
        ),
    ];
    for (i, mut data) in fixtures.into_iter().enumerate() {
        // A second (broken) page is deliberately not traversed.
        let next_ifd = 8 + 2 + 11 * 12;
        data[next_ifd..next_ifd + 4].copy_from_slice(&u32::MAX.to_le_bytes());
        let path = d.path().join(format!("small{i}.TIF"));
        fs::write(&path, data).unwrap();
        let result = run(&path, &limits(256, false), &cache);
        assert_eq!(result.status, ThumbStatus::Ok, "fixture {i}");
        assert_eq!((result.width, result.height), (Some(1), Some(1)));
    }
}

#[test]
fn tiff_rejects_dimensions_strips_tiles_and_truncated_data() {
    let d = tempfile::tempdir().unwrap();
    let cache = cache_in(d.path());
    let mut strip = tiny_tiff(1, 1, 1, 8, 1, 1, &[0], false);
    // StripByteCounts is greater than the decoder's intermediate-buffer limit.
    for entry in strip[10..142].as_chunks_mut::<12>().0 {
        if u16::from_le_bytes(entry[..2].try_into().unwrap()) == 279 {
            entry[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
        }
    }
    for (i, data) in [
        b"bad tiff".to_vec(),
        tiny_tiff(u32::MAX, u32::MAX, 1, 8, 1, 1, &[], false),
        tiny_tiff(16384, 16384, 3, 16, 2, 1, &[], false),
        tiny_tiff(1, 1, 1, 8, 1, 1, &[], false),
        tiny_tiff(1, u32::MAX, 1, 8, 1, 1, &[], true),
        strip,
    ]
    .into_iter()
    .enumerate()
    {
        let path = d.path().join(format!("bad{i}.tiff"));
        fs::write(&path, data).unwrap();
        assert_eq!(
            run(&path, &limits(256, false), &cache).status,
            ThumbStatus::Unreadable,
            "fixture {i}"
        );
    }
    assert_eq!(cache.info().files, 0);
}

#[test]
fn tiff_multipage_uses_first_page_and_tile_buffers_are_bounded() {
    let d = tempfile::tempdir().unwrap();
    let cache = cache_in(d.path());
    let mut first = tiny_tiff(1, 1, 1, 8, 1, 1, &[200], false);
    let mut second = tiny_tiff(1, 1, 1, 8, 1, 1, &[50], false);
    let next = first.len() as u32;
    first[142..146].copy_from_slice(&next.to_le_bytes());
    for entry in second[10..142].as_chunks_mut::<12>().0 {
        if u16::from_le_bytes(entry[..2].try_into().unwrap()) == 273 {
            let offset = u32::from_le_bytes(entry[8..12].try_into().unwrap()) + next - 8;
            entry[8..12].copy_from_slice(&offset.to_le_bytes());
        }
    }
    first.extend_from_slice(&second[8..]);
    let path = d.path().join("pages.tiff");
    fs::write(&path, first).unwrap();
    let result = run(&path, &limits(256, false), &cache);
    assert_eq!(result.status, ThumbStatus::Ok);
    let preview = image::load_from_memory(result.bytes.as_ref().unwrap())
        .unwrap()
        .to_rgb8();
    assert!(preview.get_pixel(0, 0).0[0] > 190);
    let mut tile = tiny_tiff(16, 16, 1, 8, 1, 1, &[90; 256], true);
    let path = d.path().join("tile.tif");
    fs::write(&path, &tile).unwrap();
    assert_eq!(
        run(&path, &limits(256, false), &cache).status,
        ThumbStatus::Ok
    );
    // Small image dimensions, but a maliciously large tile width.
    for entry in tile[10..154].as_chunks_mut::<12>().0 {
        if u16::from_le_bytes(entry[..2].try_into().unwrap()) == 322 {
            entry[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
        }
    }
    let path = d.path().join("tile-bomb.tif");
    fs::write(&path, tile).unwrap();
    assert_eq!(
        run(&path, &limits(256, false), &cache).status,
        ThumbStatus::Unreadable
    );
}

#[test]
fn svg_review_fixtures_are_rejected_before_rendering() {
    let dir = tempfile::tempdir().unwrap();
    let cache = cache_in(dir.path());
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/thumbs/fixtures/svg");
    for entry in fs::read_dir(fixtures).unwrap() {
        let source = entry.unwrap().path();
        let path = dir.path().join(source.file_name().unwrap());
        fs::copy(&source, &path).unwrap();
        let start = std::time::Instant::now();
        let result = run(&path, &limits(256, false), &cache);
        assert_eq!(
            result.status,
            if source.file_name().unwrap() == "ok.svg" {
                ThumbStatus::Ok
            } else {
                ThumbStatus::Unreadable
            },
            "{}",
            source.display()
        );
        assert!(
            start.elapsed() < Duration::from_secs(1),
            "{}",
            source.display()
        );
    }
}

#[test]
fn svg_allowlist_budgets_and_vector_upscaling() {
    let dir = tempfile::tempdir().unwrap();
    let cache = cache_in(dir.path());
    for (i, attr) in [
        "filter='blur(5000)'",
        "mask='none'",
        "clip-path='none'",
        "marker-start='none'",
        "style='fill:red'",
        "class='a'",
        "unknown='a'",
        "xmlns:foreign='urn:foreign'",
        "xml:lang='en'",
        "stroke-dasharray='0 1'",
        "stroke-dasharray='.00001'",
    ]
    .iter()
    .enumerate()
    {
        let path = dir.path().join(format!("attr{i}.svg"));
        fs::write(&path, format!("<svg xmlns='http://www.w3.org/2000/svg' width='10' height='5'><path d='M0 0L10 5' stroke='red' {attr}/></svg>")).unwrap();
        assert_eq!(
            run(&path, &limits(256, false), &cache).status,
            ThumbStatus::Unreadable,
            "{attr}"
        );
    }
    let path = dir.path().join("small.svg");
    fs::write(&path, "<svg xmlns='http://www.w3.org/2000/svg' width='10' height='5'><path d='M0 0L10 5' stroke='red' stroke-dasharray='1 2'/></svg>").unwrap();
    let result = run(&path, &limits(256, false), &cache);
    assert_eq!(result.status, ThumbStatus::Ok);
    assert_eq!((result.width, result.height), (Some(320), Some(160)));
}

#[test]
fn svg_expired_revision_is_not_rendered_again_but_changed_revision_is() {
    let dir = tempfile::tempdir().unwrap();
    let cache = cache_in(dir.path());
    let path = dir.path().join("late.svg");
    let data = "<svg xmlns='http://www.w3.org/2000/svg' width='10' height='5'><rect width='10' height='5'/></svg>";
    fs::write(&path, data).unwrap();
    let job = JobHandle::silent();
    let deadline = SvgDeadline::default();
    let result = generate_with_store(
        &LocalVfs,
        &local(&path),
        &path.to_string_lossy(),
        &limits(256, false),
        &cache,
        &job,
        Some(&deadline),
        &mut |_, _| {},
    );
    assert_eq!(result.status, ThumbStatus::Ok);
    deadline.expire(&cache);
    job.cancel(); // The service deadline discards the pending store.
    assert_eq!(
        run(&path, &limits(256, false), &cache).status,
        ThumbStatus::Unreadable
    );
    cache.clear();
    assert_eq!(
        run(&path, &limits(256, false), &cache).status,
        ThumbStatus::Unreadable
    );
    fs::write(&path, format!("{data} ")).unwrap();
    assert_eq!(
        run(&path, &limits(256, false), &cache).status,
        ThumbStatus::Ok
    );
}

#[test]
fn svg_without_timestamp_retries_success_but_remembers_expiry() {
    let dir = tempfile::tempdir().unwrap();
    let cache = cache_in(dir.path());
    let mut remote =
        Remote::new(b"<svg xmlns='http://www.w3.org/2000/svg' width='10' height='5'/>".to_vec());
    Arc::get_mut(&mut remote).unwrap().modified = None;
    for _ in 0..2 {
        assert_eq!(
            remote_run(
                &remote,
                "no-time.svg",
                &limits(256, true),
                &cache,
                &JobHandle::silent()
            )
            .status,
            ThumbStatus::Ok
        );
    }
    let job = JobHandle::silent();
    let deadline = SvgDeadline::default();
    assert_eq!(
        generate_with_store(
            &remote,
            &sftp("no-time.svg"),
            "sftp:c1!/pics/no-time.svg",
            &limits(256, true),
            &cache,
            &job,
            Some(&deadline),
            &mut |_, _| {},
        )
        .status,
        ThumbStatus::Ok
    );
    deadline.expire(&cache);
    job.cancel();
    assert_eq!(
        remote_run(
            &remote,
            "no-time.svg",
            &limits(256, true),
            &cache,
            &JobHandle::silent()
        )
        .status,
        ThumbStatus::Unreadable
    );
    assert_eq!(remote.opens.load(Ordering::SeqCst), 3);
    assert_eq!(cache.info().files, 0);
}

fn raw_jpeg(w: u32, h: u32) -> Vec<u8> {
    let mut b = Vec::new();
    let pixels = ImageBuffer::from_pixel(w, h, Rgb([120u8, 40, 20]));
    JpegEncoder::new(&mut b).encode_image(&pixels).unwrap();
    b
}

fn raw_tiff(magic: u16, jpg: &[u8], orientation: u16, be: bool) -> Vec<u8> {
    let u16b = |v: u16| if be { v.to_be_bytes() } else { v.to_le_bytes() };
    let u32b = |v: u32| if be { v.to_be_bytes() } else { v.to_le_bytes() };
    let mut b = if be { b"MM".to_vec() } else { b"II".to_vec() };
    b.extend(u16b(magic));
    b.extend(u32b(8));
    b.extend(u16b(3));
    for (tag, typ, val) in [
        (0x112u16, 3u16, u32::from(orientation)),
        (0x201, 4, 50),
        (0x202, 4, jpg.len() as u32),
    ] {
        b.extend(u16b(tag));
        b.extend(u16b(typ));
        b.extend(u32b(1));
        if typ == 3 {
            b.extend(u16b(val as u16));
            b.extend([0, 0]);
        } else {
            b.extend(u32b(val));
        }
    }
    b.extend(u32b(0));
    b.extend(jpg);
    b
}
fn raw_box(tag: &[u8; 4], bytes: &[u8]) -> Vec<u8> {
    let mut b = ((bytes.len() + 8) as u32).to_be_bytes().to_vec();
    b.extend(tag);
    b.extend(bytes);
    b
}
fn raw_cr3(jpg: &[u8]) -> Vec<u8> {
    let mut b = raw_box(b"ftyp", b"crx \0\0\0\0crx ");
    let mut p = vec![0; 12];
    p.extend((jpg.len() as u32).to_be_bytes());
    p.extend(jpg);
    let mut uuid = vec![
        0xea, 0xf4, 0x2b, 0x5e, 0x1c, 0x98, 0x4b, 0x88, 0xb9, 0xfb, 0xb7, 0xdc, 0x40, 0x6e, 0x4d,
        0x16, 0, 0, 0, 0, 0, 0, 0, 1,
    ];
    uuid.extend(raw_box(b"PRVW", &p));
    b.extend(raw_box(b"uuid", &uuid));
    b
}
fn raw_fixture(ext: &str, jpg: &[u8]) -> Vec<u8> {
    match ext {
        "cr3" => raw_cr3(jpg),
        "raf" => {
            let mut b = vec![0; 92];
            b[..16].copy_from_slice(b"FUJIFILMCCD-RAW ");
            b[84..88].copy_from_slice(&92u32.to_be_bytes());
            b[88..92].copy_from_slice(&(jpg.len() as u32).to_be_bytes());
            b.extend(jpg);
            b
        }
        _ => raw_tiff(
            match ext {
                "orf" => 0x4f52,
                "rw2" => 85,
                _ => 42,
            },
            jpg,
            6,
            ext == "nef",
        ),
    }
}
const RAW_EXTS: [&str; 9] = [
    "cr2", "cr3", "nef", "arw", "dng", "orf", "rw2", "raf", "pef",
];

#[test]
fn raw_formats_use_only_embedded_jpegs_and_obey_all_limits() {
    let d = tempfile::tempdir().unwrap();
    let cache = cache_in(d.path());
    for ext in RAW_EXTS {
        let path = d.path().join(format!("photo.{ext}"));
        let good = raw_fixture(ext, &raw_jpeg(40, 20));
        assert!(good.len() < 50_000);
        fs::write(&path, &good).unwrap();
        let r = run(&path, &limits(256, false), &cache);
        assert_eq!(r.status, ThumbStatus::Ok, "{ext}");
        assert_eq!(
            (r.width, r.height),
            if matches!(ext, "raf" | "cr3") {
                (Some(40), Some(20))
            } else {
                (Some(20), Some(40))
            },
            "{ext}"
        );
        assert_eq!(run(&path, &limits(256, false), &cache), r);
        cache.clear();
        fs::write(&path, b"broken").unwrap();
        assert_eq!(
            run(&path, &limits(256, false), &cache).status,
            ThumbStatus::Unreadable,
            "{ext}"
        );
        fs::write(&path, raw_fixture(ext, b"no preview")).unwrap();
        assert_eq!(
            run(&path, &limits(256, false), &cache).status,
            ThumbStatus::Unreadable,
            "{ext}"
        );
        // A genuine JPEG with a forged SOF dimension exceeds the decoder's axis limit.
        let mut bomb = raw_jpeg(40, 20);
        let sof = bomb.windows(2).position(|v| v == [0xff, 0xc0]).unwrap();
        bomb[sof + 5..sof + 7].copy_from_slice(&20_000u16.to_be_bytes());
        fs::write(&path, raw_fixture(ext, &bomb)).unwrap();
        assert_eq!(
            run(&path, &limits(256, false), &cache).status,
            ThumbStatus::Unreadable,
            "{ext}"
        );
        let remote = Remote::new(good);
        let name = format!("photo.{ext}");
        assert_eq!(
            remote_run(
                &remote,
                &name,
                &limits(256, false),
                &cache,
                &JobHandle::silent()
            )
            .status,
            ThumbStatus::RemoteOff
        );
        assert_eq!(remote.opens.load(Ordering::SeqCst), 0);
        assert_eq!(
            remote_run(
                &remote,
                &name,
                &limits(256, true),
                &cache,
                &JobHandle::silent()
            )
            .status,
            ThumbStatus::Ok
        );
        cache.clear();
        let mut oversized = Remote::new(Vec::new());
        Arc::get_mut(&mut oversized).unwrap().claimed_size = REMOTE_MAX_BYTES + 1;
        assert_eq!(
            remote_run(
                &oversized,
                &name,
                &limits(256, true),
                &cache,
                &JobHandle::silent()
            )
            .status,
            ThumbStatus::TooLarge
        );
        assert_eq!(oversized.opens.load(Ordering::SeqCst), 0);
        let job = JobHandle::silent();
        let mut cancelled = Remote::new(raw_fixture(ext, &raw_jpeg(2, 1)));
        Arc::get_mut(&mut cancelled).unwrap().cancel_on_open = Some(job.clone());
        assert_eq!(
            remote_run(&cancelled, &name, &limits(256, true), &cache, &job).status,
            ThumbStatus::Cancelled
        );
    }
}

#[test]
fn raw_tiff_rejects_cycles_bad_offsets_and_excessive_ifds() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("bad.dng");
    let cache = cache_in(d.path());
    let good = raw_tiff(42, &raw_jpeg(4, 2), 1, false);
    for (at, data) in [
        (4, u32::MAX.to_le_bytes().to_vec()),
        (30, u32::MAX.to_le_bytes().to_vec()),
        (8, 513u16.to_le_bytes().to_vec()),
        (42, u32::MAX.to_le_bytes().to_vec()),
    ] {
        let mut b = good.clone();
        b[at..at + data.len()].copy_from_slice(&data);
        fs::write(&path, b).unwrap();
        assert_eq!(
            run(&path, &limits(256, false), &cache).status,
            ThumbStatus::Unreadable,
            "offset {at}"
        );
    }
    for n in 0..good.len() {
        fs::write(&path, &good[..n]).unwrap();
        assert_eq!(
            run(&path, &limits(256, false), &cache).status,
            ThumbStatus::Unreadable,
            "truncated at {n}"
        );
    }
}

#[test]
fn raw_selects_largest_pixel_area_not_compressed_length() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("many.dng");
    let cache = cache_in(d.path());
    let mut small = raw_jpeg(4, 2);
    small.extend([0; 1000]);
    let large = raw_jpeg(40, 20);
    let mut b = raw_tiff(42, &small, 1, false);
    let next = b.len() as u32;
    b[46..50].copy_from_slice(&next.to_le_bytes());
    let mut second = raw_tiff(42, &large, 8, false).split_off(8);
    second[22..26].copy_from_slice(&(next + 42).to_le_bytes());
    b.extend(second);
    fs::write(&path, b).unwrap();
    let r = run(&path, &limits(256, false), &cache);
    assert_eq!(r.status, ThumbStatus::Ok);
    assert_eq!((r.width, r.height), (Some(20), Some(40)));
}

#[test]
fn raw_cr3_rejects_bad_box_lengths_and_deep_nesting() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("bad.cr3");
    let cache = cache_in(d.path());
    let mut cases = Vec::new();
    let good = raw_cr3(&raw_jpeg(4, 2));
    for n in [1u32, 7, u32::MAX] {
        let mut b = good.clone();
        b[20..24].copy_from_slice(&n.to_be_bytes());
        cases.push(b);
    }
    let mut deep = Vec::new();
    for _ in 0..14 {
        deep = raw_box(b"moov", &deep);
    }
    let mut b = raw_box(b"ftyp", b"crx \0\0\0\0crx ");
    b.extend(deep);
    cases.push(b);
    for b in cases {
        fs::write(&path, b).unwrap();
        assert_eq!(
            run(&path, &limits(256, false), &cache).status,
            ThumbStatus::Unreadable
        );
    }
}

fn raw_ifd(entries: &[(u16, u16, u32, u32)]) -> Vec<u8> {
    let mut b = (entries.len() as u16).to_le_bytes().to_vec();
    for (tag, typ, count, value) in entries {
        b.extend(tag.to_le_bytes());
        b.extend(typ.to_le_bytes());
        b.extend(count.to_le_bytes());
        b.extend(value.to_le_bytes());
    }
    b.extend(0u32.to_le_bytes());
    b
}

#[test]
fn raw_vendor_preview_layouts_are_supported() {
    let d = tempfile::tempdir().unwrap();
    let cache = cache_in(d.path());
    let jpg = raw_jpeg(40, 20);
    let len = jpg.len() as u32;
    // RW2 JpgFromRaw: one byte array, rather than a JPEGInterchangeFormat pair.
    let mut rw2 = b"IIU\0\x08\0\0\0".to_vec();
    rw2.extend(raw_ifd(&[(0x2e, 7, len, 26)]));
    rw2.extend(&jpg);
    // DNG SubIFD, one JPEG strip. Raw/sensor strips are deliberately never decoded.
    let mut dng = b"II\x2a\0\x08\0\0\0".to_vec();
    dng.extend(raw_ifd(&[(0x14a, 4, 1, 26)]));
    dng.extend(raw_ifd(&[
        (0x103, 3, 1, 7),
        (0x106, 3, 1, 6),
        (0x111, 4, 1, 80),
        (0x117, 4, 1, len),
    ]));
    dng.extend(&jpg);
    // MakerNote entry at absolute 26. Olympus offsets are relative to the maker note.
    let mut olympus = b"OLYMPUS\0II\x03\0".to_vec();
    olympus.extend(raw_ifd(&[(0x2020, 4, 1, 30)]));
    olympus.extend(raw_ifd(&[(0x101, 4, 1, 60), (0x102, 4, 1, len)]));
    olympus.extend(&jpg);
    // Pentax AOC preview offsets are relative to the original TIFF.
    let mut pentax = b"AOC\0II".to_vec();
    pentax.extend(raw_ifd(&[(3, 4, 1, len), (4, 4, 1, 62)]));
    pentax.extend(&jpg);
    // Nikon type 3: nested TIFF, then PreviewIFD tag 0x11.
    let mut nikon = b"Nikon\0\x02\x10\0\0II\x2a\0\x08\0\0\0".to_vec();
    nikon.extend(raw_ifd(&[(0x11, 4, 1, 26)]));
    nikon.extend(raw_ifd(&[(0x201, 4, 1, 56), (0x202, 4, 1, len)]));
    nikon.extend(&jpg);
    let mut cases = vec![("rw2", rw2), ("dng", dng)];
    for (ext, magic, maker) in [
        ("orf", 0x4f52u16, olympus),
        ("pef", 42, pentax),
        ("nef", 42, nikon),
    ] {
        let mut b = b"II".to_vec();
        b.extend(magic.to_le_bytes());
        b.extend(8u32.to_le_bytes());
        b.extend(raw_ifd(&[(0x927c, 7, maker.len() as u32, 26)]));
        b.extend(maker);
        cases.push((ext, b));
    }
    for (ext, b) in cases {
        let path = d.path().join(format!("vendor.{ext}"));
        fs::write(&path, &b).unwrap();
        let r = run(&path, &limits(256, false), &cache);
        assert_eq!(r.status, ThumbStatus::Ok, "{ext}");
        assert_eq!((r.width, r.height), (Some(40), Some(20)));
        let detected = crate::lister::detect_kind(&b[..b.len().min(64)], &format!("vendor.{ext}"));
        assert_eq!(detected.mime, "image/x-camera-raw");
    }
}

#[test]
fn raw_cr3_chooses_full_jpeg_track_and_applies_cmt_orientation() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("track.cr3");
    let cache = cache_in(d.path());
    let jpg = raw_jpeg(80, 40);
    let track = |offset: u64| {
        let mut entry = raw_box(b"CRAW", &[0; 82]);
        entry[86..90].copy_from_slice(&[0, 3, 0, 0]);
        let mut stsd = vec![0, 0, 0, 0, 0, 0, 0, 1];
        stsd.extend(entry);
        let mut stsz = vec![0; 4];
        stsz.extend((jpg.len() as u32).to_be_bytes());
        stsz.extend(1u32.to_be_bytes());
        let mut co64 = vec![0, 0, 0, 0, 0, 0, 0, 1];
        co64.extend(offset.to_be_bytes());
        let mut stbl = raw_box(b"stsd", &stsd);
        stbl.extend(raw_box(b"stsz", &stsz));
        stbl.extend(raw_box(b"co64", &co64));
        raw_box(
            b"trak",
            &raw_box(b"mdia", &raw_box(b"minf", &raw_box(b"stbl", &stbl))),
        )
    };
    let mut b = raw_cr3(&raw_jpeg(4, 2));
    let mut meta = b"II\x2a\0\x08\0\0\0".to_vec();
    meta.extend(raw_ifd(&[(0x112, 3, 1, 6)]));
    let mut uuid = vec![
        0x85, 0xc0, 0xb6, 0x87, 0x82, 0x0f, 0x11, 0xe0, 0x81, 0x11, 0xf4, 0xce, 0x46, 0x2b, 0x6a,
        0x48,
    ];
    uuid.extend(raw_box(b"CMT1", &meta));
    let metadata = raw_box(b"uuid", &uuid);
    let offset = (b.len() + 8 + metadata.len() + track(0).len() + 8) as u64;
    let mut moov = metadata;
    moov.extend(track(offset));
    b.extend(raw_box(b"moov", &moov));
    b.extend(raw_box(b"mdat", &jpg));
    fs::write(&path, &b).unwrap();
    let r = run(&path, &limits(256, false), &cache);
    assert_eq!(r.status, ThumbStatus::Ok);
    assert_eq!((r.width, r.height), (Some(40), Some(80)));
    assert_eq!(
        crate::lister::detect_kind(&b[..32], "track.cr3").mime,
        "image/x-camera-raw"
    );
}

#[test]
fn raw_orientation_is_applied_exactly_once_and_jpeg_exif_is_the_fallback() {
    let d = tempfile::tempdir().unwrap();
    let cache = cache_in(d.path());
    let mut jpeg = raw_jpeg(40, 20);
    let mut exif = b"Exif\0\0II\x2a\0\x08\0\0\0".to_vec();
    exif.extend(raw_ifd(&[(0x112, 3, 1, 6)]));
    let mut segment = vec![0xff, 0xe1];
    segment.extend(((exif.len() + 2) as u16).to_be_bytes());
    segment.extend(exif);
    jpeg.splice(2..2, segment);
    for ext in RAW_EXTS {
        let path = d.path().join(format!("oriented.{ext}"));
        fs::write(&path, raw_fixture(ext, &jpeg)).unwrap();
        let r = run(&path, &limits(256, false), &cache);
        assert_eq!(r.status, ThumbStatus::Ok);
        assert_eq!((r.width, r.height), (Some(20), Some(40)));
    }
    for value in 1..=8 {
        let path = d.path().join(format!("o{value}.dng"));
        fs::write(&path, raw_tiff(42, &jpeg, value, false)).unwrap();
        let mut expected = image::load_from_memory_with_format(&jpeg, ImageFormat::Jpeg).unwrap();
        expected.apply_orientation(image::metadata::Orientation::from_exif(value as u8).unwrap());
        assert_eq!(
            run(&path, &limits(256, false), &cache),
            ThumbResult::ready(encode(&expected).unwrap())
        );
    }
}

#[test]
fn heic_and_heif_remain_unsupported_without_file_access() {
    let d = tempfile::tempdir().unwrap();
    let cache = cache_in(d.path());
    for ext in ["heic", "heif"] {
        let remote = Remote::new(Vec::new());
        assert_eq!(
            remote_run(
                &remote,
                &format!("a.{ext}"),
                &limits(256, true),
                &cache,
                &JobHandle::silent()
            )
            .status,
            ThumbStatus::Unsupported
        );
        assert_eq!(remote.stats.load(Ordering::SeqCst), 0);
        assert_eq!(remote.opens.load(Ordering::SeqCst), 0);
    }
}

#[test]
fn raw_sensor_jpeg_is_never_used_as_a_preview() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("sensor.dng");
    let cache = cache_in(d.path());
    let jpeg = raw_jpeg(40, 20);
    let mut b = b"II\x2a\0\x08\0\0\0".to_vec();
    b.extend(raw_ifd(&[
        (0x103, 3, 1, 7),
        (0x106, 3, 1, 32803),
        (0x111, 4, 1, 62),
        (0x117, 4, 1, jpeg.len() as u32),
    ]));
    b.extend(&jpeg);
    fs::write(&path, b).unwrap();
    assert_eq!(
        run(&path, &limits(256, false), &cache).status,
        ThumbStatus::Unreadable
    );
    let mut lossless = jpeg;
    let sof = lossless.windows(2).position(|v| v == [0xff, 0xc0]).unwrap();
    lossless[sof + 1] = 0xc3;
    fs::write(&path, raw_tiff(42, &lossless, 1, false)).unwrap();
    assert_eq!(
        run(&path, &limits(256, false), &cache).status,
        ThumbStatus::Unreadable
    );
}

#[test]
fn raw_cr2_preview_strip_without_photometric_is_used() {
    let jpg = raw_jpeg(40, 20);
    let mut b = b"II\x2a\0\x08\0\0\0".to_vec();
    b.extend(raw_ifd(&[
        (0x103, 3, 1, 6),
        (0x111, 4, 1, 50),
        (0x117, 4, 1, jpg.len() as u32),
    ]));
    b.extend(&jpg);
    let image = raw::decode(Cursor::new(&b), b.len() as u64, &JobHandle::silent())
        .unwrap_or_else(|_| panic!("strip preview without photometric"));
    assert_eq!((image.width(), image.height()), (40, 20));
}

#[test]
fn raw_keeps_previews_across_broken_optional_tiff_branches() {
    let jpg = raw_jpeg(40, 20);
    // Each optional entry precedes the valid JPEG entries, including malformed
    // pointer arrays and maker notes whose byte order cannot be interpreted.
    for (entry, extra) in [
        ((0x14a, 4, 1, u32::MAX), vec![]),
        ((0x14a, 4, 1, 8), vec![]),
        ((0x14a, 4, 65, u32::MAX), vec![]),
        ((0x14a, 4, 2, u32::MAX), vec![]),
        ((0x14a, 4, 1, 50), 513u16.to_le_bytes().to_vec()),
        ((0x927c, 7, 12, 50), b"AOC\0XX000000".to_vec()),
        ((0x927c, 7, 12, u32::MAX), vec![]),
        ((0x2e, 7, (64 << 20) + 1, 50), vec![]),
    ] {
        let mut b = b"II\x2a\0\x08\0\0\0".to_vec();
        b.extend(raw_ifd(&[
            entry,
            (0x201, 4, 1, 50 + extra.len() as u32),
            (0x202, 4, 1, jpg.len() as u32),
        ]));
        b.extend(extra);
        b.extend(&jpg);
        let image = raw::decode(Cursor::new(&b), b.len() as u64, &JobHandle::silent())
            .unwrap_or_else(|_| panic!("optional entry {entry:?}"));
        assert_eq!((image.width(), image.height()), (40, 20));
    }
    let mut b = raw_tiff(42, &jpg, 1, false);
    b[46..50].copy_from_slice(&8u32.to_le_bytes());
    assert!(raw::decode(Cursor::new(&b), b.len() as u64, &JobHandle::silent()).is_ok());
}

#[test]
fn raw_cr3_real_uuid_layout_and_broken_siblings_keep_valid_preview() {
    let jpg = raw_jpeg(40, 20);
    let good = raw_cr3(&jpg);
    // UUID payload + 0x30 is the JPEG, after two u32s and the PRVW header.
    assert_eq!(&good[28 + 0x30..][..2], &[0xff, 0xd8]);
    let mut thmb = vec![0; 16];
    thmb[8..12].copy_from_slice(&(jpg.len() as u32).to_be_bytes());
    thmb.extend(&jpg);
    for sibling in [
        raw_box(b"uuid", &[0; 3]),
        raw_box(b"uuid", &[7; 24]),
        raw_box(b"CMT1", b"broken TIFF"),
        raw_box(b"moov", &[0; 4]),
        raw_box(b"PRVW", &[0; 4]),
    ] {
        for before in [true, false] {
            let mut b = good[..20].to_vec();
            if before {
                b.extend(&sibling);
            }
            b.extend(&good[20..]);
            if !before {
                b.extend(&sibling);
            }
            let image = raw::decode(Cursor::new(&b), b.len() as u64, &JobHandle::silent())
                .unwrap_or_else(|_| panic!("expected RAW preview"));
            assert_eq!((image.width(), image.height()), (40, 20));
        }
    }
    let mut b = good[..20].to_vec();
    b.extend(raw_box(b"THMB", &thmb));
    assert!(raw::decode(Cursor::new(&b), b.len() as u64, &JobHandle::silent()).is_ok());
}

#[test]
fn raw_selects_smallest_sufficient_short_side_from_sof() {
    // Different aspect ratios distinguish the chosen image even after resizing.
    for sizes in [
        vec![(1200, 800), (640, 320), (300, 300)],
        vec![(300, 300), (640, 320), (1200, 800)],
        vec![(640, 319), (320, 320), (1200, 800)],
        vec![(40, 20), (30, 30)],
    ] {
        let mut b = raw_box(b"ftyp", b"crx \0\0\0\0crx ");
        for &(w, h) in &sizes {
            b.extend(&raw_cr3(&raw_jpeg(w, h))[20..]);
        }
        assert!(b.len() < 50_000);
        let image = raw::decode(Cursor::new(&b), b.len() as u64, &JobHandle::silent())
            .unwrap_or_else(|_| panic!("expected RAW preview"));
        let expected = if sizes.contains(&(640, 320)) {
            (640, 320)
        } else if sizes.contains(&(320, 320)) {
            (320, 320)
        } else {
            (30, 30)
        };
        assert_eq!((image.width(), image.height()), expected);
    }
}

#[test]
fn archive_preview_revision_limits_and_cancellation() {
    use crate::archive::ArchiveVfs;
    use std::io::Write;
    let dir = tempfile::tempdir().unwrap();
    let archive = dir.path().join("pictures.zip");
    let mut image = Cursor::new(Vec::new());
    DynamicImage::new_rgb8(4, 3)
        .write_to(&mut image, ImageFormat::Png)
        .unwrap();
    let write = |data: &[u8]| {
        let mut zip = zip::ZipWriter::new(fs::File::create(&archive).unwrap());
        zip.start_file("picture.png", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(data).unwrap();
        zip.finish().unwrap();
    };
    write(image.get_ref());
    let vfs = ArchiveVfs::open_local(&archive).unwrap();
    let path = VPath::archive(local(&archive), "/picture.png").unwrap();
    let cache = cache_in(dir.path());
    let location = crate::vfs::format_ipc_path(&path);
    let job = JobHandle::silent();
    let generate = |vfs: &ArchiveVfs, lim: &ThumbLimits, job: &JobHandle| {
        super::generate(vfs, &path, &location, lim, &cache, job)
    };
    assert_eq!(
        generate(&vfs, &limits(64, false), &job).status,
        ThumbStatus::Ok
    );
    let mut tiny = limits(64, false);
    tiny.max_file_bytes = 1;
    assert_eq!(generate(&vfs, &tiny, &job).status, ThumbStatus::TooLarge);
    job.cancel();
    assert_eq!(
        generate(&vfs, &limits(64, false), &job).status,
        ThumbStatus::Cancelled
    );
    write(b"broken");
    assert_eq!(
        generate(&vfs, &limits(64, false), &JobHandle::silent()).status,
        ThumbStatus::Unreadable
    );
    let updated = ArchiveVfs::open_local(&archive).unwrap();
    assert_eq!(
        generate(&updated, &limits(64, false), &JobHandle::silent()).status,
        ThumbStatus::Unreadable
    );
}

#[test]
fn remote_video_never_opens_source_even_with_permission() {
    let dir = tempfile::tempdir().unwrap();
    let remote = Remote::new(vec![0]);
    let path = parse_ipc_path("sftp:c1!/movie.mp4").unwrap();
    let result = generate(
        &remote,
        &path,
        "movie",
        &limits(64, true),
        &cache_in(dir.path()),
        &JobHandle::silent(),
    );
    assert_eq!(result.status, ThumbStatus::Unsupported);
    assert_eq!(remote.stats.load(Ordering::SeqCst), 0);
    assert_eq!(remote.opens.load(Ordering::SeqCst), 0);
}

#[test]
fn tar_gzip_preview_and_archive_read_budgets() {
    use crate::archive::ArchiveVfs;
    let dir = tempfile::tempdir().unwrap();
    let archive = dir.path().join("pictures.tar.gz");
    let mut image = Cursor::new(Vec::new());
    DynamicImage::new_rgba8(4, 3)
        .write_to(&mut image, ImageFormat::Png)
        .unwrap();
    let compressed = flate2::write::GzEncoder::new(
        fs::File::create(&archive).unwrap(),
        flate2::Compression::default(),
    );
    let mut tar = tar::Builder::new(compressed);
    let mut header = tar::Header::new_gnu();
    header.set_size(image.get_ref().len() as u64);
    header.set_mode(0o644);
    header.set_cksum();
    tar.append_data(&mut header, "picture.png", image.get_ref().as_slice())
        .unwrap();
    tar.into_inner().unwrap().finish().unwrap();
    let vfs = ArchiveVfs::open_local(&archive).unwrap();
    let path = VPath::archive(local(&archive), "/picture.png").unwrap();
    assert_eq!(
        generate(
            &vfs,
            &path,
            "tar",
            &limits(64, false),
            &cache_in(dir.path()),
            &JobHandle::silent()
        )
        .status,
        ThumbStatus::Ok
    );
    let job = JobHandle::silent();
    let mut reader = vfs.open_thumbnail(&path, IN_MEMORY_MAX, &job).unwrap();
    job.cancel();
    assert!(reader.read(&mut [0; 1]).is_err());
    let mut reader = vfs
        .open_thumbnail(&path, 512, &JobHandle::silent())
        .unwrap();
    assert!(reader.read_to_end(&mut Vec::new()).is_err());
}

#[test]
fn archive_thumbnail_stops_compression_bomb() {
    use crate::archive::ArchiveVfs;
    use std::io::Write;
    let dir = tempfile::tempdir().unwrap();
    let archive = dir.path().join("bomb.zip");
    let mut zip = zip::ZipWriter::new(fs::File::create(&archive).unwrap());
    zip.start_file(
        "bomb.png",
        zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated),
    )
    .unwrap();
    zip.write_all(&vec![0; 4 << 20]).unwrap();
    zip.finish().unwrap();
    let vfs = ArchiveVfs::open_local(&archive).unwrap();
    let path = VPath::archive(local(&archive), "/bomb.png").unwrap();
    let mut reader = vfs
        .open_thumbnail(&path, IN_MEMORY_MAX, &JobHandle::silent())
        .unwrap();
    let mut output = Vec::new();
    let error = reader.read_to_end(&mut output).unwrap_err();
    assert!(
        error.to_string().contains("Kompressionsverhältnis"),
        "{error}"
    );
    assert!(output.len() < 4 << 20);
}

#[test]
fn plugin_archive_thumbnail_is_unsupported_without_extracting() {
    use crate::archive::{ExternalEntry, ExternalPacker, PackerBinding};
    struct Packer;
    impl ExternalPacker for Packer {
        fn max_input_bytes(&self) -> u64 {
            1024
        }
        fn list(&self, _: &str, _: &[u8]) -> Result<Vec<ExternalEntry>> {
            Ok(vec![ExternalEntry {
                path: "picture.png".into(),
                is_dir: false,
                size: 10,
                problem: None,
            }])
        }
        fn read(&self, _: &str, _: &[u8], _: &str) -> Result<Vec<u8>> {
            panic!("thumbnail must not invoke unbounded plugin extraction")
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let archive = dir.path().join("pictures.fakepack");
    fs::write(&archive, b"fake archive").unwrap();
    let router = crate::router::VfsRouter::new();
    router
        .register_packer(
            PackerBinding::new("test", vec!["fakepack".into()], Arc::new(Packer)).unwrap(),
        )
        .unwrap();
    let path = VPath::archive(local(&archive), "/picture.png").unwrap();
    let vfs = router.vfs_for(&path).unwrap();
    assert_eq!(
        generate(
            &*vfs,
            &path,
            "plugin",
            &limits(64, false),
            &cache_in(dir.path()),
            &JobHandle::silent()
        )
        .status,
        ThumbStatus::Unsupported
    );
}

#[test]
fn svg_cancelled_or_unpublished_results_can_be_retried() {
    for stage in ["looked_up", "encoded", "unpublished"] {
        let dir = tempfile::tempdir().unwrap();
        let cache = cache_in(dir.path());
        let path = dir.path().join("retry.svg");
        fs::write(&path, "<svg xmlns='http://www.w3.org/2000/svg' width='10' height='5'><rect width='10' height='5'/></svg>").unwrap();
        let job = JobHandle::silent();
        let hook_job = job.clone();
        let deadline = SvgDeadline::default();
        let result = with_hook(
            move |s| {
                if s == stage {
                    hook_job.cancel();
                }
            },
            || {
                generate_with_store(
                    &LocalVfs,
                    &local(&path),
                    &path.to_string_lossy(),
                    &limits(256, false),
                    &cache,
                    &job,
                    Some(&deadline),
                    &mut |_, _| {},
                )
            },
        );
        assert_eq!(
            result.status,
            if stage == "unpublished" {
                ThumbStatus::Ok
            } else {
                ThumbStatus::Cancelled
            }
        );
        job.cancel();
        assert_eq!(cache.info().files, 0);
        assert_eq!(
            run(&path, &limits(256, false), &cache).status,
            ThumbStatus::Ok
        );
        assert!(cache.svg_timeouts.lock().unwrap().is_empty());
    }
}

#[test]
fn svg_normal_errors_do_not_create_timeout_entries() {
    let dir = tempfile::tempdir().unwrap();
    let cache = cache_in(dir.path());
    let remote = Remote::new(b"broken".to_vec());
    for _ in 0..2 {
        assert_eq!(
            remote_run(
                &remote,
                "bad.svg",
                &limits(256, true),
                &cache,
                &JobHandle::silent()
            )
            .status,
            ThumbStatus::Unreadable
        );
    }
    assert_eq!(remote.opens.load(Ordering::SeqCst), 2);
    assert!(cache.svg_timeouts.lock().unwrap().is_empty());
}

#[test]
fn svg_timeout_before_revision_is_known_and_oldest_eviction() {
    let dir = tempfile::tempdir().unwrap();
    let cache = cache_in(dir.path());
    let key = |location: &str, size| {
        ThumbCache::key(location, Some(SystemTime::UNIX_EPOCH), size).unwrap()
    };
    let deadline = SvgDeadline::default();
    deadline.expire(&cache);
    assert!(deadline.register(&cache, &key("first", 1)));
    assert!(!cache.svg_blocked(&key("first", 2), false));
    assert!(cache.svg_timeouts.lock().unwrap().is_empty());
    for i in 0..8193 {
        assert!(cache.svg_blocked(&key(&i.to_string(), 1), true));
    }
    assert_eq!(cache.svg_timeouts.lock().unwrap().len(), 8192);
    assert!(!cache.svg_blocked(&key("0", 1), false));
    assert!(cache.svg_blocked(&key("1", 1), false));
    assert!(cache.svg_blocked(&key("8192", 1), false));
    assert!(!cache.svg_blocked(&key("new", 1), false));
}

#[test]
fn svg_opacity_budget_and_nonfinite_scale() {
    let dir = tempfile::tempdir().unwrap();
    let cache = cache_in(dir.path());
    for (count, expected) in [
        (256, ThumbStatus::Ok),
        (257, ThumbStatus::Unreadable),
        (2040, ThumbStatus::Unreadable),
    ] {
        let path = dir.path().join(format!("opacity{count}.svg"));
        fs::write(
            &path,
            format!(
                "<svg xmlns='http://www.w3.org/2000/svg' width='10' height='10'>{}</svg>",
                "<rect width='10' height='10' opacity='.5'/>".repeat(count)
            ),
        )
        .unwrap();
        assert_eq!(run(&path, &limits(256, false), &cache).status, expected);
    }
    for exponent in 37..=44 {
        let path = dir.path().join(format!("tiny{exponent}.svg"));
        fs::write(&path, format!("<svg xmlns='http://www.w3.org/2000/svg' width='1e-{exponent}' height='1e-{exponent}'/>")).unwrap();
        assert_eq!(
            run(&path, &limits(256, false), &cache).status,
            ThumbStatus::Unreadable
        );
    }
}

#[test]
fn raw_all_containers_reject_every_truncation_and_forged_lengths() {
    for ext in RAW_EXTS {
        let good = raw_fixture(ext, &raw_jpeg(4, 2));
        for end in 0..good.len() {
            assert!(
                matches!(
                    raw::decode(Cursor::new(&good[..end]), end as u64, &JobHandle::silent()),
                    Err(Fail::Unreadable)
                ),
                "{ext} truncated at {end}"
            );
        }
        let fields: &[usize] = match ext {
            "raf" => &[84, 88],
            "cr3" => &[20, 52, 72],
            _ => &[4, 30, 42],
        };
        for &at in fields {
            let mut bad = good.clone();
            bad[at..at + 4].fill(0xff);
            assert!(
                matches!(
                    raw::decode(Cursor::new(&bad), bad.len() as u64, &JobHandle::silent()),
                    Err(Fail::Unreadable)
                ),
                "{ext} field {at}"
            );
        }
        let missing = raw_fixture(ext, &[]);
        assert!(
            matches!(
                raw::decode(
                    Cursor::new(&missing),
                    missing.len() as u64,
                    &JobHandle::silent()
                ),
                Err(Fail::Unreadable)
            ),
            "{ext} missing preview"
        );
    }
}

#[test]
fn raw_cr3_extended_box_lengths_never_allocate_from_untrusted_size() {
    for length in [0, 7, 15, u64::MAX] {
        let mut bytes = raw_box(b"ftyp", b"crx \0\0\0\0crx ");
        bytes.extend(1u32.to_be_bytes());
        bytes.extend(b"moov");
        bytes.extend(length.to_be_bytes());
        assert!(matches!(
            raw::decode(
                Cursor::new(&bytes),
                bytes.len() as u64,
                &JobHandle::silent()
            ),
            Err(Fail::Unreadable)
        ));
    }
}

#[test]
fn raw_oversized_preview_is_rejected_before_buffering_for_every_container() {
    struct MetadataOnly(Cursor<Vec<u8>>);
    impl Read for MetadataOnly {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            assert!(
                buffer.len() <= 16,
                "attempted to buffer an oversized preview"
            );
            self.0.read(buffer)
        }
    }
    impl std::io::Seek for MetadataOnly {
        fn seek(&mut self, position: std::io::SeekFrom) -> io::Result<u64> {
            self.0.seek(position)
        }
    }
    for ext in RAW_EXTS {
        let mut bytes = raw_fixture(ext, &raw_jpeg(4, 2));
        let length = 64 * 1024 * 1024 + 1u32;
        let (offset, value) = match ext {
            "raf" => (88, length.to_be_bytes()),
            "cr3" => {
                // Keep all enclosing ranges valid in the claimed sparse file.
                bytes[20..24].copy_from_slice(&(length + 56).to_be_bytes());
                bytes[52..56].copy_from_slice(&(length + 24).to_be_bytes());
                (72, length.to_be_bytes())
            }
            "nef" => (42, length.to_be_bytes()),
            _ => (42, length.to_le_bytes()),
        };
        bytes[offset..offset + 4].copy_from_slice(&value);
        assert!(
            matches!(
                raw::decode(
                    MetadataOnly(Cursor::new(bytes)),
                    128 * MB,
                    &JobHandle::silent()
                ),
                Err(Fail::Unreadable)
            ),
            "{ext}"
        );
    }
}

fn raw_jpeg_exif(mut jpeg: Vec<u8>, tiff: &[u8]) -> Vec<u8> {
    let mut segment = vec![0xff, 0xe1];
    segment.extend(((tiff.len() + 8) as u16).to_be_bytes());
    segment.extend(b"Exif\0\0");
    segment.extend(tiff);
    jpeg.splice(2..2, segment);
    jpeg
}

#[test]
fn raw_every_format_applies_all_eight_jpeg_exif_orientations() {
    let pixels = ImageBuffer::from_fn(40, 20, |x, y| Rgb([(x * 5) as u8, (y * 10) as u8, 70]));
    let mut jpeg = Vec::new();
    JpegEncoder::new(&mut jpeg).encode_image(&pixels).unwrap();
    for value in 1..=8u16 {
        let mut metadata = b"II\x2a\0\x08\0\0\0".to_vec();
        metadata.extend(raw_ifd(&[(0x112, 3, 1, u32::from(value))]));
        let oriented = raw_jpeg_exif(jpeg.clone(), &metadata);
        let mut expected = image::load_from_memory_with_format(&jpeg, ImageFormat::Jpeg).unwrap();
        expected.apply_orientation(image::metadata::Orientation::from_exif(value as u8).unwrap());
        for ext in RAW_EXTS {
            let mut bytes = raw_fixture(ext, &oriented);
            if !matches!(ext, "raf" | "cr3") {
                // No container override: test the embedded JPEG EXIF for every format.
                bytes[18..20].fill(0);
            }
            let decoded = raw::decode(
                Cursor::new(&bytes),
                bytes.len() as u64,
                &JobHandle::silent(),
            )
            .unwrap_or_else(|_| panic!("{ext} orientation {value}"));
            assert_eq!(
                decoded.to_rgb8(),
                expected.to_rgb8(),
                "{ext} orientation {value}"
            );
        }
    }
}

#[test]
fn raw_every_container_with_multiple_previews_selects_the_expected_image() {
    let small = raw_jpeg(4, 2);
    let large = raw_jpeg(40, 20);
    for ext in RAW_EXTS {
        for large_first in [false, true] {
            let (first, second) = if large_first {
                (&large, &small)
            } else {
                (&small, &large)
            };
            let bytes = match ext {
                "cr3" => {
                    let mut bytes = raw_cr3(first);
                    bytes.extend(&raw_cr3(second)[20..]);
                    bytes
                }
                "raf" => {
                    // RAF has one primary JPEG pointer. Its EXIF thumbnail is a second
                    // embedded preview and must never replace the designated primary.
                    let mut tiff = b"II\x2a\0\x08\0\0\0".to_vec();
                    tiff.extend(raw_ifd(&[]));
                    tiff[10..14].copy_from_slice(&14u32.to_le_bytes());
                    tiff.extend(raw_ifd(&[
                        (0x201, 4, 1, 44),
                        (0x202, 4, 1, second.len() as u32),
                    ]));
                    tiff.extend(second);
                    raw_fixture(ext, &raw_jpeg_exif(first.clone(), &tiff))
                }
                _ => {
                    let be = ext == "nef";
                    let magic = match ext {
                        "orf" => 0x4f52,
                        "rw2" => 85,
                        _ => 42,
                    };
                    let encode_offset = |v: u32| if be { v.to_be_bytes() } else { v.to_le_bytes() };
                    let mut bytes = raw_tiff(magic, first, 1, be);
                    let next = bytes.len() as u32;
                    bytes[46..50].copy_from_slice(&encode_offset(next));
                    let mut following = raw_tiff(magic, second, 1, be).split_off(8);
                    following[22..26].copy_from_slice(&encode_offset(next + 42));
                    bytes.extend(following);
                    bytes
                }
            };
            let decoded = raw::decode(
                Cursor::new(&bytes),
                bytes.len() as u64,
                &JobHandle::silent(),
            )
            .unwrap_or_else(|_| panic!("{ext} large_first={large_first}"));
            let expected = if ext == "raf" { first } else { &large };
            let expected =
                image::load_from_memory_with_format(expected, ImageFormat::Jpeg).unwrap();
            assert_eq!(
                decoded.to_rgb8(),
                expected.to_rgb8(),
                "{ext} large_first={large_first}"
            );
        }
    }
}

#[test]
fn svg_renders_shapes_transforms_and_strokes_into_the_expected_pixels() {
    let data = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 320 160">
        <rect width="80" height="160" fill="#ff0000"/>
        <g transform="translate(80 0)"><path d="M0 0H80V160H0Z" fill="#00ff00"/></g>
        <circle cx="200" cy="80" r="30" fill="#0000ff"/>
        <line x1="240" y1="80" x2="320" y2="80" stroke="#000000" stroke-width="20" stroke-dasharray="40 40"/>
        <text x="250" y="30" fill="#000000">no fonts</text>
    </svg>"##;
    let image = svg::render(data).expect("renders").to_rgba8();
    assert_eq!(image.dimensions(), (320, 160));
    for (x, y, rgba) in [
        (40, 80, [255, 0, 0, 255]),
        (120, 80, [0, 255, 0, 255]),
        (200, 80, [0, 0, 255, 255]),
        (200, 20, [0, 0, 0, 0]),
        (260, 80, [0, 0, 0, 255]),
        (300, 80, [0, 0, 0, 0]),
    ] {
        assert_eq!(image.get_pixel(x, y).0, rgba, "pixel {x},{y}");
    }
    // Text is left out on purpose: the resvg `text` feature and with it font access is off.
    assert!(image
        .enumerate_pixels()
        .all(|(x, y, p)| x < 240 || y >= 40 || p.0[3] == 0));
}

#[test]
fn svg_image_references_are_never_rendered() {
    let data = br#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><image href="/etc/hostname" width="10" height="10"/></svg>"#;
    assert!(svg::render(data).is_none());
}
