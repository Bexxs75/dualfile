use super::*;
use crate::thumbnails::BatchLimits;
use dualfile_core::thumbs::{CacheInfo, ThumbResult, ThumbStatus};

impl AppState {
    /// The preview of one file. Every failure is an answer, not an error: the UI shows a
    /// symbol for it. A remote location is not touched unless `allow_remote` is set.
    pub fn thumbnail_get(&self, batch: u64, raw: &str, allow_remote: bool) -> ThumbResult {
        let unreadable = || ThumbResult::status(ThumbStatus::Unreadable);
        let Ok(path) = self.path(raw) else {
            return unreadable();
        };
        if path.scheme().is_remote() && !allow_remote {
            return ThumbResult::status(ThumbStatus::RemoteOff);
        }
        let Ok(vfs) = self.vfs_for_read(&path) else {
            return unreadable();
        };
        // The cache key names the place and path like the list does (profile paths stay in
        // their persistent form; other paths are normalized).
        let location = if raw.starts_with(PROFILE_PATH_PREFIX) {
            raw.to_owned()
        } else {
            dualfile_core::format_ipc_path(&path)
        };
        self.thumbs
            .get(batch, &*vfs, &path, &location, allow_remote, || {
                self.thumb_limits()
            })
    }

    pub fn thumbnail_cancel_batch(&self, batch: u64) {
        self.thumbs.cancel_batch(batch, || self.thumb_limits());
    }

    pub fn thumbnail_cache_info(&self) -> CacheInfo {
        self.thumbs.cache_info()
    }

    pub fn thumbnail_cache_clear(&self) {
        self.thumbs.cache_clear();
    }

    fn thumb_limits(&self) -> BatchLimits {
        BatchLimits::from_settings(&settings::load(&self.config_dir).0)
    }
}
