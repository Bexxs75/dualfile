use super::*;

#[test]
fn local_tree_removal_unlinks_a_symlink_without_deleting_its_target() {
    // Removing a source tree must unlink a directory symlink inside it, never follow it and
    // delete the files it points at outside the tree (CVE-2022-21658 class, finding F3).
    let tmp = tempfile::tempdir().unwrap();
    let victim = tmp.path().join("victim");
    std::fs::create_dir(&victim).unwrap();
    std::fs::write(victim.join("keep.txt"), b"important").unwrap();
    let src = tmp.path().join("src");
    std::fs::create_dir(&src).unwrap();
    std::os::unix::fs::symlink(&victim, src.join("link")).unwrap();
    std::fs::write(src.join("own.txt"), b"x").unwrap();
    let out = tmp.path().join("out");
    std::fs::create_dir(&out).unwrap();
    let report = force_move(&src, &out, &JobHandle::silent());
    assert!(report.failed.is_empty(), "{:?}", report.failed);
    assert!(!src.exists(), "the source tree is gone");
    assert!(
        victim.join("keep.txt").exists(),
        "the symlink target must survive"
    );
    assert_eq!(
        std::fs::read(victim.join("keep.txt")).unwrap(),
        b"important"
    );
}
use crate::vfs::LocalVfs;
use crate::vfs::{Caps, WriteFinish};
use std::fs;
use std::sync::Mutex;

#[test]
fn checked_trash_skips_before_vfs_call_and_records_reason() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("keep");
    fs::write(&path, b"safe").unwrap();
    let item = VPath::local(&path).unwrap();
    let report = trash_items_checked(
        &LocalVfs,
        std::slice::from_ref(&item),
        &JobHandle::silent(),
        &mut |_| Some("changed".into()),
    );
    assert!(path.exists());
    assert!(report.done.is_empty());
    assert_eq!(report.skipped, vec![item]);
    assert_eq!(report.warnings[0].1, "changed");
}

#[test]
fn checked_trash_cancellation_precedes_validation() {
    let job = JobHandle::silent();
    job.cancel();
    let item = VPath::local("/unused").unwrap();
    let report = trash_items_checked(&LocalVfs, &[item], &job, &mut |_| {
        panic!("cancelled job must not validate or trash")
    });
    assert!(report.cancelled);
}

struct Choose(Resolution);
impl ConflictResolver for Choose {
    fn resolve(&self, _: &Conflict) -> Resolution {
        self.0
    }
}

struct ErrorChoices {
    choices: Mutex<std::collections::VecDeque<ErrorDecision>>,
    calls: AtomicU64,
}
impl ErrorResolver for ErrorChoices {
    fn resolve(&self, _: &VPath, _: &Error) -> ErrorDecision {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.choices
            .lock()
            .unwrap()
            .pop_front()
            .expect("no silent retry")
    }
}
fn error_choices(choices: &[ErrorDecision]) -> Arc<ErrorChoices> {
    Arc::new(ErrorChoices {
        choices: Mutex::new(choices.iter().copied().collect()),
        calls: AtomicU64::new(0),
    })
}

#[test]
fn error_skip_is_per_file_and_keeps_successful_siblings() {
    let src = tempfile::tempdir().unwrap();
    let dst = tempfile::tempdir().unwrap();
    fs::create_dir(src.path().join("folder")).unwrap();
    let bad = src.path().join("folder/a");
    fs::write(&bad, b"bad").unwrap();
    fs::write(src.path().join("folder/b"), b"good").unwrap();
    let errors = error_choices(&[ErrorDecision::Skip]);
    let job = JobHandle::silent().with_error_resolver(Some(errors.clone()));
    let report = copy(
        &DenyOneRead {
            denied: bad,
            list_error: false,
        },
        &[VPath::local(src.path().join("folder")).unwrap()],
        &LocalVfs,
        &VPath::local(dst.path()).unwrap(),
        None,
        &job,
    );
    assert_eq!(report.failed.len(), 1);
    assert!(!report.cancelled);
    assert_eq!(errors.calls.load(Ordering::SeqCst), 1);
    assert_eq!(fs::read(dst.path().join("folder/b")).unwrap(), b"good");
    assert!(!dst.path().join("folder/a").exists());
}

#[test]
fn error_abort_stops_the_job_and_cleans_partial_output() {
    let src = tempfile::tempdir().unwrap();
    let dst = tempfile::tempdir().unwrap();
    let a = src.path().join("a");
    let b = src.path().join("b");
    fs::write(&a, b"bad").unwrap();
    fs::write(&b, b"good").unwrap();
    let errors = error_choices(&[ErrorDecision::Abort]);
    let job = JobHandle::silent().with_error_resolver(Some(errors));
    let report = copy(
        &DenyOneRead {
            denied: a.clone(),
            list_error: false,
        },
        &[VPath::local(a).unwrap(), VPath::local(b).unwrap()],
        &LocalVfs,
        &VPath::local(dst.path()).unwrap(),
        None,
        &job,
    );
    assert!(report.cancelled);
    assert!(job.is_cancelled());
    assert_eq!(fs::read_dir(dst.path()).unwrap().count(), 0);
}

#[test]
fn error_retry_always_reasks_even_beyond_three_attempts() {
    let src = tempfile::tempdir().unwrap();
    let dst = tempfile::tempdir().unwrap();
    let a = src.path().join("a");
    fs::write(&a, b"bad").unwrap();
    let errors = error_choices(&[
        ErrorDecision::Retry,
        ErrorDecision::Retry,
        ErrorDecision::Retry,
        ErrorDecision::Retry,
        ErrorDecision::Skip,
    ]);
    let job = JobHandle::silent().with_error_resolver(Some(errors.clone()));
    let report = copy(
        &DenyOneRead {
            denied: a.clone(),
            list_error: false,
        },
        &[VPath::local(a).unwrap()],
        &LocalVfs,
        &VPath::local(dst.path()).unwrap(),
        None,
        &job,
    );
    assert_eq!(errors.calls.load(Ordering::SeqCst), 5);
    assert_eq!(report.failed.len(), 1);
    assert!(report.done.is_empty());
    assert_eq!(fs::read_dir(dst.path()).unwrap().count(), 0);
}

#[test]
fn error_abort_on_last_move_rename_is_reported_as_cancelled() {
    let src = tempfile::tempdir().unwrap();
    let file = src.path().join("a");
    fs::write(&file, b"keep source").unwrap();
    let errors = error_choices(&[ErrorDecision::Abort]);
    let job = JobHandle::silent().with_error_resolver(Some(errors.clone()));
    let vfs = LocalVfs;
    let report = move_(
        &vfs,
        &[VPath::local(&file).unwrap()],
        &vfs,
        &VPath::local(src.path().join("missing")).unwrap(),
        None,
        &job,
    );
    assert!(report.cancelled);
    assert_eq!(errors.calls.load(Ordering::SeqCst), 1);
    assert_eq!(fs::read(file).unwrap(), b"keep source");
}

#[test]
fn error_retry_can_recover_a_missing_source() {
    struct Repair;
    impl ErrorResolver for Repair {
        fn resolve(&self, path: &VPath, _: &Error) -> ErrorDecision {
            fs::write(path.path(), b"recovered").unwrap();
            ErrorDecision::Retry
        }
    }
    let src = tempfile::tempdir().unwrap();
    let dst = tempfile::tempdir().unwrap();
    let job = JobHandle::silent().with_error_resolver(Some(Arc::new(Repair)));
    let report = copy_verified(
        &LocalVfs,
        &[VPath::local(src.path().join("a")).unwrap()],
        &LocalVfs,
        &VPath::local(dst.path()).unwrap(),
        None,
        &job,
        VerifyMode::Sha256,
    );
    assert!(report.failed.is_empty());
    assert!(report.verified);
    assert_eq!(fs::read(dst.path().join("a")).unwrap(), b"recovered");
}

#[test]
fn no_error_resolver_preserves_continue_on_failure() {
    let src = tempfile::tempdir().unwrap();
    let dst = tempfile::tempdir().unwrap();
    fs::write(src.path().join("b"), b"good").unwrap();
    let report = copy(
        &LocalVfs,
        &[
            VPath::local(src.path().join("missing")).unwrap(),
            VPath::local(src.path().join("b")).unwrap(),
        ],
        &LocalVfs,
        &VPath::local(dst.path()).unwrap(),
        None,
        &JobHandle::silent().with_error_resolver(None),
    );
    assert_eq!(report.failed.len(), 1);
    assert_eq!(report.done.len(), 1);
    assert!(!report.verified);
}

#[test]
fn listing_item_errors_offer_skip_retry_and_abort() {
    for decision in [
        ErrorDecision::Skip,
        ErrorDecision::Retry,
        ErrorDecision::Abort,
    ] {
        let src = tempfile::tempdir().unwrap();
        let dst = tempfile::tempdir().unwrap();
        let folder = src.path().join("folder");
        fs::create_dir(&folder).unwrap();
        let bad = folder.join("a");
        fs::write(&bad, b"bad").unwrap();
        fs::write(folder.join("b"), b"good").unwrap();
        let errors = error_choices(&[decision, ErrorDecision::Skip]);
        let job = JobHandle::silent().with_error_resolver(Some(errors.clone()));
        let report = copy(
            &DenyOneRead {
                denied: bad,
                list_error: true,
            },
            &[VPath::local(folder).unwrap()],
            &LocalVfs,
            &VPath::local(dst.path()).unwrap(),
            None,
            &job,
        );
        assert_eq!(report.cancelled, decision == ErrorDecision::Abort);
        assert_eq!(
            errors.calls.load(Ordering::SeqCst),
            if decision == ErrorDecision::Retry {
                2
            } else {
                1
            }
        );
        assert_eq!(
            dst.path().join("folder/b").exists(),
            decision != ErrorDecision::Abort
        );
        assert!(!dst.path().join("folder/a").exists());
    }
}

struct DenyOneRead {
    denied: std::path::PathBuf,
    list_error: bool,
}
impl Vfs for DenyOneRead {
    fn list(&self, p: &VPath) -> Result<Vec<Entry>> {
        let mut entries = LocalVfs.list(p)?;
        if self.list_error {
            for entry in &mut entries {
                if p.path().join(&entry.name) == self.denied {
                    entry.error = Some("Zugriff verweigert".into());
                }
            }
        }
        Ok(entries)
    }
    fn stat(&self, p: &VPath) -> Result<Entry> {
        LocalVfs.stat(p)
    }
    fn open_read(&self, p: &VPath) -> Result<Box<dyn Read + Send>> {
        if p.path() == self.denied {
            Err(Error::PermissionDenied(p.path().to_path_buf()))
        } else {
            LocalVfs.open_read(p)
        }
    }
    fn create_write(&self, p: &VPath, m: WriteMode) -> Result<Box<dyn WriteFinish>> {
        LocalVfs.create_write(p, m)
    }
    fn mkdir(&self, p: &VPath) -> Result<()> {
        LocalVfs.mkdir(p)
    }
    fn rename(&self, a: &VPath, b: &VPath, m: ReplaceMode) -> Result<()> {
        LocalVfs.rename(a, b, m)
    }
    fn read_link(&self, p: &VPath) -> Result<String> {
        LocalVfs.read_link(p)
    }
    fn create_symlink(&self, t: &str, p: &VPath) -> Result<()> {
        LocalVfs.create_symlink(t, p)
    }
    fn trash(&self, p: &VPath) -> Result<()> {
        LocalVfs.trash(p)
    }
    fn remove_permanent(&self, p: &VPath) -> Result<()> {
        LocalVfs.remove_permanent(p)
    }
    fn capabilities(&self) -> Caps {
        LocalVfs.capabilities()
    }
}

#[test]
fn forced_copy_move_keeps_failed_part_and_moves_successful_sibling() {
    let src = tempfile::tempdir().unwrap();
    let dst = tempfile::tempdir().unwrap();
    let folder = src.path().join("bundle");
    fs::create_dir(&folder).unwrap();
    let bad = folder.join("a-denied");
    let good = folder.join("b-good");
    fs::write(&bad, b"secret").unwrap();
    fs::write(&good, b"move me").unwrap();
    let vfs = DenyOneRead {
        denied: bad.clone(),
        list_error: false,
    };
    let report = move_with_strategy(
        &vfs,
        &[VPath::local(&folder).unwrap()],
        &LocalVfs,
        &VPath::local(dst.path()).unwrap(),
        None,
        &JobHandle::silent(),
        MoveStrategy::ForceCopy,
    );
    assert!(!report.failed.is_empty());
    assert!(bad.exists());
    assert!(!good.exists());
    assert_eq!(
        fs::read(dst.path().join("bundle/b-good")).unwrap(),
        b"move me"
    );
}

#[derive(Default)]
struct Record(Mutex<Vec<ProgressEvent>>);
impl ProgressSink for Record {
    fn event(&self, event: ProgressEvent) {
        self.0.lock().unwrap().push(event);
    }
}

struct CancelOnBytes(Mutex<Option<JobHandle>>);
impl ProgressSink for CancelOnBytes {
    fn event(&self, event: ProgressEvent) {
        if matches!(event, ProgressEvent::BytesCopied { .. }) {
            if let Some(job) = self.0.lock().unwrap().as_ref() {
                job.cancel();
            }
        }
    }
}

struct RaceCreate {
    target: std::path::PathBuf,
    fired: std::sync::atomic::AtomicBool,
}
impl ProgressSink for RaceCreate {
    fn event(&self, event: ProgressEvent) {
        if matches!(event, ProgressEvent::BytesCopied { .. })
            && !self.fired.swap(true, Ordering::SeqCst)
        {
            fs::write(&self.target, b"racer").unwrap();
        }
    }
}

struct SwapDirectory {
    source_dir: std::path::PathBuf,
    moved_dir: std::path::PathBuf,
    outside: std::path::PathBuf,
    fired: std::sync::atomic::AtomicBool,
}
impl ProgressSink for SwapDirectory {
    fn event(&self, event: ProgressEvent) {
        if matches!(event, ProgressEvent::BytesCopied { .. })
            && !self.fired.swap(true, Ordering::SeqCst)
        {
            fs::rename(&self.source_dir, &self.moved_dir).unwrap();
            #[cfg(unix)]
            std::os::unix::fs::symlink(&self.outside, &self.source_dir).unwrap();
        }
    }
}

#[test]
fn resolver_is_reasked_when_destination_appears_before_commit() {
    let src = tempfile::tempdir().unwrap();
    let dst = tempfile::tempdir().unwrap();
    let target = dst.path().join("data");
    fs::write(src.path().join("data"), b"payload").unwrap();
    let sink = Arc::new(RaceCreate {
        target: target.clone(),
        fired: std::sync::atomic::AtomicBool::new(false),
    });
    let resolver = Choose(Resolution::Skip);
    let report = copy(
        &LocalVfs,
        &[VPath::local(src.path().join("data")).unwrap()],
        &LocalVfs,
        &VPath::local(dst.path()).unwrap(),
        Some(&resolver),
        &JobHandle::new(sink),
    );
    assert_eq!(report.skipped.len(), 1);
    assert_eq!(fs::read(target).unwrap(), b"racer");
}

#[test]
fn unreadable_file_is_collected_while_other_files_copy() {
    #[cfg(unix)]
    {
        if rustix::process::geteuid().is_root() {
            return;
        }
        use std::os::unix::fs::PermissionsExt;
        let src = tempfile::tempdir().unwrap();
        let dst = tempfile::tempdir().unwrap();
        let blocked = src.path().join("blocked");
        fs::write(&blocked, b"private").unwrap();
        fs::set_permissions(&blocked, fs::Permissions::from_mode(0o0)).unwrap();
        fs::write(src.path().join("readable"), b"ok").unwrap();
        let report = copy(
            &LocalVfs,
            &[
                VPath::local(blocked).unwrap(),
                VPath::local(src.path().join("readable")).unwrap(),
            ],
            &LocalVfs,
            &VPath::local(dst.path()).unwrap(),
            None,
            &JobHandle::silent(),
        );
        assert!(!report.failed.is_empty());
        assert_eq!(fs::read(dst.path().join("readable")).unwrap(), b"ok");
    }
}

#[cfg(unix)]
#[test]
fn directory_replaced_by_external_link_is_not_traversed() {
    let src = tempfile::tempdir().unwrap();
    let dst = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    fs::create_dir(src.path().join("branch")).unwrap();
    fs::write(
        src.path().join("branch/trigger"),
        vec![5u8; 2 * 1024 * 1024],
    )
    .unwrap();
    fs::create_dir(src.path().join("branch/victim")).unwrap();
    fs::write(src.path().join("branch/victim/original"), b"inside").unwrap();
    fs::write(outside.path().join("secret"), b"outside").unwrap();
    let sink = Arc::new(SwapDirectory {
        source_dir: src.path().join("branch/victim"),
        moved_dir: src.path().join("branch/saved-victim"),
        outside: outside.path().to_path_buf(),
        fired: std::sync::atomic::AtomicBool::new(false),
    });
    let report = copy(
        &LocalVfs,
        &[VPath::local(src.path()).unwrap()],
        &LocalVfs,
        &VPath::local(dst.path()).unwrap(),
        None,
        &JobHandle::new(sink),
    );
    assert!(!report.failed.is_empty());
    assert!(!dst.path().join("secret").exists());
}

#[cfg(target_os = "linux")]
struct XdgGuard {
    previous_xdg: Option<std::ffi::OsString>,
    previous_home: Option<std::ffi::OsString>,
}
#[cfg(target_os = "linux")]
impl XdgGuard {
    fn set(data_home: &std::path::Path, home: &std::path::Path) -> Self {
        let guard = Self {
            previous_xdg: std::env::var_os("XDG_DATA_HOME"),
            previous_home: std::env::var_os("HOME"),
        };
        std::env::set_var("XDG_DATA_HOME", data_home);
        std::env::set_var("HOME", home);
        guard
    }
}
#[cfg(target_os = "linux")]
impl Drop for XdgGuard {
    fn drop(&mut self) {
        for (key, value) in [
            ("XDG_DATA_HOME", self.previous_xdg.take()),
            ("HOME", self.previous_home.take()),
        ] {
            match value {
                Some(value) => std::env::set_var(key, value),
                None => std::env::remove_var(key),
            }
        }
    }
}

#[cfg(target_os = "linux")]
#[test]
fn restore_from_trash_restores_content_and_never_overwrites() {
    let _lock = crate::vfs::ENV_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().unwrap();
    let data_home = dir.path().join("data-home");
    let home = dir.path().join("home");
    fs::create_dir_all(&data_home).unwrap();
    fs::create_dir_all(&home).unwrap();
    let _env = XdgGuard::set(&data_home, &home);

    let first = dir.path().join("restore-me.txt");
    let second = dir.path().join("collide.txt");
    fs::write(&first, b"first content").unwrap();
    fs::write(&second, b"trashed content").unwrap();
    let first_path = VPath::local(&first).unwrap();
    let second_path = VPath::local(&second).unwrap();
    let trashed = trash_items(
        &LocalVfs,
        &[first_path.clone(), second_path.clone()],
        &JobHandle::silent(),
    );
    assert!(trashed.failed.is_empty(), "{:?}", trashed.failed);
    assert!(!first.exists() && !second.exists());

    let report = restore_from_trash(std::slice::from_ref(&first_path)).unwrap();
    assert_eq!(report.done, vec![first_path]);
    assert_eq!(fs::read(&first).unwrap(), b"first content");

    // A new file at the original location must survive the restore attempt.
    fs::write(&second, b"newer content").unwrap();
    let result = restore_from_trash(std::slice::from_ref(&second_path));
    assert!(result.is_err());
    assert_eq!(fs::read(&second).unwrap(), b"newer content");
    // The trashed copy is still available, nothing was lost.
    assert_eq!(
        fs::read_dir(data_home.join("Trash/files")).unwrap().count(),
        1
    );
}

#[cfg(target_os = "linux")]
#[test]
fn ancestor_swapped_after_open_is_still_read_through_handle() {
    let src = tempfile::tempdir().unwrap();
    let dst = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let branch = src.path().join("branch");
    fs::create_dir(&branch).unwrap();
    fs::write(branch.join("a-trigger"), vec![1u8; 2 * 1024 * 1024]).unwrap();
    fs::write(branch.join("b-file"), b"inside").unwrap();
    fs::create_dir(branch.join("c-dir")).unwrap();
    fs::write(branch.join("c-dir/deep"), b"inside-deep").unwrap();
    fs::write(outside.path().join("b-file"), b"outside").unwrap();
    fs::create_dir(outside.path().join("c-dir")).unwrap();
    fs::write(outside.path().join("c-dir/deep"), b"outside-deep").unwrap();
    // Fires inside the first file of `branch`, i.e. after `branch` was opened.
    let sink = Arc::new(SwapDirectory {
        source_dir: branch.clone(),
        moved_dir: src.path().join("saved-branch"),
        outside: outside.path().to_path_buf(),
        fired: std::sync::atomic::AtomicBool::new(false),
    });
    let report = copy(
        &LocalVfs,
        &[VPath::local(&branch).unwrap()],
        &LocalVfs,
        &VPath::local(dst.path()).unwrap(),
        None,
        &JobHandle::new(sink),
    );
    assert!(report.failed.is_empty(), "{:?}", report.failed);
    assert!(fs::symlink_metadata(&branch)
        .unwrap()
        .file_type()
        .is_symlink());
    assert_eq!(
        fs::read(dst.path().join("branch/b-file")).unwrap(),
        b"inside"
    );
    assert_eq!(
        fs::read(dst.path().join("branch/c-dir/deep")).unwrap(),
        b"inside-deep"
    );
}

struct SwapFile {
    file: std::path::PathBuf,
    outside_file: std::path::PathBuf,
    fired: std::sync::atomic::AtomicBool,
}
impl ProgressSink for SwapFile {
    fn event(&self, event: ProgressEvent) {
        if matches!(event, ProgressEvent::BytesCopied { .. })
            && !self.fired.swap(true, Ordering::SeqCst)
        {
            fs::remove_file(&self.file).unwrap();
            #[cfg(unix)]
            std::os::unix::fs::symlink(&self.outside_file, &self.file).unwrap();
        }
    }
}

#[cfg(unix)]
#[test]
fn file_replaced_by_external_link_after_open_is_not_copied() {
    let src = tempfile::tempdir().unwrap();
    let dst = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let folder = src.path().join("folder");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("a-trigger"), vec![1u8; 2 * 1024 * 1024]).unwrap();
    fs::write(folder.join("b-file"), b"inside").unwrap();
    fs::write(outside.path().join("secret"), b"outside").unwrap();
    let sink = Arc::new(SwapFile {
        file: folder.join("b-file"),
        outside_file: outside.path().join("secret"),
        fired: std::sync::atomic::AtomicBool::new(false),
    });
    let report = copy(
        &LocalVfs,
        &[VPath::local(&folder).unwrap()],
        &LocalVfs,
        &VPath::local(dst.path()).unwrap(),
        None,
        &JobHandle::new(sink),
    );
    assert!(!report.failed.is_empty());
    let copied = dst.path().join("folder/b-file");
    assert!(fs::read(&copied).map_or(true, |content| content != b"outside"));
}

#[cfg(unix)]
#[test]
fn copied_relative_link_target_is_unchanged() {
    let src = tempfile::tempdir().unwrap();
    let dst = tempfile::tempdir().unwrap();
    fs::create_dir(src.path().join("tree")).unwrap();
    std::os::unix::fs::symlink("../dualfile-no-such-target", src.path().join("tree/link")).unwrap();
    let report = copy(
        &LocalVfs,
        &[VPath::local(src.path().join("tree/link")).unwrap()],
        &LocalVfs,
        &VPath::local(dst.path()).unwrap(),
        None,
        &JobHandle::silent(),
    );
    assert!(report.failed.is_empty());
    assert_eq!(
        fs::read_link(dst.path().join("link")).unwrap(),
        std::path::PathBuf::from("../dualfile-no-such-target")
    );
}

#[test]
fn missing_resolver_never_overwrites_existing_file() {
    let src = tempfile::tempdir().unwrap();
    let dst = tempfile::tempdir().unwrap();
    fs::write(src.path().join("f"), b"source").unwrap();
    fs::write(dst.path().join("f"), b"keep").unwrap();
    let report = copy(
        &LocalVfs,
        &[VPath::local(src.path().join("f")).unwrap()],
        &LocalVfs,
        &VPath::local(dst.path()).unwrap(),
        None,
        &JobHandle::silent(),
    );
    assert_eq!(report.skipped.len(), 1);
    assert_eq!(fs::read(dst.path().join("f")).unwrap(), b"keep");
}

#[test]
fn invalid_delete_token_does_not_remove_any_item() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("data");
    fs::write(&path, b"stay").unwrap();
    let vpath = VPath::local(&path).unwrap();
    let plan = plan_delete(&LocalVfs, std::slice::from_ref(&vpath));
    let report = delete_permanent(
        &LocalVfs,
        &plan,
        plan.token.wrapping_add(1),
        &JobHandle::silent(),
    );
    assert_eq!(report.done.len(), 0);
    assert!(!report.failed.is_empty());
    assert_eq!(fs::read(path).unwrap(), b"stay");
}

#[test]
fn cancelling_during_copy_leaves_no_part_file() {
    let src = tempfile::tempdir().unwrap();
    let dst = tempfile::tempdir().unwrap();
    fs::write(src.path().join("big"), vec![1u8; 4 * 1024 * 1024]).unwrap();
    let sink = Arc::new(CancelOnBytes(Mutex::new(None)));
    let job = JobHandle::new(sink.clone());
    *sink.0.lock().unwrap() = Some(job.clone());
    let report = copy(
        &LocalVfs,
        &[VPath::local(src.path().join("big")).unwrap()],
        &LocalVfs,
        &VPath::local(dst.path()).unwrap(),
        None,
        &job,
    );
    assert!(report.cancelled);
    assert!(!dst.path().join("big").exists());
    assert!(fs::read_dir(dst.path()).unwrap().all(|entry| !entry
        .unwrap()
        .file_name()
        .to_string_lossy()
        .contains("dualfile-part")));
}

#[test]
fn delete_stops_after_cancellation_and_collects_missing_entry_error() {
    let dir = tempfile::tempdir().unwrap();
    let first = dir.path().join("a");
    let second = dir.path().join("b");
    fs::write(&first, b"a").unwrap();
    fs::write(&second, b"b").unwrap();
    let a = VPath::local(&first).unwrap();
    let b = VPath::local(&second).unwrap();
    let plan = plan_delete(&LocalVfs, &[a.clone(), b.clone()]);
    let job = JobHandle::silent();
    job.cancel();
    let report = delete_permanent(&LocalVfs, &plan, plan.token, &job);
    assert!(report.cancelled);
    assert!(first.exists() && second.exists());
    fs::remove_file(&first).unwrap();
    let partial = delete_permanent(&LocalVfs, &plan, plan.token, &JobHandle::silent());
    assert!(!partial.failed.is_empty());
    assert!(!second.exists());
}

#[test]
fn fifty_megabyte_copy_emits_monotonic_block_progress() {
    let src = tempfile::tempdir().unwrap();
    let dst = tempfile::tempdir().unwrap();
    let content = vec![7u8; 50 * 1024 * 1024];
    fs::write(src.path().join("large"), &content).unwrap();
    let record = Arc::new(Record::default());
    let job = JobHandle::new(record.clone());
    let report = copy(
        &LocalVfs,
        &[VPath::local(src.path().join("large")).unwrap()],
        &LocalVfs,
        &VPath::local(dst.path()).unwrap(),
        None,
        &job,
    );
    assert!(report.failed.is_empty());
    assert_eq!(
        fs::metadata(dst.path().join("large")).unwrap().len(),
        content.len() as u64
    );
    let totals: Vec<_> = record
        .0
        .lock()
        .unwrap()
        .iter()
        .filter_map(|event| match event {
            ProgressEvent::BytesCopied { bytes, .. } => Some(*bytes),
            _ => None,
        })
        .collect();
    assert!(totals.len() >= 50);
    assert!(totals.windows(2).all(|pair| pair[0] < pair[1]));
}

#[test]
fn copy_rejects_destination_inside_source() {
    let root = tempfile::tempdir().unwrap();
    fs::create_dir(root.path().join("source")).unwrap();
    fs::create_dir(root.path().join("source/inside")).unwrap();
    let src = VPath::local(root.path().join("source")).unwrap();
    let dst = VPath::local(root.path().join("source/inside")).unwrap();
    let result = copy(
        &LocalVfs,
        &[src],
        &LocalVfs,
        &dst,
        None,
        &JobHandle::silent(),
    );
    assert!(matches!(result.failed[0].1, Error::DestinationInsideSource));
}

#[test]
fn duplicate_creates_free_copy_names_and_never_overwrites() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    fs::write(dir.join("foto.jpg"), "orig").unwrap();
    fs::write(dir.join("foto_copy.jpg"), "vorhanden").unwrap();
    fs::write(dir.join("a.tar.gz"), "tar").unwrap();
    fs::create_dir_all(dir.join("ordner/sub")).unwrap();
    fs::write(dir.join("ordner/sub/x.txt"), "x").unwrap();
    let sources: Vec<VPath> = ["foto.jpg", "a.tar.gz", "ordner"]
        .iter()
        .map(|n| VPath::local(dir.join(n)).unwrap())
        .collect();
    let report = duplicate(&LocalVfs, &sources, &JobHandle::silent());
    assert!(report.failed.is_empty(), "{:?}", report.failed);
    assert_eq!(
        fs::read_to_string(dir.join("foto_copy.jpg")).unwrap(),
        "vorhanden"
    );
    assert_eq!(
        fs::read_to_string(dir.join("foto_copy2.jpg")).unwrap(),
        "orig"
    );
    assert_eq!(
        fs::read_to_string(dir.join("a_copy.tar.gz")).unwrap(),
        "tar"
    );
    assert_eq!(
        fs::read_to_string(dir.join("ordner_copy/sub/x.txt")).unwrap(),
        "x"
    );
    // Created covers the copied items (folder contents included), roots are among them.
    for name in ["foto_copy2.jpg", "a_copy.tar.gz", "ordner_copy"] {
        assert!(
            report
                .created
                .iter()
                .any(|(_, t)| t.path() == dir.join(name)),
            "{name}"
        );
    }
    // A second round counts further and leaves the first copies alone.
    let again = duplicate(&LocalVfs, &sources, &JobHandle::silent());
    assert!(again.failed.is_empty());
    assert!(dir.join("foto_copy3.jpg").exists());
    assert!(dir.join("a_copy2.tar.gz").exists());
    assert!(dir.join("ordner_copy2/sub/x.txt").exists());
    assert_eq!(fs::read_to_string(dir.join("foto.jpg")).unwrap(), "orig");
}

#[test]
fn duplicate_stops_with_the_error_when_the_name_probe_fails() {
    // Source stat works, every later probe fails (connection lost): no endless counting.
    struct LostAfterSource {
        calls: std::sync::atomic::AtomicUsize,
    }
    impl Vfs for LostAfterSource {
        fn list(&self, p: &VPath) -> Result<Vec<Entry>> {
            LocalVfs.list(p)
        }
        fn stat(&self, p: &VPath) -> Result<Entry> {
            if self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
                LocalVfs.stat(p)
            } else {
                Err(Error::Disconnected)
            }
        }
        fn open_read(&self, p: &VPath) -> Result<Box<dyn Read + Send>> {
            LocalVfs.open_read(p)
        }
        fn create_write(&self, p: &VPath, m: WriteMode) -> Result<Box<dyn WriteFinish>> {
            LocalVfs.create_write(p, m)
        }
        fn mkdir(&self, p: &VPath) -> Result<()> {
            LocalVfs.mkdir(p)
        }
        fn rename(&self, a: &VPath, b: &VPath, m: ReplaceMode) -> Result<()> {
            LocalVfs.rename(a, b, m)
        }
        fn read_link(&self, p: &VPath) -> Result<String> {
            LocalVfs.read_link(p)
        }
        fn create_symlink(&self, t: &str, p: &VPath) -> Result<()> {
            LocalVfs.create_symlink(t, p)
        }
        fn trash(&self, p: &VPath) -> Result<()> {
            LocalVfs.trash(p)
        }
        fn remove_permanent(&self, p: &VPath) -> Result<()> {
            LocalVfs.remove_permanent(p)
        }
        fn capabilities(&self) -> Caps {
            LocalVfs.capabilities()
        }
    }
    let root = tempfile::tempdir().unwrap();
    fs::write(root.path().join("a.txt"), "x").unwrap();
    let vfs = LostAfterSource { calls: 0.into() };
    let src = VPath::local(root.path().join("a.txt")).unwrap();
    let report = duplicate(&vfs, &[src], &JobHandle::silent());
    assert_eq!(report.failed.len(), 1);
    assert!(matches!(report.failed[0].1, Error::Disconnected));
    // One source stat plus exactly one failing probe, not a counting loop.
    assert_eq!(vfs.calls.load(std::sync::atomic::Ordering::SeqCst), 2);
    assert!(!root.path().join("a_copy.txt").exists());
}
#[test]
fn duplicate_of_a_missing_source_is_reported() {
    let root = tempfile::tempdir().unwrap();
    let src = VPath::local(root.path().join("weg.txt")).unwrap();
    let report = duplicate(&LocalVfs, &[src], &JobHandle::silent());
    assert_eq!(report.failed.len(), 1);
}

#[cfg(unix)]
#[test]
fn copy_detects_same_directory_through_symlink() {
    let root = tempfile::tempdir().unwrap();
    fs::create_dir(root.path().join("real")).unwrap();
    std::os::unix::fs::symlink("real", root.path().join("alias")).unwrap();
    let src = VPath::local(root.path().join("real")).unwrap();
    let dst = VPath::local(root.path().join("alias")).unwrap();
    let report = copy(
        &LocalVfs,
        &[src],
        &LocalVfs,
        &dst,
        None,
        &JobHandle::silent(),
    );
    assert!(matches!(report.failed[0].1, Error::SameFile));
}

#[cfg(unix)]
#[test]
fn copy_keeps_parent_cycle_as_link() {
    let src_root = tempfile::tempdir().unwrap();
    let dst_root = tempfile::tempdir().unwrap();
    fs::create_dir(src_root.path().join("tree")).unwrap();
    std::os::unix::fs::symlink("..", src_root.path().join("tree/up")).unwrap();
    let report = copy(
        &LocalVfs,
        &[VPath::local(src_root.path().join("tree")).unwrap()],
        &LocalVfs,
        &VPath::local(dst_root.path()).unwrap(),
        None,
        &JobHandle::silent(),
    );
    assert!(report.failed.is_empty());
    assert_eq!(
        fs::read_link(dst_root.path().join("tree/up")).unwrap(),
        std::path::PathBuf::from("..")
    );
}

#[test]
fn conflicts_handle_all_resolutions() {
    for (resolution, expected) in [
        (Resolution::Skip, "old"),
        (Resolution::KeepBoth, "new"),
        (Resolution::SkipAll, "old"),
        (Resolution::KeepBothAll, "new"),
    ] {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        fs::write(a.path().join("f"), b"new").unwrap();
        fs::write(b.path().join("f"), b"old").unwrap();
        let pick = Choose(resolution);
        let result = copy(
            &LocalVfs,
            &[VPath::local(a.path().join("f")).unwrap()],
            &LocalVfs,
            &VPath::local(b.path()).unwrap(),
            Some(&pick),
            &JobHandle::silent(),
        );
        assert!(result.failed.is_empty());
        let actual = if expected == "new" {
            fs::read(b.path().join("f (2)")).unwrap()
        } else {
            fs::read(b.path().join("f")).unwrap()
        };
        assert_eq!(actual, expected.as_bytes());
    }
    for resolution in [
        Resolution::Cancel,
        Resolution::Overwrite,
        Resolution::OverwriteAll,
    ] {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        fs::write(a.path().join("f"), b"new").unwrap();
        fs::write(b.path().join("f"), b"old").unwrap();
        let pick = Choose(resolution);
        let result = copy(
            &LocalVfs,
            &[VPath::local(a.path().join("f")).unwrap()],
            &LocalVfs,
            &VPath::local(b.path()).unwrap(),
            Some(&pick),
            &JobHandle::silent(),
        );
        if resolution == Resolution::Cancel {
            assert!(result.cancelled);
            assert_eq!(fs::read(b.path().join("f")).unwrap(), b"old");
        } else {
            assert_eq!(fs::read(b.path().join("f")).unwrap(), b"new");
        }
    }
}

#[test]
fn directory_conflict_merges_children() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    fs::create_dir(a.path().join("folder")).unwrap();
    fs::create_dir(b.path().join("folder")).unwrap();
    fs::write(a.path().join("folder/a"), b"a").unwrap();
    fs::write(b.path().join("folder/b"), b"b").unwrap();
    let report = copy(
        &LocalVfs,
        &[VPath::local(a.path().join("folder")).unwrap()],
        &LocalVfs,
        &VPath::local(b.path()).unwrap(),
        None,
        &JobHandle::silent(),
    );
    assert!(report.failed.is_empty());
    assert_eq!(fs::read(b.path().join("folder/a")).unwrap(), b"a");
    assert_eq!(fs::read(b.path().join("folder/b")).unwrap(), b"b");
}

#[test]
fn forced_copy_move_preserves_source_on_conflict_skip() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    fs::write(a.path().join("f"), b"source").unwrap();
    fs::write(b.path().join("f"), b"destination").unwrap();
    let choose = Choose(Resolution::Skip);
    let report = move_with_strategy(
        &LocalVfs,
        &[VPath::local(a.path().join("f")).unwrap()],
        &LocalVfs,
        &VPath::local(b.path()).unwrap(),
        Some(&choose),
        &JobHandle::silent(),
        MoveStrategy::ForceCopy,
    );
    assert!(a.path().join("f").exists());
    assert_eq!(fs::read(b.path().join("f")).unwrap(), b"destination");
    assert_eq!(report.skipped.len(), 1);
}

#[test]
fn directory_move_keeps_skipped_child_and_moves_successful_sibling() {
    for strategy in [MoveStrategy::Auto, MoveStrategy::ForceCopy] {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        fs::create_dir_all(a.path().join("folder/nested")).unwrap();
        fs::create_dir_all(b.path().join("folder/nested")).unwrap();
        fs::write(a.path().join("folder/nested/skip"), b"source").unwrap();
        fs::write(b.path().join("folder/nested/skip"), b"destination").unwrap();
        fs::write(a.path().join("folder/move"), b"copied").unwrap();
        let skipped = VPath::local(a.path().join("folder/nested/skip")).unwrap();
        let job = JobHandle::silent();
        assert_ne!(job.verify, VerifyMode::Sha256);
        let report = move_with_strategy(
            &LocalVfs,
            &[VPath::local(a.path().join("folder")).unwrap()],
            &LocalVfs,
            &VPath::local(b.path()).unwrap(),
            Some(&Choose(Resolution::Skip)),
            &job,
            strategy,
        );
        assert!(report.failed.is_empty(), "{:?}", report.failed);
        assert_eq!(report.skipped, vec![skipped]);
        assert_eq!(
            fs::read(a.path().join("folder/nested/skip")).unwrap(),
            b"source"
        );
        assert_eq!(
            fs::read(b.path().join("folder/nested/skip")).unwrap(),
            b"destination"
        );
        assert_eq!(fs::read(b.path().join("folder/move")).unwrap(), b"copied");
        assert!(!a.path().join("folder/move").exists());
    }
}

#[test]
fn directory_move_cancel_keeps_entire_source_tree() {
    for strategy in [MoveStrategy::Auto, MoveStrategy::ForceCopy] {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        fs::create_dir_all(a.path().join("folder/nested")).unwrap();
        fs::create_dir_all(b.path().join("folder/nested")).unwrap();
        fs::write(a.path().join("folder/nested/clash"), b"source").unwrap();
        fs::write(b.path().join("folder/nested/clash"), b"destination").unwrap();
        fs::write(a.path().join("folder/other"), b"other").unwrap();
        let job = JobHandle::silent();
        assert_ne!(job.verify, VerifyMode::Sha256);
        let report = move_with_strategy(
            &LocalVfs,
            &[VPath::local(a.path().join("folder")).unwrap()],
            &LocalVfs,
            &VPath::local(b.path()).unwrap(),
            Some(&Choose(Resolution::Cancel)),
            &job,
            strategy,
        );
        assert!(report.cancelled);
        assert_eq!(
            fs::read(a.path().join("folder/nested/clash")).unwrap(),
            b"source"
        );
        assert_eq!(fs::read(a.path().join("folder/other")).unwrap(), b"other");
        assert_eq!(
            fs::read(b.path().join("folder/nested/clash")).unwrap(),
            b"destination"
        );
    }
}

#[test]
fn same_device_move_keeps_inode() {
    use std::os::unix::fs::MetadataExt;
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    let source = a.path().join("item");
    fs::write(&source, b"same inode").unwrap();
    let before = fs::metadata(&source).unwrap().ino();
    let report = move_(
        &LocalVfs,
        &[VPath::local(&source).unwrap()],
        &LocalVfs,
        &VPath::local(b.path()).unwrap(),
        None,
        &JobHandle::silent(),
    );
    assert!(report.failed.is_empty());
    assert_eq!(fs::metadata(b.path().join("item")).unwrap().ino(), before);
    assert!(!source.exists());
}

#[test]
fn forced_copy_move_copies_then_removes_source() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    let source = a.path().join("item");
    fs::write(&source, b"copied").unwrap();
    let report = move_with_strategy(
        &LocalVfs,
        &[VPath::local(&source).unwrap()],
        &LocalVfs,
        &VPath::local(b.path()).unwrap(),
        None,
        &JobHandle::silent(),
        MoveStrategy::ForceCopy,
    );
    assert!(report.failed.is_empty());
    assert!(!source.exists());
    assert_eq!(fs::read(b.path().join("item")).unwrap(), b"copied");
}

#[test]
fn file_directory_conflict_never_overwrites() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    fs::write(a.path().join("same"), b"file").unwrap();
    fs::create_dir(b.path().join("same")).unwrap();
    let overwrite = Choose(Resolution::Overwrite);
    let report = copy(
        &LocalVfs,
        &[VPath::local(a.path().join("same")).unwrap()],
        &LocalVfs,
        &VPath::local(b.path()).unwrap(),
        Some(&overwrite),
        &JobHandle::silent(),
    );
    assert!(!report.failed.is_empty());
    assert!(b.path().join("same").is_dir());
}

#[test]
fn move_conflict_skip_keeps_both_sources_and_destination() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    fs::write(a.path().join("f"), b"source").unwrap();
    fs::write(b.path().join("f"), b"dest").unwrap();
    let pick = Choose(Resolution::Skip);
    let report = move_(
        &LocalVfs,
        &[VPath::local(a.path().join("f")).unwrap()],
        &LocalVfs,
        &VPath::local(b.path()).unwrap(),
        Some(&pick),
        &JobHandle::silent(),
    );
    assert_eq!(report.skipped.len(), 1);
    assert_eq!(fs::read(a.path().join("f")).unwrap(), b"source");
    assert_eq!(fs::read(b.path().join("f")).unwrap(), b"dest");
}

#[test]
fn delete_plan_counts_link_without_following_it() {
    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("safe"), b"1234").unwrap();
    std::os::unix::fs::symlink(outside.path(), dir.path().join("link")).unwrap();
    let link = VPath::local(dir.path().join("link")).unwrap();
    let plan = plan_delete(&LocalVfs, std::slice::from_ref(&link));
    assert_eq!(plan.links, 1);
    assert_eq!(plan.dirs, 0);
    assert_eq!(plan.files, 0);
    let removed = delete_permanent(&LocalVfs, &plan, plan.token, &JobHandle::silent());
    assert!(removed.failed.is_empty());
    assert!(outside.path().join("safe").exists());
}

#[test]
fn trash_unsupported_is_reported_without_deleting_source() {
    struct NoTrash(LocalVfs);
    impl Vfs for NoTrash {
        fn list(&self, p: &VPath) -> Result<Vec<Entry>> {
            self.0.list(p)
        }
        fn stat(&self, p: &VPath) -> Result<Entry> {
            self.0.stat(p)
        }
        fn open_read(&self, p: &VPath) -> Result<Box<dyn Read + Send>> {
            self.0.open_read(p)
        }
        fn create_write(
            &self,
            p: &VPath,
            m: WriteMode,
        ) -> Result<Box<dyn crate::vfs::WriteFinish>> {
            self.0.create_write(p, m)
        }
        fn mkdir(&self, p: &VPath) -> Result<()> {
            self.0.mkdir(p)
        }
        fn rename(&self, a: &VPath, b: &VPath, m: ReplaceMode) -> Result<()> {
            self.0.rename(a, b, m)
        }
        fn read_link(&self, p: &VPath) -> Result<String> {
            self.0.read_link(p)
        }
        fn create_symlink(&self, t: &str, p: &VPath) -> Result<()> {
            self.0.create_symlink(t, p)
        }
        fn trash(&self, _: &VPath) -> Result<()> {
            Err(Error::Unsupported("Papierkorb"))
        }
        fn remove_permanent(&self, p: &VPath) -> Result<()> {
            self.0.remove_permanent(p)
        }
        fn capabilities(&self) -> crate::vfs::Caps {
            self.0.capabilities()
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("stay");
    fs::write(&path, b"safe").unwrap();
    let item = VPath::local(&path).unwrap();
    let report = trash_items(&NoTrash(LocalVfs), &[item], &JobHandle::silent());
    assert!(matches!(report.failed[0].1, Error::Unsupported(_)));
    assert!(path.exists());
}

#[test]
fn recursive_copy_keeps_empty_directories_and_links() {
    let src_root = tempfile::tempdir().unwrap();
    let dst_root = tempfile::tempdir().unwrap();
    fs::create_dir(src_root.path().join("tree")).unwrap();
    fs::create_dir(src_root.path().join("tree/empty")).unwrap();
    fs::write(src_root.path().join("tree/file"), b"payload").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink("../file", src_root.path().join("tree/link")).unwrap();
    let src = VPath::local(src_root.path().join("tree")).unwrap();
    let dst = VPath::local(dst_root.path()).unwrap();
    let report = copy(
        &LocalVfs,
        &[src],
        &LocalVfs,
        &dst,
        None,
        &JobHandle::silent(),
    );
    assert!(
        report.failed.is_empty(),
        "{:?}",
        report
            .failed
            .iter()
            .map(|e| e.1.to_string())
            .collect::<Vec<_>>()
    );
    assert!(dst_root.path().join("tree/empty").is_dir());
    assert_eq!(
        fs::read(dst_root.path().join("tree/file")).unwrap(),
        b"payload"
    );
    #[cfg(unix)]
    {
        assert_eq!(
            fs::read_link(dst_root.path().join("tree/link"))
                .unwrap()
                .to_string_lossy(),
            "../file"
        );
    }
}

#[test]
fn conflicts_default_to_skip_and_keep_both_is_distinct() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    fs::write(a.path().join("x"), b"new").unwrap();
    fs::write(b.path().join("x"), b"old").unwrap();
    let source = VPath::local(a.path().join("x")).unwrap();
    let dest = VPath::local(b.path()).unwrap();
    let report = copy(
        &LocalVfs,
        std::slice::from_ref(&source),
        &LocalVfs,
        &dest,
        None,
        &JobHandle::silent(),
    );
    assert_eq!(report.skipped.len(), 1);
    assert_eq!(fs::read(b.path().join("x")).unwrap(), b"old");
    let keep = Choose(Resolution::KeepBoth);
    let report = copy(
        &LocalVfs,
        &[source],
        &LocalVfs,
        &dest,
        Some(&keep),
        &JobHandle::silent(),
    );
    assert!(report.failed.is_empty());
    assert_eq!(fs::read(b.path().join("x (2)")).unwrap(), b"new");
}

#[test]
fn delete_requires_plan_token_and_removes_tree_bottom_up() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("folder");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("f"), b"abc").unwrap();
    let root = VPath::local(&folder).unwrap();
    let plan = plan_delete(&LocalVfs, std::slice::from_ref(&root));
    assert_eq!((plan.files, plan.dirs, plan.bytes), (1, 1, 3));
    let wrong = delete_permanent(
        &LocalVfs,
        &plan,
        plan.token.wrapping_add(1),
        &JobHandle::silent(),
    );
    assert_eq!(wrong.done.len(), 0);
    assert!(folder.exists());
    let report = delete_permanent(&LocalVfs, &plan, plan.token, &JobHandle::silent());
    assert!(report.failed.is_empty());
    assert!(!folder.exists());
}

fn failed_with_changed(report: &OpReport, path: &std::path::Path) -> bool {
    report
        .failed
        .iter()
        .any(|(p, e)| p.path() == path && matches!(e, Error::ChangedSincePlan(_)))
}

#[test]
fn delete_unchanged_tree_is_removed_completely() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    fs::create_dir_all(root.join("a/b")).unwrap();
    fs::write(root.join("a/b/f"), b"1").unwrap();
    fs::write(root.join("g"), b"22").unwrap();
    std::os::unix::fs::symlink("g", root.join("l")).unwrap();
    let plan = plan_delete(&LocalVfs, &[VPath::local(&root).unwrap()]);
    assert!(!plan.incomplete);
    let report = delete_permanent(&LocalVfs, &plan, plan.token, &JobHandle::silent());
    assert!(report.failed.is_empty());
    assert_eq!(report.done.len(), 6);
    assert!(!root.exists());
}

#[test]
fn delete_does_not_touch_folder_replaced_by_link_after_planning() {
    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("keep"), b"data").unwrap();
    let root = dir.path().join("root");
    fs::create_dir_all(root.join("sub")).unwrap();
    fs::write(root.join("sub/keep"), b"data").unwrap();
    let plan = plan_delete(&LocalVfs, &[VPath::local(&root).unwrap()]);
    fs::remove_dir_all(root.join("sub")).unwrap();
    std::os::unix::fs::symlink(outside.path(), root.join("sub")).unwrap();
    let report = delete_permanent(&LocalVfs, &plan, plan.token, &JobHandle::silent());
    assert!(failed_with_changed(&report, &root.join("sub")));
    assert!(failed_with_changed(&report, &root.join("sub/keep")));
    assert_eq!(fs::read(outside.path().join("keep")).unwrap(), b"data");
    assert!(fs::symlink_metadata(root.join("sub"))
        .unwrap()
        .file_type()
        .is_symlink());
    assert!(root.exists());
}

#[test]
fn delete_does_not_remove_file_replaced_by_another_file() {
    let dir = tempfile::tempdir().unwrap();
    let f = dir.path().join("f");
    fs::write(&f, b"old").unwrap();
    let plan = plan_delete(&LocalVfs, &[VPath::local(&f).unwrap()]);
    // A second file keeps the old inode alive, so the new one cannot reuse it.
    let parked = dir.path().join("parked");
    fs::rename(&f, &parked).unwrap();
    fs::write(&f, b"new").unwrap();
    let report = delete_permanent(&LocalVfs, &plan, plan.token, &JobHandle::silent());
    assert!(failed_with_changed(&report, &f));
    assert_eq!(fs::read(&f).unwrap(), b"new");
    assert!(report.done.is_empty());
}

#[test]
fn delete_keeps_folder_with_content_added_after_planning() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    fs::create_dir(&root).unwrap();
    fs::write(root.join("planned"), b"1").unwrap();
    let plan = plan_delete(&LocalVfs, &[VPath::local(&root).unwrap()]);
    fs::write(root.join("added"), b"new").unwrap();
    let report = delete_permanent(&LocalVfs, &plan, plan.token, &JobHandle::silent());
    assert!(!root.join("planned").exists());
    assert_eq!(fs::read(root.join("added")).unwrap(), b"new");
    assert!(root.exists());
    assert!(report
        .failed
        .iter()
        .any(|(p, e)| p.path() == root && matches!(e, Error::DirectoryNotEmpty(_))));
}

#[test]
fn delete_plan_depth_limit_marks_incomplete_and_delete_refuses() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("d0");
    fs::create_dir_all(root.join("d1/d2/d3")).unwrap();
    fs::write(root.join("d1/d2/d3/f"), b"x").unwrap();
    let items = [VPath::local(&root).unwrap()];
    let ok = plan_delete_limited(&LocalVfs, &items, &JobHandle::silent(), 4, 100);
    assert!(!ok.incomplete);
    let plan = plan_delete_limited(&LocalVfs, &items, &JobHandle::silent(), 3, 100);
    assert!(plan.incomplete);
    let report = delete_permanent(&LocalVfs, &plan, plan.token, &JobHandle::silent());
    assert!(report.done.is_empty());
    assert!(report
        .failed
        .iter()
        .any(|(_, e)| matches!(e, Error::IncompletePlan)));
    assert!(root.join("d1/d2/d3/f").exists());
}

#[test]
fn delete_plan_entry_limit_marks_incomplete_and_delete_refuses() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    fs::create_dir(&root).unwrap();
    for n in 0..10 {
        fs::write(root.join(format!("f{n}")), b"x").unwrap();
    }
    let items = [VPath::local(&root).unwrap()];
    let plan = plan_delete_limited(&LocalVfs, &items, &JobHandle::silent(), 10, 5);
    assert!(plan.incomplete);
    let report = delete_permanent(&LocalVfs, &plan, plan.token, &JobHandle::silent());
    assert!(report.done.is_empty());
    assert_eq!(fs::read_dir(&root).unwrap().count(), 10);
    let full = plan_delete_limited(&LocalVfs, &items, &JobHandle::silent(), 10, 11);
    assert!(!full.incomplete);
}

#[test]
fn cancelling_delete_planning_gives_unexecutable_plan() {
    let dir = tempfile::tempdir().unwrap();
    let f = dir.path().join("f");
    fs::write(&f, b"x").unwrap();
    let job = JobHandle::silent();
    job.cancel();
    let plan = plan_delete_cancellable(&LocalVfs, &[VPath::local(&f).unwrap()], &job);
    assert!(plan.incomplete);
    let report = delete_permanent(&LocalVfs, &plan, plan.token, &JobHandle::silent());
    assert!(report.done.is_empty());
    assert!(f.exists());
}

#[test]
fn rename_and_create_directory_validate_names() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("old");
    fs::write(&file, b"x").unwrap();
    let old = VPath::local(&file).unwrap();
    let renamed = rename_entry(&LocalVfs, &old, "new").unwrap();
    assert_eq!(renamed.old, old);
    assert_eq!(renamed.new.path(), dir.path().join("new"));
    assert!(rename_entry(&LocalVfs, &renamed.new, "../bad").is_err());
    let parent = VPath::local(dir.path()).unwrap();
    let made = make_dir(&LocalVfs, &parent, "folder").unwrap();
    assert!(made.path().is_dir());
    assert!(matches!(
        make_dir(&LocalVfs, &parent, "folder"),
        Err(Error::Exists(_))
    ));
}

#[test]
fn make_file_creates_empty_file_and_never_replaces() {
    let dir = tempfile::tempdir().unwrap();
    let parent = VPath::local(dir.path()).unwrap();
    let made = make_file(&LocalVfs, &parent, "neu.txt").unwrap();
    assert_eq!(made.path(), dir.path().join("neu.txt"));
    assert_eq!(fs::metadata(made.path()).unwrap().len(), 0);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(made.path()).unwrap().permissions().mode();
        assert_eq!(mode & 0o111, 0, "no execute bit");
    }
    // An existing file keeps its content.
    fs::write(dir.path().join("alt.txt"), b"inhalt").unwrap();
    assert!(matches!(
        make_file(&LocalVfs, &parent, "alt.txt"),
        Err(Error::Exists(_))
    ));
    assert_eq!(fs::read(dir.path().join("alt.txt")).unwrap(), b"inhalt");
    // An existing folder of that name is not replaced either.
    fs::create_dir(dir.path().join("ordner")).unwrap();
    assert!(matches!(
        make_file(&LocalVfs, &parent, "ordner"),
        Err(Error::Exists(_))
    ));
    assert!(dir.path().join("ordner").is_dir());
    // Invalid names are refused and leave nothing behind.
    for bad in ["", "  ", ".", "..", "a/b", "a\0b"] {
        assert!(
            matches!(
                make_file(&LocalVfs, &parent, bad),
                Err(Error::InvalidName(_))
            ),
            "{bad:?}"
        );
    }
    let names: std::collections::BTreeSet<_> = fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        names,
        ["alt.txt", "neu.txt", "ordner"]
            .into_iter()
            .map(String::from)
            .collect()
    );
}

#[cfg(unix)]
mod preserve {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    fn y2001() -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(978_307_200)
    }
    fn set_time(p: &std::path::Path, t: SystemTime) {
        fs::File::open(p).unwrap().set_modified(t).unwrap();
    }
    fn set_mode(p: &std::path::Path, mode: u32) {
        fs::set_permissions(p, fs::Permissions::from_mode(mode)).unwrap();
    }
    fn mode(p: &std::path::Path) -> u32 {
        fs::metadata(p).unwrap().permissions().mode() & 0o777
    }
    fn mtime(p: &std::path::Path) -> SystemTime {
        fs::metadata(p).unwrap().modified().unwrap()
    }
    fn run(src: &std::path::Path, dst: &std::path::Path) -> OpReport {
        copy(
            &LocalVfs,
            &[VPath::local(src).unwrap()],
            &LocalVfs,
            &VPath::local(dst).unwrap(),
            None,
            &JobHandle::silent(),
        )
    }

    /// Local Vfs whose `set_metadata` always fails with the given error.
    struct FailMeta(fn(&VPath) -> Error);
    impl Vfs for FailMeta {
        fn list(&self, p: &VPath) -> Result<Vec<Entry>> {
            LocalVfs.list(p)
        }
        fn stat(&self, p: &VPath) -> Result<Entry> {
            LocalVfs.stat(p)
        }
        fn open_read(&self, p: &VPath) -> Result<Box<dyn Read + Send>> {
            LocalVfs.open_read(p)
        }
        fn create_write(&self, p: &VPath, m: WriteMode) -> Result<Box<dyn WriteFinish>> {
            LocalVfs.create_write(p, m)
        }
        fn mkdir(&self, p: &VPath) -> Result<()> {
            LocalVfs.mkdir(p)
        }
        fn rename(&self, a: &VPath, b: &VPath, m: ReplaceMode) -> Result<()> {
            LocalVfs.rename(a, b, m)
        }
        fn read_link(&self, p: &VPath) -> Result<String> {
            LocalVfs.read_link(p)
        }
        fn create_symlink(&self, t: &str, p: &VPath) -> Result<()> {
            LocalVfs.create_symlink(t, p)
        }
        fn trash(&self, p: &VPath) -> Result<()> {
            LocalVfs.trash(p)
        }
        fn remove_permanent(&self, p: &VPath) -> Result<()> {
            LocalVfs.remove_permanent(p)
        }
        fn capabilities(&self) -> Caps {
            LocalVfs.capabilities()
        }
        fn set_metadata(&self, p: &VPath, _: Option<u32>, _: Option<SystemTime>) -> Result<()> {
            Err((self.0)(p))
        }
    }

    /// Runs `hook` with every target when it appears under its name.
    fn when_published<T>(hook: impl Fn(&std::path::Path) + 'static, run: impl FnOnce() -> T) -> T {
        use crate::safe_remove::{Hooks, HOOKS};
        HOOKS.set(Hooks {
            published: Some(std::rc::Rc::new(move |target| hook(target.path()))),
            ..Default::default()
        });
        let result = run();
        HOOKS.set(Hooks::default());
        result
    }

    #[test]
    fn a_private_folder_is_never_open_while_it_is_copied_or_after_a_stop() {
        for (stop, moving) in [(false, false), (true, false), (false, true), (true, true)] {
            let a = tempfile::tempdir().unwrap();
            let b = tempfile::tempdir().unwrap();
            let tree = a.path().join("tree");
            fs::create_dir_all(tree.join("sub")).unwrap();
            for name in ["sub/a", "sub/b", "z"] {
                fs::write(tree.join(name), b"x").unwrap();
                set_mode(&tree.join(name), 0o644);
            }
            set_mode(&tree.join("sub"), 0o750);
            set_mode(&tree, 0o700);
            let out = b.path().join("tree");
            let job = JobHandle::silent();
            let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
            let hook = {
                let (out, job, seen) = (out.clone(), job.clone(), seen.clone());
                move |_: &std::path::Path| {
                    seen.borrow_mut()
                        .push((mode(&out) & 0o077, mode(&out.join("sub")) & 0o027));
                    if stop {
                        job.cancel();
                    }
                }
            };
            let report = when_published(hook, || {
                let sources = [VPath::local(&tree).unwrap()];
                let target = VPath::local(b.path()).unwrap();
                match moving {
                    true => move_with_strategy(
                        &LocalVfs,
                        &sources,
                        &LocalVfs,
                        &target,
                        None,
                        &job,
                        MoveStrategy::ForceCopy,
                    ),
                    false => copy(&LocalVfs, &sources, &LocalVfs, &target, None, &job),
                }
            });
            assert_eq!(report.cancelled, stop);
            assert!(report.failed.is_empty(), "{:?}", report.failed);
            assert_eq!(*seen.borrow(), vec![(0, 0); if stop { 1 } else { 3 }]);
            assert_eq!((mode(&out), mode(&out.join("sub"))), (0o700, 0o750));
            assert_eq!(tree.exists(), stop || !moving);
        }
    }

    #[test]
    fn copy_uses_permissions_after_conflict_resolution() {
        struct Restrict;
        impl ConflictResolver for Restrict {
            fn resolve(&self, conflict: &Conflict) -> Resolution {
                set_mode(conflict.source_path.path(), 0o600);
                Resolution::Overwrite
            }
        }
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        let source = a.path().join("f");
        fs::write(&source, b"private").unwrap();
        set_mode(&source, 0o644);
        fs::write(b.path().join("f"), b"old").unwrap();
        let report = copy(
            &LocalVfs,
            &[VPath::local(source).unwrap()],
            &LocalVfs,
            &VPath::local(b.path()).unwrap(),
            Some(&Restrict),
            &JobHandle::silent(),
        );
        assert!(report.failed.is_empty());
        assert_eq!(mode(&b.path().join("f")), 0o600);
    }

    #[test]
    fn a_file_appears_with_the_mode_of_its_source_also_when_it_replaces_one() {
        for source in [0o600, 0o640, 0o755, 0o444] {
            for replace in [false, true] {
                let a = tempfile::tempdir().unwrap();
                let b = tempfile::tempdir().unwrap();
                fs::write(a.path().join("f"), b"new").unwrap();
                set_mode(&a.path().join("f"), source);
                if replace {
                    fs::write(b.path().join("f"), b"old").unwrap();
                    set_mode(&b.path().join("f"), 0o666);
                }
                let seen = std::rc::Rc::new(std::cell::Cell::new(0));
                let hook = {
                    let seen = seen.clone();
                    move |target: &std::path::Path| seen.set(mode(target))
                };
                let report = when_published(hook, || {
                    copy(
                        &LocalVfs,
                        &[VPath::local(a.path().join("f")).unwrap()],
                        &LocalVfs,
                        &VPath::local(b.path()).unwrap(),
                        Some(&Choose(Resolution::Overwrite)),
                        &JobHandle::silent(),
                    )
                });
                assert!(report.failed.is_empty() && report.warnings.is_empty());
                assert_eq!(seen.get(), source, "replace: {replace}");
                assert_eq!(mode(&b.path().join("f")), source);
            }
        }
    }

    #[test]
    fn merging_leaves_the_mode_of_an_existing_folder() {
        for (from, to) in [(0o700, 0o755), (0o755, 0o700)] {
            let a = tempfile::tempdir().unwrap();
            let b = tempfile::tempdir().unwrap();
            for (root, mode) in [(a.path(), from), (b.path(), to)] {
                fs::create_dir(root.join("d")).unwrap();
                set_mode(&root.join("d"), mode);
            }
            fs::write(a.path().join("d/f"), b"x").unwrap();
            let report = copy(
                &LocalVfs,
                &[VPath::local(a.path().join("d")).unwrap()],
                &LocalVfs,
                &VPath::local(b.path()).unwrap(),
                Some(&Choose(Resolution::Overwrite)),
                &JobHandle::silent(),
            );
            assert!(report.failed.is_empty(), "{:?}", report.failed);
            assert!(b.path().join("d/f").exists());
            assert_eq!(mode(&b.path().join("d")), to);
        }
    }

    #[test]
    fn copy_keeps_time_and_mode_of_files_and_subdirectories() {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        let tree = a.path().join("tree");
        fs::create_dir_all(tree.join("sub")).unwrap();
        fs::write(tree.join("f640"), b"x").unwrap();
        fs::write(tree.join("sub/f755"), b"y").unwrap();
        set_mode(&tree.join("f640"), 0o640);
        set_mode(&tree.join("sub/f755"), 0o755);
        set_mode(&tree.join("sub"), 0o750);
        for rel in ["f640", "sub/f755", "sub"] {
            set_time(&tree.join(rel), y2001());
        }
        set_time(&tree, y2001());
        let report = run(&tree, b.path());
        assert!(report.failed.is_empty() && report.warnings.is_empty());
        let out = b.path().join("tree");
        for rel in ["f640", "sub/f755", "sub", ""] {
            assert_eq!(mtime(&out.join(rel)), y2001(), "time of {rel:?}");
        }
        assert_eq!(mode(&out.join("f640")), 0o640);
        assert_eq!(mode(&out.join("sub/f755")), 0o755);
        assert_eq!(mode(&out.join("sub")), 0o750);
    }

    #[test]
    fn read_only_directory_with_content_is_copied_and_keeps_mode_and_time() {
        if rustix::process::geteuid().is_root() {
            return; // root ignores directory permissions; the test would prove nothing
        }
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        let ro = a.path().join("ro");
        fs::create_dir_all(ro.join("inner")).unwrap();
        fs::write(ro.join("inner/file"), b"data").unwrap();
        set_time(&ro.join("inner"), y2001());
        set_mode(&ro.join("inner"), 0o555);
        set_time(&ro, y2001());
        set_mode(&ro, 0o555);
        let report = run(&ro, b.path());
        let out = b.path().join("ro");
        let result = (
            report.failed.len(),
            report.warnings.len(),
            mode(&out),
            mode(&out.join("inner")),
            mtime(&out),
            mtime(&out.join("inner")),
            fs::read(out.join("inner/file")).ok(),
        );
        // Give permissions back so tempfile can delete everything.
        for p in [&ro, &ro.join("inner"), &out, &out.join("inner")] {
            set_mode(p, 0o755);
        }
        assert_eq!(
            result,
            (0, 0, 0o555, 0o555, y2001(), y2001(), Some(b"data".to_vec()))
        );
    }

    #[test]
    fn directory_time_survives_copying_its_children() {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        let dir = a.path().join("d");
        fs::create_dir(&dir).unwrap();
        for n in 0..5 {
            fs::write(dir.join(format!("f{n}")), b"x").unwrap();
        }
        set_time(&dir, y2001());
        let report = run(&dir, b.path());
        assert!(report.failed.is_empty());
        assert_eq!(mtime(&b.path().join("d")), y2001());
    }

    #[test]
    fn overwrite_and_keep_both_keep_time_and_mode() {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        let file = a.path().join("x");
        fs::write(&file, b"new").unwrap();
        set_mode(&file, 0o640);
        set_time(&file, y2001());
        fs::write(b.path().join("x"), b"old").unwrap();
        for (resolution, name) in [
            (Resolution::Overwrite, "x"),
            (Resolution::KeepBoth, "x (2)"),
        ] {
            let report = copy(
                &LocalVfs,
                &[VPath::local(&file).unwrap()],
                &LocalVfs,
                &VPath::local(b.path()).unwrap(),
                Some(&Choose(resolution)),
                &JobHandle::silent(),
            );
            assert!(report.failed.is_empty() && report.warnings.is_empty());
            let out = b.path().join(name);
            assert_eq!(fs::read(&out).unwrap(), b"new", "{name}");
            assert_eq!(mtime(&out), y2001(), "time of {name}");
            assert_eq!(mode(&out), 0o640, "mode of {name}");
        }
    }

    #[test]
    fn failing_set_metadata_is_a_warning_not_a_failure() {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        fs::create_dir(a.path().join("d")).unwrap();
        fs::write(a.path().join("d/f"), b"x").unwrap();
        let vfs = FailMeta(|p| Error::PermissionDenied(p.path().to_path_buf()));
        let report = copy(
            &vfs,
            &[VPath::local(a.path().join("d")).unwrap()],
            &vfs,
            &VPath::local(b.path()).unwrap(),
            None,
            &JobHandle::silent(),
        );
        assert!(report.failed.is_empty());
        assert_eq!(report.warnings.len(), 2, "one per file and folder");
        assert_eq!(fs::read(b.path().join("d/f")).unwrap(), b"x");
        assert!(report
            .done
            .contains(&VPath::local(a.path().join("d")).unwrap()));
    }

    #[test]
    fn unsupported_set_metadata_stays_silent() {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        fs::write(a.path().join("f"), b"x").unwrap();
        let vfs = FailMeta(|_| Error::Unsupported("test"));
        let report = copy(
            &vfs,
            &[VPath::local(a.path().join("f")).unwrap()],
            &vfs,
            &VPath::local(b.path()).unwrap(),
            None,
            &JobHandle::silent(),
        );
        assert!(report.failed.is_empty() && report.warnings.is_empty());
        assert!(b.path().join("f").exists());
    }

    #[test]
    fn set_metadata_leaves_symlink_and_its_target_untouched() {
        let a = tempfile::tempdir().unwrap();
        let target = a.path().join("target");
        fs::write(&target, b"x").unwrap();
        set_mode(&target, 0o600);
        set_time(&target, y2001());
        let link = a.path().join("link");
        std::os::unix::fs::symlink("target", &link).unwrap();
        let other = y2001() + Duration::from_secs(86_400);
        LocalVfs
            .set_metadata(&VPath::local(&link).unwrap(), Some(0o777), Some(other))
            .unwrap();
        assert_eq!(mode(&target), 0o600);
        assert_eq!(mtime(&target), y2001());
        assert!(fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink());
        assert_ne!(
            fs::symlink_metadata(&link).unwrap().modified().unwrap(),
            other
        );
    }

    #[test]
    fn forced_copy_move_keeps_time_and_mode() {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        let file = a.path().join("m");
        fs::write(&file, b"x").unwrap();
        set_mode(&file, 0o640);
        set_time(&file, y2001());
        let report = move_with_strategy(
            &LocalVfs,
            &[VPath::local(&file).unwrap()],
            &LocalVfs,
            &VPath::local(b.path()).unwrap(),
            None,
            &JobHandle::silent(),
            MoveStrategy::ForceCopy,
        );
        assert!(report.failed.is_empty() && report.warnings.is_empty());
        assert!(!file.exists());
        assert_eq!(mtime(&b.path().join("m")), y2001());
        assert_eq!(mode(&b.path().join("m")), 0o640);
    }
}
struct CorruptWrite {
    inner: Box<dyn WriteFinish>,
    target: VPath,
}
impl Write for CorruptWrite {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.inner.write(buf)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}
impl WriteFinish for CorruptWrite {
    fn commit(&mut self) -> Result<()> {
        self.inner.commit()?;
        let mut data = fs::read(self.target.path()).unwrap();
        if let Some(byte) = data.first_mut() {
            *byte ^= 1;
        }
        fs::write(self.target.path(), data).unwrap();
        Ok(())
    }
}
struct CorruptVfs;
impl Vfs for CorruptVfs {
    fn list(&self, p: &VPath) -> Result<Vec<Entry>> {
        LocalVfs.list(p)
    }
    fn stat(&self, p: &VPath) -> Result<Entry> {
        LocalVfs.stat(p)
    }
    fn open_read(&self, p: &VPath) -> Result<Box<dyn Read + Send>> {
        LocalVfs.open_read(p)
    }
    fn create_write(&self, p: &VPath, m: WriteMode) -> Result<Box<dyn WriteFinish>> {
        Ok(Box::new(CorruptWrite {
            inner: LocalVfs.create_write(p, m)?,
            target: p.clone(),
        }))
    }
    fn mkdir(&self, p: &VPath) -> Result<()> {
        LocalVfs.mkdir(p)
    }
    fn rename(&self, a: &VPath, b: &VPath, m: ReplaceMode) -> Result<()> {
        LocalVfs.rename(a, b, m)
    }
    fn read_link(&self, p: &VPath) -> Result<String> {
        LocalVfs.read_link(p)
    }
    fn create_symlink(&self, t: &str, p: &VPath) -> Result<()> {
        LocalVfs.create_symlink(t, p)
    }
    fn trash(&self, p: &VPath) -> Result<()> {
        LocalVfs.trash(p)
    }
    fn remove_permanent(&self, p: &VPath) -> Result<()> {
        LocalVfs.remove_permanent(p)
    }
    fn capabilities(&self) -> Caps {
        LocalVfs.capabilities()
    }
}
/// A reader that records how many bytes were actually pulled from it.
struct CountingRead {
    inner: std::io::Cursor<Vec<u8>>,
    read: std::sync::Arc<std::sync::atomic::AtomicU64>,
}
impl Read for CountingRead {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.read
            .fetch_add(n as u64, std::sync::atomic::Ordering::Relaxed);
        Ok(n)
    }
}

/// A non-local source that reports one size but streams a longer body — a lying server. The
/// `read` counter records how many bytes the copy loop pulled, so a test can assert the bound.
struct LyingSizeVfs {
    reported: u64,
    actual: Vec<u8>,
    read: std::sync::Arc<std::sync::atomic::AtomicU64>,
}
impl Vfs for LyingSizeVfs {
    fn list(&self, _p: &VPath) -> Result<Vec<Entry>> {
        unimplemented!()
    }
    fn stat(&self, p: &VPath) -> Result<Entry> {
        Ok(Entry {
            uid: None,
            gid: None,
            name: p
                .path()
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            kind: EntryKind::File,
            size: self.reported,
            modified: None,
            mode: None,
            hidden: false,
            link_target: None,
            broken_link: false,
            target_kind: None,
            error: None,
        })
    }
    fn open_read(&self, _p: &VPath) -> Result<Box<dyn Read + Send>> {
        Ok(Box::new(CountingRead {
            inner: std::io::Cursor::new(self.actual.clone()),
            read: self.read.clone(),
        }))
    }
    fn create_write(&self, _p: &VPath, _m: WriteMode) -> Result<Box<dyn WriteFinish>> {
        unimplemented!()
    }
    fn mkdir(&self, _p: &VPath) -> Result<()> {
        unimplemented!()
    }
    fn rename(&self, _a: &VPath, _b: &VPath, _m: ReplaceMode) -> Result<()> {
        unimplemented!()
    }
    fn read_link(&self, _p: &VPath) -> Result<String> {
        unimplemented!()
    }
    fn create_symlink(&self, _t: &str, _p: &VPath) -> Result<()> {
        unimplemented!()
    }
    fn trash(&self, _p: &VPath) -> Result<()> {
        unimplemented!()
    }
    fn remove_permanent(&self, _p: &VPath) -> Result<()> {
        unimplemented!()
    }
    fn capabilities(&self) -> Caps {
        Caps::default()
    }
}

#[test]
fn a_remote_source_longer_than_it_reports_is_rejected_and_the_staging_file_is_bounded() {
    let dstdir = tempfile::tempdir().unwrap();
    let src = VPath::local("/egal/data").unwrap(); // the fake ignores the path
    let dst = VPath::local(dstdir.path()).unwrap();
    let reported = 4u64;
    let read = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    let sv = LyingSizeVfs {
        reported,
        // More than it reports; the `take` must stop the reader at reported+1 regardless of how
        // much the server would send (kept small here so the test stays light under load).
        actual: vec![b'x'; 64 * 1024],
        read: read.clone(),
    };
    let job = JobHandle::new(Arc::new(VerifyEvents::default()));
    let report = copy_verified(
        &sv,
        std::slice::from_ref(&src),
        &LocalVfs,
        &dst,
        None,
        &job,
        VerifyMode::Off,
    );
    assert_eq!(report.failed.len(), 1);
    assert!(matches!(report.failed[0].1, Error::SizeMismatch(_)));
    // The copy was refused, so no visible destination file remains.
    assert!(!dstdir.path().join("data").exists());
    // The point of the fix: the loop pulled at most reported+1 bytes, not the whole 10 MiB, so
    // a lying server cannot fill the staging file. (Without the `take`, this would be 10 MiB.)
    assert!(
        read.load(std::sync::atomic::Ordering::Relaxed) <= reported + 1,
        "read {} bytes, expected at most {}",
        read.load(std::sync::atomic::Ordering::Relaxed),
        reported + 1
    );
}

#[derive(Default)]
struct VerifyEvents(Mutex<Vec<ProgressEvent>>);
impl ProgressSink for VerifyEvents {
    fn event(&self, e: ProgressEvent) {
        self.0.lock().unwrap().push(e);
    }
}

#[test]
fn sha256_detects_corruption_keeps_target_and_move_source() {
    for moving in [false, true] {
        let srcdir = tempfile::tempdir().unwrap();
        let dstdir = tempfile::tempdir().unwrap();
        let src = VPath::local(srcdir.path().join("data")).unwrap();
        let dst = VPath::local(dstdir.path()).unwrap();
        fs::write(src.path(), b"checksum data").unwrap();
        let events = Arc::new(VerifyEvents::default());
        let job = JobHandle::new(events.clone());
        let op = if moving { move_verified } else { copy_verified };
        let report = op(
            &LocalVfs,
            std::slice::from_ref(&src),
            &CorruptVfs,
            &dst,
            None,
            &job,
            VerifyMode::Sha256,
        );
        assert_eq!(report.failed.len(), 1);
        assert!(matches!(report.failed[0].1, Error::VerifyFailed));
        assert!(report.done.is_empty());
        assert_eq!(fs::read(src.path()).unwrap(), b"checksum data");
        assert_ne!(fs::read(dst.path().join("data")).unwrap(), b"checksum data");
        assert!(events
            .0
            .lock()
            .unwrap()
            .iter()
            .any(|e| matches!(e, ProgressEvent::ItemFailed(_))));
        assert!(events.0.lock().unwrap().iter().any(|e| matches!(
            e,
            ProgressEvent::BytesCopied {
                bytes: 26,
                total_bytes: 26,
                ..
            }
        )));
    }
}

#[test]
fn sha256_success_and_off_compatibility() {
    for verify in [VerifyMode::Off, VerifyMode::Sha256] {
        let srcdir = tempfile::tempdir().unwrap();
        let dstdir = tempfile::tempdir().unwrap();
        let src = VPath::local(srcdir.path().join("data")).unwrap();
        let dst = VPath::local(dstdir.path()).unwrap();
        fs::write(src.path(), vec![42; 2_100_000]).unwrap();
        let report = move_verified(
            &LocalVfs,
            std::slice::from_ref(&src),
            &LocalVfs,
            &dst,
            None,
            &JobHandle::silent(),
            verify,
        );
        assert!(report.failed.is_empty());
        assert!(!src.path().exists());
        assert_eq!(
            fs::read(dst.path().join("data")).unwrap(),
            vec![42; 2_100_000]
        );
    }
}

#[test]
fn verify_policy_local_unknown_remote_never_always() {
    // /proc has no removable backing block device; independent of the test host's disks.
    let local = VPath::local("/proc/self").unwrap();
    let remote = crate::vfs::parse_ipc_path("sftp:test!/out").unwrap();
    assert!(!should_verify(&local, VerifyPolicy::Auto));
    assert!(should_verify(&remote, VerifyPolicy::Auto));
    for dest in [&local, &remote] {
        assert!(!should_verify(dest, VerifyPolicy::Never));
        assert!(should_verify(dest, VerifyPolicy::Always));
    }
}

#[test]
fn standalone_pause_resume_and_cancel() {
    use std::sync::mpsc;
    use std::time::Duration;
    for cancel in [false, true] {
        let job = JobHandle::silent();
        job.pause();
        assert!(job.is_paused());
        let worker = job.clone();
        let (ready, ready_rx) = mpsc::channel();
        let (done, done_rx) = mpsc::channel();
        let t = std::thread::spawn(move || {
            ready.send(()).unwrap();
            done.send(worker.checkpoint()).unwrap();
        });
        ready_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(done_rx.try_recv().is_err());
        if cancel {
            job.cancel();
        } else {
            job.resume();
        }
        assert_eq!(
            done_rx.recv_timeout(Duration::from_secs(5)).unwrap(),
            cancel
        );
        t.join().unwrap();
    }
}
#[test]
fn cancellation_during_verification_keeps_move_source_and_target() {
    struct CancelVerification(Mutex<Option<JobHandle>>);
    impl ProgressSink for CancelVerification {
        fn event(&self, event: ProgressEvent) {
            if let ProgressEvent::BytesCopied {
                bytes, total_bytes, ..
            } = event
            {
                if bytes > total_bytes / 2 {
                    self.0.lock().unwrap().as_ref().unwrap().cancel();
                }
            }
        }
    }
    let srcdir = tempfile::tempdir().unwrap();
    let dstdir = tempfile::tempdir().unwrap();
    let src = VPath::local(srcdir.path().join("data")).unwrap();
    let dst = VPath::local(dstdir.path()).unwrap();
    fs::write(src.path(), vec![7; 2 * 1024 * 1024]).unwrap();
    let sink = Arc::new(CancelVerification(Mutex::new(None)));
    let job = JobHandle::new(sink.clone());
    *sink.0.lock().unwrap() = Some(job.clone());
    let report = move_verified(
        &LocalVfs,
        std::slice::from_ref(&src),
        &LocalVfs,
        &dst,
        None,
        &job,
        VerifyMode::Sha256,
    );
    sink.0.lock().unwrap().take();
    assert!(report.cancelled);
    assert!(report.done.is_empty());
    assert!(src.path().exists());
    assert_eq!(
        fs::read(src.path()).unwrap(),
        fs::read(dst.path().join("data")).unwrap()
    );
}

#[test]
fn verified_move_skip_does_not_prevent_later_source_from_moving() {
    let srcdir = tempfile::tempdir().unwrap();
    let dstdir = tempfile::tempdir().unwrap();
    let a = VPath::local(srcdir.path().join("a")).unwrap();
    let b = VPath::local(srcdir.path().join("b")).unwrap();
    let dst = VPath::local(dstdir.path()).unwrap();
    fs::write(a.path(), b"a").unwrap();
    fs::write(b.path(), b"b").unwrap();
    fs::write(dst.path().join("a"), b"existing").unwrap();
    let r = move_verified(
        &LocalVfs,
        &[a.clone(), b.clone()],
        &LocalVfs,
        &dst,
        None,
        &JobHandle::silent(),
        VerifyMode::Sha256,
    );
    assert_eq!(r.skipped, std::slice::from_ref(&a));
    assert!(r.failed.is_empty());
    assert_eq!(r.done, std::slice::from_ref(&b));
    assert!(a.path().exists());
    assert!(!b.path().exists());
    assert_eq!(fs::read(dst.path().join("a")).unwrap(), b"existing");
    assert_eq!(fs::read(dst.path().join("b")).unwrap(), b"b");
}

/// Runs a closure on every progress event, inside the copying thread.
struct OnEvent<F>(F);
impl<F: Fn(&ProgressEvent) + Send + Sync> ProgressSink for OnEvent<F> {
    fn event(&self, event: ProgressEvent) {
        (self.0)(&event)
    }
}
fn watching(on: impl Fn(&ProgressEvent) + Send + Sync + 'static) -> JobHandle {
    JobHandle::new(Arc::new(OnEvent(on)))
}
fn lp(path: impl AsRef<std::path::Path>) -> VPath {
    VPath::local(path.as_ref()).unwrap()
}
/// `in/tree/{a,b}` and an empty `out`.
fn move_tree() -> (tempfile::TempDir, std::path::PathBuf, std::path::PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let (tree, out) = (tmp.path().join("in/tree"), tmp.path().join("out"));
    fs::create_dir_all(&tree).unwrap();
    fs::create_dir(&out).unwrap();
    fs::write(tree.join("a"), "alpha").unwrap();
    fs::write(tree.join("b"), "bravo").unwrap();
    (tmp, tree, out)
}
fn force_move(source: &std::path::Path, out: &std::path::Path, job: &JobHandle) -> OpReport {
    move_with_strategy(
        &LocalVfs,
        &[lp(source)],
        &LocalVfs,
        &lp(out),
        None,
        job,
        MoveStrategy::ForceCopy,
    )
}

#[test]
fn moving_a_folder_keeps_a_file_that_arrives_during_the_copy() {
    let (_tmp, tree, out) = move_tree();
    let (late, last) = (tree.join("late"), tree.join("b"));
    let job = watching(move |event| {
        if matches!(event, ProgressEvent::ItemDone(path) if path.path() == last) {
            fs::write(&late, "new").unwrap();
        }
    });
    let report = force_move(&tree, &out, &job);
    assert_eq!(fs::read_to_string(tree.join("late")).unwrap(), "new");
    assert!(!report.failed.is_empty());
    assert!(!report.done.contains(&lp(&tree)));
    assert_eq!(fs::read_to_string(out.join("tree/a")).unwrap(), "alpha");
}

#[test]
fn moving_keeps_a_source_that_is_written_after_its_copy() {
    let (_tmp, tree, out) = move_tree();
    let first = tree.join("a");
    // Older than one timestamp tick, so the write below gets a new ctime.
    std::thread::sleep(std::time::Duration::from_millis(30));
    let job = watching(move |event| {
        if matches!(event, ProgressEvent::ItemDone(path) if path.path() == first) {
            fs::write(&first, "omega").unwrap(); // same size
        }
    });
    let report = force_move(&tree, &out, &job);
    assert_eq!(fs::read_to_string(tree.join("a")).unwrap(), "omega");
    assert!(tree.join("b").exists(), "one mismatch keeps the whole tree");
    assert_eq!(report.failed.len(), 1);
}

#[test]
fn cancelled_copy_keeps_a_foreign_file_under_the_temporary_name() {
    let (_tmp, tree, out) = move_tree();
    let temp = out.join(".a.dualfile-part");
    let swapped = temp.clone();
    let job = Arc::new(Mutex::new(None::<JobHandle>));
    let cancel = job.clone();
    let handle = watching(move |event| {
        if matches!(event, ProgressEvent::BytesCopied { .. }) {
            fs::remove_file(&swapped).unwrap();
            fs::write(&swapped, "foreign").unwrap();
            cancel.lock().unwrap().as_ref().unwrap().cancel();
        }
    });
    *job.lock().unwrap() = Some(handle.clone());
    copy(
        &LocalVfs,
        &[lp(tree.join("a"))],
        &LocalVfs,
        &lp(&out),
        None,
        &handle,
    );
    assert_eq!(fs::read_to_string(temp).unwrap(), "foreign");
    assert!(!out.join("a").exists());
}

#[test]
fn a_swapped_temporary_file_is_never_published() {
    let (_tmp, tree, out) = move_tree();
    let temp = out.join(".a.dualfile-part");
    let swapped = temp.clone();
    let job = watching(move |event| {
        if matches!(event, ProgressEvent::BytesCopied { .. }) {
            fs::remove_file(&swapped).unwrap();
            fs::write(&swapped, "wrong").unwrap();
        }
    });
    let report = force_move(&tree.join("a"), &out, &job);
    assert_eq!(report.failed.len(), 1);
    assert_eq!(fs::read_to_string(tree.join("a")).unwrap(), "alpha");
    assert_eq!(fs::read_to_string(temp).unwrap(), "wrong");
    assert!(!out.join("a").exists());
}

#[test]
fn moving_a_link_keeps_the_exact_bytes_of_its_target() {
    use std::os::unix::ffi::OsStrExt;
    let (_tmp, tree, out) = move_tree();
    let raw = std::ffi::OsStr::from_bytes(b"ziel-\xff");
    std::os::unix::fs::symlink(raw, tree.join("link")).unwrap();
    let report = force_move(&tree, &out, &JobHandle::silent());
    assert_eq!(fs::read_link(out.join("tree/link")).unwrap(), raw);
    assert!(report.failed.is_empty(), "{:?}", report.failed);
    assert!(!tree.exists());
}
