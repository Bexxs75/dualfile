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
        // Mounted network locations (SMB/NFS/GVfs/sshfs ...) look like local paths: they are
        // recognized from the mount table before the file is touched.
        let network = !path.scheme().is_remote() && self.on_network_mount(&path);
        if (path.scheme().is_remote() || network) && !allow_remote {
            return ThumbResult::status(ThumbStatus::RemoteOff);
        }
        if dualfile_core::thumbs::video::supported(path.path())
            && (network || path.scheme() != dualfile_core::vfs::Scheme::Local)
        {
            return ThumbResult::status(ThumbStatus::Unsupported);
        }
        self.apply_plugin_failures();
        let router = self.router.clone();
        // The cache key names the place and path like the list does (profile paths stay in
        // their persistent form; other paths are normalized).
        let location = if raw.starts_with(PROFILE_PATH_PREFIX) {
            raw.to_owned()
        } else {
            dualfile_core::format_ipc_path(&path)
        };
        self.thumbs.get_resolved(
            batch,
            move |path| router.vfs_for(path).ok(),
            &path,
            &location,
            allow_remote,
            network,
            || self.thumb_limits(),
        )
    }

    pub fn thumbnail_cancel_batch(&self, batch: u64) {
        self.thumbs.cancel_batch(batch);
    }

    pub fn thumbnail_cache_info(&self) -> CacheInfo {
        self.thumbs.cache_info()
    }

    pub fn thumbnail_cache_clear(&self) {
        self.thumbs.cache_clear();
    }

    fn on_network_mount(&self, path: &dualfile_core::vfs::VPath) -> bool {
        crate::places::current_mount_table()
            .is_some_and(|table| dualfile_core::thumbs::is_network_location(path, &table))
    }

    fn thumb_limits(&self) -> BatchLimits {
        BatchLimits::from_settings(&settings::load(&self.config_dir).0)
    }
}
