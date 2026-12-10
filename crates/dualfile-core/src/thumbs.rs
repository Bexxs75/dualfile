//! Thumbnail view: one bounded preview per image file plus a persistent disk cache.
//!
//! The decoder is shared with the similar-image scan (`similar::decode_stream`: bounded reads,
//! cooperative cancellation, strict dimension and allocation limits). Preview edge, format
//! and cache layout are fixed here; the UI scales the one cached size. No shell: `image`
//! decodes raster images, `resvg` rasterizes bounded SVG documents, a bounded RAW parser
//! extracts embedded JPEG previews, and videos optionally use system ffmpeg, with bounded
//! output and a hard deadline.
pub mod video;

use crate::{
    ops::JobHandle,
    similar::{decode_stream, format},
    usage::ScanIssue,
    vfs::{open_regular, FileStat, Scheme, VPath, Vfs},
};
use image::{codecs::jpeg::JpegEncoder, DynamicImage, ImageEncoder, ImageFormat};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::VecDeque,
    fs,
    io::{self, Cursor, Read},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex, Once,
    },
    time::{Duration, SystemTime},
};

/// Longest edge of the cached preview in pixels (independent of the tile size shown).
pub const EDGE: u32 = 320;
/// JPEG quality of previews without an alpha channel.
pub const JPEG_QUALITY: u8 = 80;
/// Bumped whenever edge, encoding or the file layout change; part of every cache key.
pub const CACHE_FORMAT: u32 = 6;
/// Largest file read from a remote location.
pub const REMOTE_MAX_BYTES: u64 = 5 << 20;
/// Most remote files of one batch that are loaded; the rest answer `remote_off`.
pub const REMOTE_BATCH_MAX: usize = 200;
/// Files that are not local (archive entries, remote) are held in memory while decoding.
pub const IN_MEMORY_MAX: u64 = 64 << 20;
/// Estimated filesystem overhead per preview, including its source directory.
const FILE_OVERHEAD: u64 = 4096;

const MAGIC: [u8; 3] = *b"DFT";
const HEADER: usize = 3 + 1 + 1 + 4 + 4;
const EXTENSION: &str = "t";
/// Leftover temporary files older than this are removed by the clean-up.
const STALE_TMP: Duration = Duration::from_secs(3600);

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ThumbStatus {
    Ok,
    Unsupported,
    TooLarge,
    Unreadable,
    RemoteOff,
    Unavailable,
    Cancelled,
}

/// What the UI receives: `bytes` is the encoded image (a number array in JSON).
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ThumbResult {
    pub status: ThumbStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mime: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bytes: Option<Vec<u8>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
}
impl ThumbResult {
    pub fn status(status: ThumbStatus) -> Self {
        Self {
            status,
            mime: None,
            bytes: None,
            width: None,
            height: None,
        }
    }
    fn ready(r: Rendered) -> Self {
        Self {
            status: ThumbStatus::Ok,
            mime: Some(r.mime),
            width: Some(r.width),
            height: Some(r.height),
            bytes: Some(r.bytes),
        }
    }
}

/// An encoded preview.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Rendered {
    pub mime: &'static str,
    pub bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct ThumbLimits {
    /// Largest source file read (`thumbMaxFileMb`).
    pub max_file_bytes: u64,
    /// The caller allows reading remote locations (`allowRemote`, within the remote limits).
    pub allow_remote: bool,
    /// Upper limit of the cache in bytes (`thumbCacheLimitMb`).
    pub cache_limit_bytes: u64,
    /// The path is local but lies on a mounted network location (see
    /// `is_network_location`); it is treated exactly like a remote location.
    pub network_mount: bool,
}

/// True when `path` (or the archive file it lies in, or a symbolic link on the way to it)
/// is on a network mount according to `mount_table` (`/proc/self/mountinfo` text). Decided
/// from the table and link targets alone: nothing below a network mount is ever opened.
pub fn is_network_location(path: &VPath, mount_table: &str) -> bool {
    let mut local = path;
    while let Some(outer) = local.outer() {
        local = outer;
    }
    if local.scheme() != Scheme::Local {
        return false;
    }
    crate::drives::path_on_network(local.path(), mount_table)
}

/// Scales to the cache edge and encodes: PNG when the image has an alpha channel, else JPEG.
pub fn encode(img: &DynamicImage) -> Option<Rendered> {
    let edge = EDGE.min(img.width().max(img.height()));
    let small = img.thumbnail(edge, edge);
    let (width, height) = (small.width(), small.height());
    let mut out = Vec::new();
    let mime = if small.color().has_alpha() {
        let rgba = small.to_rgba8();
        image::codecs::png::PngEncoder::new(&mut out)
            .write_image(&rgba, width, height, image::ExtendedColorType::Rgba8)
            .ok()?;
        "image/png"
    } else {
        let rgb = small.to_rgb8();
        JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY)
            .write_image(&rgb, width, height, image::ExtendedColorType::Rgb8)
            .ok()?;
        "image/jpeg"
    };
    Some(Rendered {
        mime,
        bytes: out,
        width,
        height,
    })
}

/// Reads of a non-local file stop as soon as the job is cancelled.
struct Cancellable<'a, R> {
    inner: R,
    job: &'a JobHandle,
}
impl<R: Read> Read for Cancellable<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.job.checkpoint() {
            return Err(io::ErrorKind::ConnectionAborted.into());
        }
        self.inner.read(buf)
    }
}

mod raw;

enum Fail {
    Unsupported,
    TooLarge,
    Unreadable,
}

/// Test seam: lets a test change the world between the steps of `generate`.
#[cfg(test)]
type Hook = Box<dyn Fn(&str)>;
#[cfg(test)]
thread_local! {
    pub(crate) static HOOK: std::cell::RefCell<Option<Hook>> = const { std::cell::RefCell::new(None) };
}
#[cfg(test)]
thread_local! { static CACHE_STATS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }
fn probe(_stage: &str) {
    #[cfg(test)]
    HOOK.with(|hook| {
        if let Some(f) = &*hook.borrow() {
            f(_stage);
        }
    });
}

/// Identity of an opened local file: unchanged while size, modification time and inode
/// stay the same (a path that is replaced meanwhile does not matter: the descriptor is).
pub(crate) fn fingerprint(meta: &fs::Metadata) -> (u64, Option<SystemTime>, u64, u64) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        (meta.len(), meta.modified().ok(), meta.dev(), meta.ino())
    }
    #[cfg(not(unix))]
    {
        (meta.len(), meta.modified().ok(), 0, 0)
    }
}

fn decode(
    vfs: &dyn Vfs,
    path: &VPath,
    local: Option<&fs::File>,
    size: u64,
    cap: u64,
    fmt: Option<ImageFormat>,
    job: &JobHandle,
) -> Result<DynamicImage, Fail> {
    if fmt.is_none() {
        if size > svg::MAX_DOCUMENT_BYTES {
            return Err(Fail::Unreadable);
        }
        let reader: Box<dyn Read + '_> = match local {
            Some(file) => Box::new(file),
            None => vfs
                .open_thumbnail(path, size.min(svg::MAX_DOCUMENT_BYTES), job)
                .map_err(|e| match e {
                    crate::error::Error::Unsupported(_) => Fail::Unsupported,
                    _ => Fail::Unreadable,
                })?,
        };
        let mut data = Vec::new();
        Cancellable { inner: reader, job }
            .take(size.saturating_add(1))
            .read_to_end(&mut data)
            .map_err(|_| Fail::Unreadable)?;
        if data.len() as u64 != size || job.is_cancelled() {
            return Err(Fail::Unreadable);
        }
        return svg::render(&data).ok_or(Fail::Unreadable);
    }
    let fmt = fmt.unwrap();
    let bytes = AtomicU64::new(0);
    let issue = |_: ScanIssue| Fail::Unreadable;
    if let Some(file) = local {
        // The one descriptor opened (and measured) by `generate`; the path is not reopened.
        return if raw::supported(path.path()) {
            raw::decode(file, size, job)
        } else {
            decode_stream(file, size, fmt, job, &bytes).map_err(issue)
        };
    }
    if size > IN_MEMORY_MAX {
        return Err(Fail::TooLarge);
    }
    let reader = vfs
        .open_thumbnail(path, cap.min(IN_MEMORY_MAX), job)
        .map_err(|e| match e {
            crate::error::Error::Unsupported(_) => Fail::Unsupported,
            _ => Fail::Unreadable,
        })?;
    let mut data = Vec::new();
    Cancellable { inner: reader, job }
        .take(size.saturating_add(1))
        .read_to_end(&mut data)
        .map_err(|_| Fail::Unreadable)?;
    // The file grew since the stat: do not decode a different file than the one measured.
    if data.len() as u64 != size {
        return Err(Fail::Unreadable);
    }
    if raw::supported(path.path()) {
        raw::decode(Cursor::new(data), size, job)
    } else {
        decode_stream(Cursor::new(data), size, fmt, job, &bytes).map_err(issue)
    }
}

/// Produces the thumbnail of `path`: cache first, then decode. `location` is the string the
/// UI uses for this file (part of the cache key). Remote locations answer `remote_off`
/// without any access unless `limits.allow_remote`; then only files up to `REMOTE_MAX_BYTES`
/// are read. A file above `limits.max_file_bytes` is `too_large` without being read.
pub fn generate(
    vfs: &dyn Vfs,
    path: &VPath,
    location: &str,
    limits: &ThumbLimits,
    cache: &ThumbCache,
    job: &JobHandle,
) -> ThumbResult {
    generate_with_store(
        vfs,
        path,
        location,
        limits,
        cache,
        job,
        None,
        &mut |key, rendered| {
            cache.put(key, rendered, limits.cache_limit_bytes);
        },
    )
}

/// Generates a preview but delegates publication to the caller. Detached workers must
/// return pending writes to their owner so cancelled results can never populate the cache.
#[allow(clippy::too_many_arguments)]
pub fn generate_with_store(
    vfs: &dyn Vfs,
    path: &VPath,
    location: &str,
    limits: &ThumbLimits,
    cache: &ThumbCache,
    job: &JobHandle,
    deadline: Option<&SvgDeadline>,
    store: &mut dyn FnMut(&str, &Rendered),
) -> ThumbResult {
    let remote = path.scheme().is_remote() || limits.network_mount;
    if remote && !limits.allow_remote {
        return ThumbResult::status(ThumbStatus::RemoteOff);
    }
    let cancelled = || ThumbResult::status(ThumbStatus::Cancelled);
    if job.is_cancelled() {
        return cancelled();
    }
    let video = video::supported(path.path());
    if video && (remote || path.scheme() != Scheme::Local || !video::available()) {
        return ThumbResult::status(ThumbStatus::Unsupported);
    }
    let fmt = if video {
        Some(ImageFormat::Png)
    } else if is_svg(path.path()) {
        None
    } else {
        match path
            .path()
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("tif" | "tiff") => Some(ImageFormat::Tiff),
            _ => match format(path.path())
                .or_else(|| raw::supported(path.path()).then_some(ImageFormat::Jpeg))
            {
                Some(fmt) => Some(fmt),
                None => return ThumbResult::status(ThumbStatus::Unsupported),
            },
        }
    };
    // A local file is opened exactly once (regular files only, never blocking); size, cache
    // key and decoding all use this descriptor. Everything else is measured by the Vfs.
    let (stat, local, before) = if path.scheme() == Scheme::Local {
        match open_regular(path.path()) {
            Ok((file, meta)) => (
                FileStat {
                    size: meta.len(),
                    modified: meta.modified().ok(),
                },
                Some(file),
                Some(fingerprint(&meta)),
            ),
            Err(_) => return failed(job),
        }
    } else {
        match vfs.stat_file(path) {
            Ok(stat) => (stat, None, None),
            Err(_) => return failed(job),
        }
    };
    if job.is_cancelled() {
        return cancelled();
    }
    probe("opened");
    let cap = if remote {
        limits.max_file_bytes.min(REMOTE_MAX_BYTES)
    } else {
        limits.max_file_bytes
    };
    if !video && stat.size > cap {
        return ThumbResult::status(ThumbStatus::TooLarge);
    }
    cache.begin(limits.cache_limit_bytes);
    // Without a modification time nothing tells a changed file from the old one: no key,
    // so the preview is neither served from nor stored in the cache.
    let revision = match vfs.thumbnail_revision() {
        Ok(revision) => revision,
        Err(_) => return failed(job),
    };
    let archive_location = revision.as_ref().map(|r| format!("{location}\0{r}"));
    let key = if path.scheme() == Scheme::Archive && revision.is_none() {
        None
    } else {
        ThumbCache::key(
            archive_location.as_deref().unwrap_or(location),
            if revision.is_some() {
                Some(SystemTime::UNIX_EPOCH)
            } else {
                stat.modified
            },
            stat.size,
        )
    };
    if fmt.is_none() {
        // Without a timestamp, conservatively identify the revision by location and size.
        let svg_key = key.clone().unwrap_or_else(|| {
            ThumbCache::key(location, Some(SystemTime::UNIX_EPOCH), stat.size).unwrap()
        });
        let blocked = if let Some(deadline) = deadline {
            deadline.register(cache, &svg_key)
        } else {
            cache.svg_blocked(&svg_key, false)
        };
        if blocked {
            return ThumbResult::status(ThumbStatus::Unreadable);
        }
    }
    let hit = key.as_deref().and_then(|key| cache.get(key));
    probe("looked_up");
    if let Some(hit) = hit {
        if vfs.thumbnail_revision().ok() != Some(revision) {
            return failed(job);
        }
        return if job.is_cancelled() {
            cancelled()
        } else {
            ThumbResult::ready(hit)
        };
    }
    if job.is_cancelled() {
        return cancelled();
    }
    let img = if video {
        match video::decode(local.as_ref().unwrap(), path.path(), job) {
            Ok(img) => img,
            Err(status) => return ThumbResult::status(status),
        }
    } else {
        match decode(vfs, path, local.as_ref(), stat.size, cap, fmt, job) {
            Ok(img) => img,
            Err(_) if job.is_cancelled() => return cancelled(),
            Err(Fail::Unsupported) => return ThumbResult::status(ThumbStatus::Unsupported),
            Err(Fail::TooLarge) => return ThumbResult::status(ThumbStatus::TooLarge),
            Err(Fail::Unreadable) => return ThumbResult::status(ThumbStatus::Unreadable),
        }
    };
    if job.is_cancelled() {
        return cancelled();
    }
    let rendered = encode(&img);
    drop(img);
    probe("encoded");
    if job.is_cancelled() {
        return cancelled();
    }
    let Some(rendered) = rendered else {
        return ThumbResult::status(ThumbStatus::Unreadable);
    };
    // The file changed while it was read: the preview may mix two versions, so it is
    // neither cached nor trusted.
    if let (Some(file), Some(before)) = (local.as_ref(), before) {
        if file.metadata().map(|m| fingerprint(&m)).ok() != Some(before) {
            return ThumbResult::status(ThumbStatus::Unreadable);
        }
    }
    if vfs.thumbnail_revision().ok() != Some(revision) {
        return failed(job);
    }
    if let Some(key) = &key {
        store(key, &rendered);
    }
    ThumbResult::ready(rendered)
}

fn failed(job: &JobHandle) -> ThumbResult {
    ThumbResult::status(if job.is_cancelled() {
        ThumbStatus::Cancelled
    } else {
        ThumbStatus::Unreadable
    })
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
pub struct CacheInfo {
    pub bytes: u64,
    pub files: u64,
}

/// Per-request deadline state, shared with the owner even after decoding finishes.
/// Cancellation never expires this token. Only the owner's actual deadline does.
#[derive(Debug, Default)]
pub struct SvgDeadline {
    state: Mutex<(Option<String>, bool)>,
}
impl SvgDeadline {
    pub fn expire(&self, cache: &ThumbCache) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.1 = true;
        if let Some(key) = &state.0 {
            cache.svg_blocked(key, true);
        }
    }

    fn register(&self, cache: &ThumbCache, key: &str) -> bool {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.0 = Some(key.to_owned());
        cache.svg_blocked(key, state.1)
    }
}

/// The disk cache: one file per preview, named by the hash of its key (so a name never
/// contains a path component). Files 0600, folder 0700.
#[derive(Debug)]
pub struct ThumbCache {
    dir: PathBuf,
    total: AtomicU64,
    started: Once,
    tmp: AtomicU64,
    writing: Mutex<()>,
    svg_timeouts: Mutex<VecDeque<String>>,
}

impl ThumbCache {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self {
            dir: dir.into(),
            total: AtomicU64::new(0),
            started: Once::new(),
            tmp: AtomicU64::new(0),
            writing: Mutex::new(()),
            svg_timeouts: Mutex::new(VecDeque::new()),
        }
    }
    fn svg_blocked(&self, key: &str, expired: bool) -> bool {
        let mut timeouts = self.svg_timeouts.lock().unwrap_or_else(|e| e.into_inner());
        // Cache keys start with the location hash. Retain only its current revision.
        timeouts.retain(|old| old == key || old[..16] != key[..16]);
        if timeouts.iter().any(|old| old == key) {
            return true;
        }
        if expired {
            if timeouts.len() == 8192 {
                timeouts.pop_front();
            }
            timeouts.push_back(key.to_owned());
        }
        expired
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Hash of place, path, modification time, size and cache format version. `None` when
    /// the modification time is unknown (for example on WebDAV): such a file has no
    /// reliable revision, so it must never be matched with a stored preview.
    pub fn key(location: &str, modified: Option<SystemTime>, size: u64) -> Option<String> {
        let stamp = match modified?.duration_since(SystemTime::UNIX_EPOCH) {
            Ok(d) => format!("{}.{:09}", d.as_secs(), d.subsec_nanos()),
            Err(e) => format!(
                "-{}.{:09}",
                e.duration().as_secs(),
                e.duration().subsec_nanos()
            ),
        };
        let mut hash = Sha256::new();
        hash.update(format!("dualfile-thumb\0{CACHE_FORMAT}\0{stamp}\0{size}\0").as_bytes());
        hash.update(location.as_bytes());
        let source = Sha256::digest(location.as_bytes())[..8].iter().fold(
            String::with_capacity(16),
            |mut text, b| {
                text.push_str(&format!("{b:02x}"));
                text
            },
        );
        Some(format!(
            "{}-{}",
            source,
            hash.finalize()
                .iter()
                .fold(String::with_capacity(64), |mut text, b| {
                    text.push_str(&format!("{b:02x}"));
                    text
                }),
        ))
    }

    fn file(&self, key: &str) -> Option<PathBuf> {
        // Only names made by `key`: a caller can never address another path.
        (key.len() == 81
            && key.as_bytes()[16] == b'-'
            && key
                .bytes()
                .enumerate()
                .all(|(i, b)| i == 16 || b.is_ascii_hexdigit()))
        .then(|| {
            self.dir
                .join(&key[..16])
                .join(format!("{}.{EXTENSION}", &key[17..]))
        })
    }

    /// The first job after the start cleans the cache up once.
    pub fn begin(&self, limit_bytes: u64) {
        self.started.call_once(|| {
            self.total.store(self.info().bytes, Ordering::Relaxed);
            self.prune_initialized(limit_bytes);
        });
    }

    /// A stored preview; a hit counts as use (the file's time is refreshed). A damaged file
    /// is removed and counts as a miss.
    pub fn get(&self, key: &str) -> Option<Rendered> {
        let path = self.file(key)?;
        if !fs::symlink_metadata(path.parent()?).ok()?.is_dir()
            || !fs::symlink_metadata(&path).ok()?.is_file()
        {
            return None;
        }
        let data = fs::read(&path).ok()?;
        match parse(&data) {
            Some(rendered) => {
                if let Ok(file) = fs::File::open(&path) {
                    let _ = file.set_modified(SystemTime::now());
                }
                Some(rendered)
            }
            None => {
                let _writing = self.writing.lock().unwrap_or_else(|e| e.into_inner());
                if fs::read(&path).ok().as_deref() == Some(data.as_slice()) {
                    self.remove(&path);
                }
                None
            }
        }
    }

    /// Stores a preview atomically; errors are ignored (the cache is an optimisation).
    pub fn put(&self, key: &str, rendered: &Rendered, limit_bytes: u64) {
        let Some(target) = self.file(key) else {
            return;
        };
        self.begin(limit_bytes);
        let writing = self.writing.lock().unwrap_or_else(|e| e.into_inner());
        if self.ensure_dir().is_err() {
            return;
        }
        let source_dir = target.parent().unwrap();
        if private_dir(source_dir).is_err() {
            return;
        }
        let temp = source_dir.join(format!(
            ".tmp-{}-{}",
            std::process::id(),
            self.tmp.fetch_add(1, Ordering::Relaxed)
        ));
        let mut data = Vec::with_capacity(HEADER + rendered.bytes.len());
        data.extend_from_slice(&MAGIC);
        data.push(CACHE_FORMAT as u8);
        data.push(u8::from(rendered.mime == "image/png"));
        data.extend_from_slice(&rendered.width.to_le_bytes());
        data.extend_from_slice(&rendered.height.to_le_bytes());
        data.extend_from_slice(&rendered.bytes);
        let previous = fs::symlink_metadata(&target)
            .ok()
            .filter(|m| m.is_file())
            .map_or(0, |m| m.len() + FILE_OVERHEAD);
        if write_private(&temp, &data).is_err() || fs::rename(&temp, &target).is_err() {
            let _ = fs::remove_file(&temp);
            return;
        }
        self.total.store(
            self.total.load(Ordering::Relaxed).saturating_sub(previous),
            Ordering::Relaxed,
        );
        self.total
            .fetch_add(data.len() as u64 + FILE_OVERHEAD, Ordering::Relaxed);
        for (path, _, _) in Self::files_in(source_dir) {
            if path != target && path.extension().is_some_and(|ext| ext == EXTENSION) {
                self.remove(&path);
            }
        }
        drop(writing);
        if self.total.load(Ordering::Relaxed) > limit_bytes.saturating_add(limit_bytes / 20) {
            self.prune(limit_bytes);
        }
    }

    fn ensure_dir(&self) -> io::Result<()> {
        private_dir(&self.dir)
    }

    fn source_dirs(&self) -> Vec<PathBuf> {
        let Ok(dir) = fs::read_dir(&self.dir) else {
            return vec![];
        };
        dir.filter_map(|e| {
            let e = e.ok()?;
            let name = e.file_name();
            let name = name.to_str()?;
            (name.len() == 16
                && name.bytes().all(|b| b.is_ascii_hexdigit())
                && e.file_type().ok()?.is_dir())
            .then(|| e.path())
        })
        .collect()
    }

    fn files_in(dir: &Path) -> Vec<(PathBuf, u64, SystemTime)> {
        let Ok(dir) = fs::read_dir(dir) else {
            return vec![];
        };
        dir.filter_map(|e| {
            let e = e.ok()?;
            if !e.file_type().ok()?.is_file() {
                return None;
            }
            #[cfg(test)]
            CACHE_STATS.with(|n| n.set(n.get() + 1));
            let meta = e.metadata().ok()?;
            Some((
                e.path(),
                meta.len(),
                meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
            ))
        })
        .collect()
    }

    fn entries(&self) -> Vec<(PathBuf, u64, SystemTime)> {
        probe("cache_scan");
        let mut files = Self::files_in(&self.dir);
        for dir in self.source_dirs() {
            files.extend(Self::files_in(&dir));
        }
        files
    }

    fn is_revision(&self, path: &Path) -> bool {
        path.parent()
            .is_some_and(|p| p.parent() == Some(self.dir.as_path()))
            && path
                .file_stem()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.len() == 64 && n.bytes().all(|b| b.is_ascii_hexdigit()))
            && path.extension().is_some_and(|e| e == EXTENSION)
    }

    fn is_legacy(&self, path: &Path) -> bool {
        path.parent() == Some(self.dir.as_path())
            && path.extension().is_some_and(|e| e == EXTENSION)
            && path
                .file_stem()
                .and_then(|n| n.to_str())
                .is_some_and(|n| self.file(n).is_some())
    }

    // Called only under `writing`; foreign files never contribute to the cache total.
    fn remove(&self, path: &Path) {
        let Ok(meta) = fs::symlink_metadata(path) else {
            return;
        };
        if meta.is_file() && fs::remove_file(path).is_ok() && self.is_revision(path) {
            self.total.store(
                self.total
                    .load(Ordering::Relaxed)
                    .saturating_sub(meta.len() + FILE_OVERHEAD),
                Ordering::Relaxed,
            );
        }
    }

    /// Removes the least recently used previews until the total is within `limit_bytes`,
    /// and temporary files that an interrupted write left behind.
    pub fn prune(&self, limit_bytes: u64) {
        if !self.started.is_completed() {
            self.begin(limit_bytes);
            return;
        }
        self.prune_initialized(limit_bytes);
    }

    fn prune_initialized(&self, limit_bytes: u64) {
        let now = SystemTime::now();
        let mut entries = self.entries();
        let dirs = self.source_dirs();
        entries.sort_by_key(|(_, _, time)| *time);
        probe("cache_scanned");
        let _writing = self.writing.lock().unwrap_or_else(|e| e.into_inner());
        for (path, len, time) in entries {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            let expired = self.is_legacy(&path)
                || name.starts_with(".tmp-")
                    && now.duration_since(time).is_ok_and(|age| age > STALE_TMP);
            if !expired
                && !(self.is_revision(&path) && self.total.load(Ordering::Relaxed) > limit_bytes)
            {
                continue;
            }
            // A put or hit since the scan supersedes this candidate.
            if fs::symlink_metadata(&path).is_ok_and(|m| {
                m.is_file()
                    && m.len() == len
                    && m.modified().unwrap_or(SystemTime::UNIX_EPOCH) == time
            }) {
                self.remove(&path);
            }
        }
        for dir in dirs {
            let _ = fs::remove_dir(dir);
        }
    }

    pub fn info(&self) -> CacheInfo {
        let mut info = CacheInfo::default();
        for (path, len, _) in self.entries() {
            if self.is_revision(&path) {
                info.bytes += len + FILE_OVERHEAD;
                info.files += 1;
            }
        }
        info
    }

    /// Removes every preview (and leftover temporary file); the folder itself stays.
    pub fn clear(&self) {
        self.begin(u64::MAX);
        let _writing = self.writing.lock().unwrap_or_else(|e| e.into_inner());
        for (path, _, _) in self.entries() {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if self.is_legacy(&path)
                || name.starts_with(".tmp-")
                || path.parent() != Some(self.dir.as_path())
                    && path.extension().is_some_and(|e| e == EXTENSION)
            {
                self.remove(&path);
            }
        }
        for dir in self.source_dirs() {
            let _ = fs::remove_dir(dir);
        }
    }
}

fn private_dir(path: &Path) -> io::Result<()> {
    if let Ok(meta) = fs::symlink_metadata(path) {
        return if meta.is_dir() {
            Ok(())
        } else {
            Err(io::ErrorKind::InvalidInput.into())
        };
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(path)
    }
    #[cfg(not(unix))]
    {
        fs::create_dir_all(path)
    }
}

fn parse(data: &[u8]) -> Option<Rendered> {
    if data.len() <= HEADER || data[..3] != MAGIC || u32::from(data[3]) != CACHE_FORMAT {
        return None;
    }
    let mime = match data[4] {
        0 => "image/jpeg",
        1 => "image/png",
        _ => return None,
    };
    let width = u32::from_le_bytes(data[5..9].try_into().ok()?);
    let height = u32::from_le_bytes(data[9..13].try_into().ok()?);
    if width == 0 || height == 0 || width > EDGE || height > EDGE {
        return None;
    }
    Some(Rendered {
        mime,
        bytes: data[HEADER..].to_vec(),
        width,
        height,
    })
}

fn write_private(path: &Path, data: &[u8]) -> io::Result<()> {
    use std::io::Write;
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    file.write_all(data)
}

/// The app's cache folder for previews: `$XDG_CACHE_HOME/dualfile/thumbnails` (absolute
/// values only, like `settings::config_dir`), else `~/.cache/dualfile/thumbnails`.
pub fn default_cache_dir() -> PathBuf {
    crate::settings::cache_dir().join("thumbnails")
}

#[cfg(test)]
mod tests;

mod svg;

/// SVG uses the pipeline's bounded worker/deadline path even for local files.
pub fn is_svg(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("svg"))
}
