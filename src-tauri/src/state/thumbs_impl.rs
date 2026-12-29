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
        let network = if allow_remote {
            !path.scheme().is_remote() && self.on_network_mount(&path)
        } else {
            if let Err(status) = local_preview_allowed(&path, || self.preview_mount_table(false)) {
                return ThumbResult::status(status);
            }
            false
        };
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
        self.mount_table()
            .is_some_and(|table| dualfile_core::thumbs::is_network_location(path, &table))
    }

    pub(super) fn preview_mount_table(&self, fresh: bool) -> Option<Arc<str>> {
        #[cfg(test)]
        if let Some(table) = self.mount_override.as_ref() {
            return crate::places::complete_mount_table(table).then(|| table.clone());
        }
        crate::places::thumbnail_mount_table(fresh)
    }

    fn thumb_limits(&self) -> BatchLimits {
        BatchLimits::from_settings(&self.load_core_settings().0)
    }
}

fn local_preview_allowed(
    path: &dualfile_core::vfs::VPath,
    mount_table: impl FnOnce() -> Option<Arc<str>>,
) -> Result<(), ThumbStatus> {
    if path.scheme().is_remote() {
        return Err(ThumbStatus::RemoteOff);
    }
    let table = mount_table().ok_or(ThumbStatus::Unavailable)?;
    if dualfile_core::thumbs::is_network_location(path, &table) {
        return Err(ThumbStatus::RemoteOff);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::mpsc, time::Duration};

    struct Sink;
    impl EventSink for Sink {
        fn emit(&self, _: CoreEventDto) {}
    }

    #[test]
    fn thumbnail_mount_check_isolated_from_control_pool() {
        let _read = crate::mount_guard::CONTROL_READ
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        std::thread::scope(|scope| {
            let mut releases = Vec::new();
            for _ in 0..2 {
                let (entered, ready) = mpsc::channel();
                let (release, wait) = mpsc::channel::<()>();
                scope.spawn(move || {
                    dualfile_core::places_pool::control().run(Duration::from_secs(2), move || {
                        entered.send(()).unwrap();
                        let _ = wait.recv_timeout(Duration::from_secs(2));
                    });
                });
                ready.recv_timeout(Duration::from_secs(2)).unwrap();
                releases.push(release);
            }
            let root = tempfile::tempdir().unwrap();
            let picture = root.path().join("a.png");
            crate::thumbnails::tests::image_bytes(&picture);
            let state = AppState::new(
                Arc::new(Sink),
                root.path().into(),
                root.path().join("config"),
            );
            let status = state
                .thumbnail_get(1, picture.to_str().unwrap(), false)
                .status;
            drop(releases);
            assert_eq!(status, ThumbStatus::Ok);
        });
    }

    #[test]
    fn thumbnail_missing_mount_table_denies_before_path_classification() {
        let path = dualfile_core::vfs::VPath::local("/unclassified.png").unwrap();
        assert_eq!(
            local_preview_allowed(&path, || None),
            Err(ThumbStatus::Unavailable)
        );
    }
}
