//! Undo of a move that crossed a drive: `rename` cannot bring the entries back (`EXDEV`).
use super::*;
use crate::ops;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

fn p(path: impl AsRef<Path>) -> VPath {
    VPath::local(path).unwrap()
}

/// Two folders on different file systems, both private to this test.
pub(crate) fn two_drives() -> (tempfile::TempDir, tempfile::TempDir) {
    let home = tempfile::tempdir().unwrap();
    let dev = fs::metadata(home.path()).unwrap().dev();
    let other = ["/dev/shm", "/var/tmp", env!("CARGO_MANIFEST_DIR")]
        .into_iter()
        .filter(|path| fs::metadata(path).is_ok_and(|meta| meta.dev() != dev))
        .find_map(|path| {
            tempfile::Builder::new()
                .prefix("dualfile-test-")
                .tempdir_in(path)
                .ok()
        })
        .expect("ein zweites beschreibbares Dateisystem (etwa /dev/shm)");
    (home, other)
}

fn move_across(sources: &[VPath], target: &Path) -> ops::OpReport {
    ops::move_(
        &LocalVfs,
        sources,
        &LocalVfs,
        &p(target),
        None,
        &JobHandle::silent(),
    )
}

fn at(time: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(time)
}
fn set_time(path: &Path, time: u64) {
    fs::File::open(path)
        .unwrap()
        .set_modified(at(time))
        .unwrap();
}
fn set_mode(path: &Path, mode: u32) {
    fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(mode)).unwrap();
}
fn mode(path: &Path) -> u32 {
    fs::symlink_metadata(path).unwrap().mode() & 0o7777
}
fn modified(path: &Path) -> SystemTime {
    fs::symlink_metadata(path).unwrap().modified().unwrap()
}

/// A folder `tree` on the first drive, moved to the second one and recorded.
struct Moved {
    _drives: (tempfile::TempDir, tempfile::TempDir),
    source: VPath,
    target: VPath,
    journal: UndoJournal,
    id: UndoId,
}
impl Moved {
    fn new(fill: impl FnOnce(&Path)) -> Self {
        let (home, other) = two_drives();
        let source = p(home.path().join("tree"));
        fs::create_dir(source.path()).unwrap();
        fs::write(source.path().join("a"), "alpha").unwrap();
        fs::write(source.path().join("b"), "beta").unwrap();
        fill(source.path());
        let report = move_across(std::slice::from_ref(&source), other.path());
        assert!(report.failed.is_empty(), "{:?}", report.failed);
        assert!(!source.path().exists());
        let target = p(other.path().join("tree"));
        let journal = UndoJournal::new();
        let pair = (source.clone(), target.clone());
        let id = journal.record_move(&[pair], false).unwrap().unwrap();
        Self {
            _drives: (home, other),
            source,
            target,
            journal,
            id,
        }
    }
    fn undo(&self, hooks: crate::safe_remove::Hooks, job: &JobHandle) -> UndoReport {
        crate::safe_remove::HOOKS.set(hooks);
        let report = self.journal.undo(self.id, &LocalVfs, job).unwrap();
        crate::safe_remove::HOOKS.set(Default::default());
        report
    }
    fn undone(&self) -> bool {
        self.journal.list()[0].undone
    }
    fn here(&self, name: &str) -> std::path::PathBuf {
        self.source.path().join(name)
    }
    fn there(&self, name: &str) -> std::path::PathBuf {
        self.target.path().join(name)
    }
}

#[test]
fn a_file_moved_to_another_drive_comes_back() {
    let (home, other) = two_drives();
    let source = p(home.path().join("a.txt"));
    fs::write(source.path(), b"payload").unwrap();
    set_mode(source.path(), 0o640);
    set_time(source.path(), 1_000_000);
    let report = move_across(std::slice::from_ref(&source), other.path());
    assert!(report.failed.is_empty() && !source.path().exists());
    let journal = UndoJournal::new();
    let id = journal
        .record_move(&report.created, report.replaced)
        .unwrap()
        .unwrap();
    let result = journal.undo(id, &LocalVfs, &JobHandle::silent()).unwrap();
    assert!(result.failed.is_empty(), "{:?}", result.failed);
    assert!(result.remaining.is_empty());
    assert_eq!(fs::read(source.path()).unwrap(), b"payload");
    assert_eq!(mode(source.path()), 0o640);
    assert_eq!(modified(source.path()), at(1_000_000));
    assert!(!other.path().join("a.txt").exists());
    assert!(journal.list()[0].undone);
}

#[test]
fn a_folder_comes_back_with_its_content_links_modes_and_times() {
    use std::os::unix::ffi::OsStrExt;
    let raw = std::ffi::OsStr::from_bytes(b"ziel-\xff");
    let m = Moved::new(|tree| {
        fs::create_dir_all(tree.join("private/empty")).unwrap();
        fs::write(tree.join("private/c"), "gamma").unwrap();
        std::os::unix::fs::symlink("../a", tree.join("private/link")).unwrap();
        std::os::unix::fs::symlink(raw, tree.join("dangling")).unwrap();
        set_mode(&tree.join("private/c"), 0o600);
        set_time(&tree.join("private/c"), 2_000_000);
        set_time(&tree.join("private"), 3_000_000);
        set_mode(&tree.join("private"), 0o700);
        set_time(tree, 4_000_000);
    });
    let result = m.undo(Default::default(), &JobHandle::silent());
    assert!(result.failed.is_empty(), "{:?}", result.failed);
    assert!(m.undone());
    assert!(!m.target.path().exists());
    assert_eq!(fs::read(m.here("a")).unwrap(), b"alpha");
    assert_eq!(fs::read(m.here("private/c")).unwrap(), b"gamma");
    assert!(m.here("private/empty").is_dir());
    assert_eq!(
        fs::read_link(m.here("private/link")).unwrap(),
        Path::new("../a")
    );
    assert_eq!(fs::read_link(m.here("dangling")).unwrap().as_os_str(), raw);
    assert_eq!(mode(&m.here("private/c")), 0o600);
    assert_eq!(mode(&m.here("private")), 0o700);
    assert_eq!(modified(&m.here("private/c")), at(2_000_000));
    assert_eq!(modified(&m.here("private")), at(3_000_000));
    assert_eq!(modified(m.source.path()), at(4_000_000));
}

#[test]
fn nothing_at_the_original_place_is_overwritten() {
    let m = Moved::new(|_| {});
    fs::write(m.source.path(), "mine").unwrap();
    let result = m.undo(Default::default(), &JobHandle::silent());
    assert_eq!(result.failed[0].1, UndoError::Conflict);
    assert_eq!(fs::read(m.source.path()).unwrap(), b"mine");
    assert_eq!(fs::read(m.there("a")).unwrap(), b"alpha");
    assert!(!m.undone());
}

#[test]
fn what_was_added_to_a_moved_folder_comes_back_with_it() {
    let m = Moved::new(|_| {});
    fs::write(m.there("later"), "new").unwrap();
    let result = m.undo(Default::default(), &JobHandle::silent());
    assert!(result.failed.is_empty(), "{:?}", result.failed);
    assert_eq!(fs::read(m.here("later")).unwrap(), b"new");
    assert!(!m.target.path().exists());
}

#[test]
fn what_arrives_while_the_folder_is_copied_back_stays_at_the_target() {
    let m = Moved::new(|_| {});
    let late = m.there("late");
    let hooks = crate::safe_remove::Hooks {
        before_check: Some(std::rc::Rc::new(move |path| {
            if path.path().ends_with("a") {
                fs::write(&late, "new").unwrap();
            }
        })),
        ..Default::default()
    };
    let result = m.undo(hooks, &JobHandle::silent());
    assert_eq!(result.failed, [(m.target.clone(), UndoError::Partial)]);
    assert_eq!(result.remaining, std::slice::from_ref(&m.target));
    assert!(!m.undone());
    assert_eq!(fs::read(m.there("late")).unwrap(), b"new");
    assert!(!m.here("late").exists());
    assert_eq!(fs::read(m.here("a")).unwrap(), b"alpha");
    assert!(!m.there("a").exists() && !m.there("b").exists());
    // The next attempt fetches the rest.
    let result = m.undo(Default::default(), &JobHandle::silent());
    assert!(result.failed.is_empty(), "{:?}", result.failed);
    assert_eq!(fs::read(m.here("late")).unwrap(), b"new");
    assert!(!m.target.path().exists() && m.undone());
}

#[test]
fn a_cancelled_undo_removes_nothing_and_can_be_repeated() {
    let m = Moved::new(|_| {});
    let job = JobHandle::silent();
    let stop = job.clone();
    let hooks = crate::safe_remove::Hooks {
        published: Some(std::rc::Rc::new(move |_| stop.cancel())),
        ..Default::default()
    };
    let result = m.undo(hooks, &job);
    assert!(result.cancelled);
    // The copy that was not read back to its end stays: nothing is deleted on a mere guess.
    assert_eq!(result.failed, [(m.target.clone(), UndoError::Partial)]);
    let copy = fs::metadata(m.here("a")).unwrap().ino();
    assert_eq!(result.remaining, std::slice::from_ref(&m.target));
    assert!(!m.undone());
    assert_eq!(fs::read(m.there("a")).unwrap(), b"alpha");
    assert_eq!(fs::read(m.there("b")).unwrap(), b"beta");
    let result = m.undo(Default::default(), &JobHandle::silent());
    assert!(result.failed.is_empty(), "{:?}", result.failed);
    assert!(m.undone() && !m.target.path().exists());
    assert_eq!(fs::read(m.here("a")).unwrap(), b"alpha");
    assert_eq!(fs::read(m.here("b")).unwrap(), b"beta");
    // It was compared with the one at the target, not written a second time.
    assert_eq!(fs::metadata(m.here("a")).unwrap().ino(), copy);
}

#[test]
fn what_someone_wrote_into_a_copy_before_its_check_was_cancelled_is_kept() {
    use std::io::Write;
    let m = Moved::new(|_| {});
    let job = JobHandle::silent();
    let stop = job.clone();
    let hooks = crate::safe_remove::Hooks {
        published: Some(std::rc::Rc::new(move |path| {
            let mut file = fs::OpenOptions::new().append(true).open(path.path());
            file.as_mut().unwrap().write_all(b" and mine").unwrap();
            stop.cancel()
        })),
        ..Default::default()
    };
    assert!(m.undo(hooks, &job).cancelled);
    assert_eq!(fs::read(m.here("a")).unwrap(), b"alpha and mine");
    assert_eq!(fs::read(m.there("a")).unwrap(), b"alpha");
    // The two differ, so repeating it keeps both.
    let result = m.undo(Default::default(), &JobHandle::silent());
    let reasons: Vec<_> = result.failed.iter().map(|(_, reason)| *reason).collect();
    assert_eq!(reasons, [UndoError::Retained, UndoError::Partial]);
    assert_eq!(fs::read(m.here("a")).unwrap(), b"alpha and mine");
    assert_eq!(fs::read(m.there("a")).unwrap(), b"alpha");
    assert_eq!(fs::read(m.here("b")).unwrap(), b"beta");
}

#[test]
fn a_file_that_changed_while_it_was_copied_back_goes_with_the_next_attempt() {
    let m = Moved::new(|_| {});
    let hooks = crate::safe_remove::Hooks {
        reading: Some(std::rc::Rc::new(move |path| {
            if path.path().ends_with("a") {
                fs::write(path.path(), "alpha, newer").unwrap();
            }
        })),
        ..Default::default()
    };
    let result = m.undo(hooks, &JobHandle::silent());
    let reasons: Vec<_> = result.failed.iter().map(|(_, reason)| *reason).collect();
    assert_eq!(reasons, [UndoError::Retained, UndoError::Partial]);
    assert_eq!(fs::read(m.there("a")).unwrap(), b"alpha, newer");
    let copy = fs::metadata(m.here("a")).unwrap().ino();
    // Both are compared again: they match, so the one at the target may go.
    let result = m.undo(Default::default(), &JobHandle::silent());
    assert!(result.failed.is_empty(), "{:?}", result.failed);
    assert!(m.undone() && !m.target.path().exists());
    assert_eq!(fs::read(m.here("a")).unwrap(), b"alpha, newer");
    assert_eq!(fs::metadata(m.here("a")).unwrap().ino(), copy);
}

#[test]
fn copies_that_differed_and_match_again_go_with_the_next_attempt() {
    let m = Moved::new(|_| {});
    let changing = m.there("a");
    let hooks = crate::safe_remove::Hooks {
        before_check: Some(std::rc::Rc::new(move |path| {
            if path.path().ends_with("a") {
                fs::write(&changing, "alpha and more").unwrap();
            }
        })),
        ..Default::default()
    };
    assert!(!m.undo(hooks, &JobHandle::silent()).failed.is_empty());
    fs::write(m.here("a"), "alpha and more").unwrap();
    let result = m.undo(Default::default(), &JobHandle::silent());
    assert!(result.failed.is_empty(), "{:?}", result.failed);
    assert!(m.undone() && !m.target.path().exists());
    assert_eq!(fs::read(m.here("a")).unwrap(), b"alpha and more");
}

#[test]
fn a_copy_that_cannot_be_deleted_stays_and_goes_with_the_next_attempt() {
    let m = Moved::new(|tree| {
        fs::create_dir(tree.join("locked")).unwrap();
        fs::write(tree.join("locked/x"), "chi").unwrap();
    });
    set_mode(&m.there("locked"), 0o500);
    let result = m.undo(Default::default(), &JobHandle::silent());
    set_mode(&m.there("locked"), 0o700);
    let reasons: Vec<_> = result.failed.iter().map(|(_, reason)| *reason).collect();
    assert_eq!(reasons, [UndoError::Denied, UndoError::Partial]);
    assert!(!m.undone());
    assert_eq!(result.remaining, std::slice::from_ref(&m.target));
    // Copied back, but still at the target as well; everything else has left it.
    assert_eq!(fs::read(m.here("locked/x")).unwrap(), b"chi");
    assert_eq!(fs::read(m.there("locked/x")).unwrap(), b"chi");
    assert_eq!(fs::read(m.here("a")).unwrap(), b"alpha");
    assert!(!m.there("a").exists());
    set_mode(&m.here("locked"), 0o700);
    let result = m.undo(Default::default(), &JobHandle::silent());
    assert!(result.failed.is_empty(), "{:?}", result.failed);
    assert!(m.undone() && !m.target.path().exists());
    assert_eq!(fs::read(m.here("locked/x")).unwrap(), b"chi");
}

#[test]
fn a_target_changed_while_it_is_copied_back_is_kept() {
    let m = Moved::new(|_| {});
    let changing = m.there("a");
    let hooks = crate::safe_remove::Hooks {
        before_check: Some(std::rc::Rc::new(move |path| {
            if path.path().ends_with("a") {
                fs::write(&changing, "alpha and more").unwrap();
            }
        })),
        ..Default::default()
    };
    let result = m.undo(hooks, &JobHandle::silent());
    let reasons: Vec<_> = result.failed.iter().map(|(_, reason)| *reason).collect();
    assert_eq!(reasons, [UndoError::Retained, UndoError::Partial]);
    assert!(!m.undone());
    assert_eq!(fs::read(m.there("a")).unwrap(), b"alpha and more");
    assert_eq!(fs::read(m.here("a")).unwrap(), b"alpha");
    assert_eq!(fs::read(m.here("b")).unwrap(), b"beta");
    // Repeating it never removes the newer version either.
    let result = m.undo(Default::default(), &JobHandle::silent());
    assert!(!result.failed.is_empty() && !m.undone());
    assert_eq!(fs::read(m.there("a")).unwrap(), b"alpha and more");
    assert_eq!(fs::read(m.here("a")).unwrap(), b"alpha");
}

#[test]
fn a_cancelled_undo_says_what_lies_in_both_places() {
    let m = Moved::new(|_| {});
    let job = JobHandle::silent();
    let stop = job.clone();
    let hooks = crate::safe_remove::Hooks {
        published: Some(std::rc::Rc::new(move |path| {
            if path.path().ends_with("b") {
                stop.cancel()
            }
        })),
        ..Default::default()
    };
    let result = m.undo(hooks, &job);
    assert!(result.cancelled);
    assert_eq!(result.failed, [(m.target.clone(), UndoError::Partial)]);
    assert_eq!(fs::read(m.here("a")).unwrap(), b"alpha");
    assert_eq!(fs::read(m.there("a")).unwrap(), b"alpha");
    // Its check was cancelled: it stays, as does the one at the target.
    assert_eq!(fs::read(m.here("b")).unwrap(), b"beta");
    assert_eq!(fs::read(m.there("b")).unwrap(), b"beta");
    let copy = fs::metadata(m.here("a")).unwrap().ino();
    let result = m.undo(Default::default(), &JobHandle::silent());
    assert!(result.failed.is_empty(), "{:?}", result.failed);
    assert!(m.undone() && !m.target.path().exists());
    // What the first attempt had brought back was not written a second time.
    assert_eq!(fs::metadata(m.here("a")).unwrap().ino(), copy);
    assert_eq!(fs::read(m.here("b")).unwrap(), b"beta");
}

/// A single file in a folder of its own on the second drive.
fn moved_file() -> (Moved, std::path::PathBuf) {
    let (home, other) = two_drives();
    let source = p(home.path().join("a.txt"));
    fs::write(source.path(), "payload").unwrap();
    let folder = other.path().join("in");
    fs::create_dir(&folder).unwrap();
    let report = move_across(std::slice::from_ref(&source), &folder);
    assert!(report.failed.is_empty(), "{:?}", report.failed);
    let target = p(folder.join("a.txt"));
    let journal = UndoJournal::new();
    let pair = (source.clone(), target.clone());
    let id = journal.record_move(&[pair], false).unwrap().unwrap();
    let moved = Moved {
        _drives: (home, other),
        source,
        target,
        journal,
        id,
    };
    (moved, folder)
}

#[test]
fn a_file_that_cannot_be_deleted_at_the_target_is_not_copied_twice() {
    let (m, folder) = moved_file();
    set_mode(&folder, 0o500);
    let result = m.undo(Default::default(), &JobHandle::silent());
    set_mode(&folder, 0o700);
    let reasons: Vec<_> = result.failed.iter().map(|(_, reason)| *reason).collect();
    assert_eq!(reasons, [UndoError::Denied, UndoError::Partial]);
    assert_eq!(fs::read(m.source.path()).unwrap(), b"payload");
    assert_eq!(fs::read(m.target.path()).unwrap(), b"payload");
    let copy = fs::metadata(m.source.path()).unwrap().ino();
    let result = m.undo(Default::default(), &JobHandle::silent());
    assert!(result.failed.is_empty(), "{:?}", result.failed);
    assert!(m.undone() && !m.target.path().exists());
    assert_eq!(fs::metadata(m.source.path()).unwrap().ino(), copy);
}

#[test]
fn a_copy_brought_back_and_replaced_since_keeps_the_file_at_the_target() {
    let (m, folder) = moved_file();
    set_mode(&folder, 0o500);
    m.undo(Default::default(), &JobHandle::silent());
    set_mode(&folder, 0o700);
    // Renamed over the copy: ext4 would hand a delete-and-rewrite the same inode again.
    let other = m.source.path().with_extension("other");
    fs::write(&other, "payload").unwrap();
    fs::rename(&other, m.source.path()).unwrap();
    let result = m.undo(Default::default(), &JobHandle::silent());
    assert_eq!(result.failed, [(m.target.clone(), UndoError::Retained)]);
    assert_eq!(fs::read(m.target.path()).unwrap(), b"payload");
    assert!(!m.undone());
}

#[test]
fn a_single_file_changed_while_it_is_copied_back_is_kept() {
    let (m, _) = moved_file();
    let changing = m.target.path().to_path_buf();
    let hooks = crate::safe_remove::Hooks {
        before_check: Some(std::rc::Rc::new(move |_| {
            fs::write(&changing, "newer payload").unwrap();
        })),
        ..Default::default()
    };
    let result = m.undo(hooks, &JobHandle::silent());
    assert_eq!(result.failed, [(m.target.clone(), UndoError::Retained)]);
    assert_eq!(fs::read(m.target.path()).unwrap(), b"newer payload");
    assert_eq!(fs::read(m.source.path()).unwrap(), b"payload");
    let result = m.undo(Default::default(), &JobHandle::silent());
    assert_eq!(result.failed, [(m.target.clone(), UndoError::Changed)]);
    assert_eq!(fs::read(m.target.path()).unwrap(), b"newer payload");
}

#[test]
fn too_little_room_at_the_original_place_copies_nothing() {
    let (m, _) = moved_file();
    SPACE.set(Some(3));
    let result = m.undo(Default::default(), &JobHandle::silent());
    SPACE.set(None);
    assert_eq!(result.failed, [(m.target.clone(), UndoError::NoSpace)]);
    assert!(!m.source.path().exists());
    assert_eq!(fs::read(m.target.path()).unwrap(), b"payload");
    let result = m.undo(Default::default(), &JobHandle::silent());
    assert!(result.failed.is_empty() && m.undone());
}

#[test]
fn the_rest_is_merged_only_into_the_folder_this_undo_made() {
    let m = Moved::new(|_| {});
    let late = m.there("late");
    let hooks = crate::safe_remove::Hooks {
        before_check: Some(std::rc::Rc::new(move |path| {
            if path.path().ends_with("a") {
                fs::write(&late, "new").unwrap();
            }
        })),
        ..Default::default()
    };
    m.undo(hooks, &JobHandle::silent());
    // Somebody moves the half restored folder away and puts another one there.
    fs::rename(m.source.path(), m.source.path().with_file_name("away")).unwrap();
    fs::create_dir(m.source.path()).unwrap();
    let result = m.undo(Default::default(), &JobHandle::silent());
    assert_eq!(result.failed, [(m.target.clone(), UndoError::Conflict)]);
    assert!(fs::read_dir(m.source.path()).unwrap().next().is_none());
    assert_eq!(fs::read(m.there("late")).unwrap(), b"new");
}

#[test]
fn a_foreign_file_inside_the_restored_folder_is_not_replaced() {
    let m = Moved::new(|_| {});
    let (late, mine) = (m.there("late"), m.here("late"));
    let hooks = crate::safe_remove::Hooks {
        before_check: Some(std::rc::Rc::new(move |path| {
            if path.path().ends_with("a") {
                fs::write(&late, "new").unwrap();
                fs::write(&mine, "mine").unwrap();
            }
        })),
        ..Default::default()
    };
    m.undo(hooks, &JobHandle::silent());
    let result = m.undo(Default::default(), &JobHandle::silent());
    assert_eq!(result.failed, [(m.target.clone(), UndoError::Conflict)]);
    assert_eq!(fs::read(m.here("late")).unwrap(), b"mine");
    assert_eq!(fs::read(m.there("late")).unwrap(), b"new");
}

/// `tree` with a file that the move can copy but not delete.
fn partly_moved(strategy: ops::MoveStrategy) -> (tempfile::TempDir, ops::OpReport) {
    let tmp = tempfile::tempdir().unwrap();
    let source = p(tmp.path().join("in/tree"));
    fs::create_dir_all(source.path().join("locked")).unwrap();
    fs::create_dir(tmp.path().join("out")).unwrap();
    fs::write(source.path().join("a"), "alpha").unwrap();
    fs::write(source.path().join("locked/x"), "chi").unwrap();
    set_mode(&source.path().join("locked"), 0o500);
    let out = p(tmp.path().join("out"));
    let job = JobHandle::silent();
    let report = ops::move_with_strategy(
        &LocalVfs,
        std::slice::from_ref(&source),
        &LocalVfs,
        &out,
        None,
        &job,
        strategy,
    );
    set_mode(&source.path().join("locked"), 0o700);
    (tmp, report)
}

#[test]
fn a_partly_failed_move_says_that_copies_lie_in_both_places() {
    let (tmp, report) = partly_moved(ops::MoveStrategy::ForceCopy);
    assert_eq!(report.failed.len(), 1, "{:?}", report.failed);
    assert!(tmp.path().join("in/tree/locked/x").exists());
    let kept = p(tmp.path().join("out/tree/locked/x"));
    let left = p(tmp.path().join("in/tree/locked/x"));
    assert_eq!(report.kept_copies, [(left, kept)]);
    let source = p(tmp.path().join("in/tree"));
    assert_eq!(report.warnings, [(source, "partlyMoved".to_owned())]);
}

#[test]
fn a_complete_move_reports_no_copies_in_both_places() {
    let (home, other) = two_drives();
    let source = p(home.path().join("a"));
    fs::write(source.path(), "alpha").unwrap();
    let report = move_across(&[source], other.path());
    assert!(report.kept_copies.is_empty() && report.warnings.is_empty());
}

#[test]
fn undo_after_a_partly_failed_move_names_the_copies_it_leaves() {
    let (tmp, report) = partly_moved(ops::MoveStrategy::ForceCopy);
    let directories: Vec<_> = report.created_dirs.iter().map(|dir| &dir.path).collect();
    let files: Vec<_> = report
        .created
        .iter()
        .filter(|(_, target)| !directories.contains(&target))
        .cloned()
        .collect();
    assert_eq!(files.len(), 1);
    let journal = UndoJournal::new();
    let id = journal
        .record_move_with_dirs(
            &files,
            false,
            report.created_dirs,
            report.removed_source_dirs,
        )
        .unwrap()
        .unwrap();
    journal.note_kept_copies(id, report.kept_copies);
    let result = journal.undo(id, &LocalVfs, &JobHandle::silent()).unwrap();
    assert!(result.failed.is_empty(), "{:?}", result.failed);
    assert_eq!(result.done.len(), 1);
    let kept = tmp.path().join("out/tree/locked/x");
    assert_eq!(result.kept_copies, [p(&kept)]);
    assert_eq!(fs::read(&kept).unwrap(), b"chi");
    assert_eq!(
        fs::read(tmp.path().join("in/tree/locked/x")).unwrap(),
        b"chi"
    );
}

#[test]
fn a_kept_copy_that_is_gone_meanwhile_is_not_mentioned() {
    let (tmp, report) = partly_moved(ops::MoveStrategy::ForceCopy);
    let moved = (
        p(tmp.path().join("in/tree/a")),
        p(tmp.path().join("out/tree/a")),
    );
    let journal = UndoJournal::new();
    let id = journal.record_move(&[moved], false).unwrap().unwrap();
    journal.note_kept_copies(id, report.kept_copies);
    set_mode(&tmp.path().join("out/tree/locked"), 0o700);
    fs::remove_file(tmp.path().join("out/tree/locked/x")).unwrap();
    let result = journal.undo(id, &LocalVfs, &JobHandle::silent()).unwrap();
    assert!(result.failed.is_empty() && result.kept_copies.is_empty());
}

#[test]
fn what_an_earlier_attempt_brought_back_is_remembered_over_a_cancelled_one() {
    let m = Moved::new(|_| {});
    // First attempt: everything is copied back, then it is cancelled while removing.
    let job = JobHandle::silent();
    let stop = job.clone();
    let hooks = crate::safe_remove::Hooks {
        before_check: Some(std::rc::Rc::new(move |_| stop.cancel())),
        ..Default::default()
    };
    assert!(m.undo(hooks, &job).cancelled);
    assert!(m.there("b").exists() && m.here("b").exists());
    let copy = fs::metadata(m.here("b")).unwrap().ino();
    // Second attempt: cancelled at a new file, before it comes to `b` again.
    fs::write(m.there("0-new"), "new").unwrap();
    let job = JobHandle::silent();
    let stop = job.clone();
    let hooks = crate::safe_remove::Hooks {
        published: Some(std::rc::Rc::new(move |_| stop.cancel())),
        ..Default::default()
    };
    assert!(m.undo(hooks, &job).cancelled);
    assert!(m.there("b").exists());
    let result = m.undo(Default::default(), &JobHandle::silent());
    assert!(result.failed.is_empty(), "{:?}", result.failed);
    assert!(m.undone() && !m.target.path().exists());
    assert_eq!(fs::metadata(m.here("b")).unwrap().ino(), copy);
    assert_eq!(fs::read(m.here("0-new")).unwrap(), b"new");
}

/// Runs the calling test once more in a user and mount namespace of its own, where it may
/// mount. Says whether this already is that run; where such namespaces are off, it is skipped.
fn in_namespace(test: &str) -> bool {
    use std::process::Command;
    if std::env::var_os("DUALFILE_TEST_NAMESPACE").is_some() {
        return true;
    }
    let unshare = || {
        let mut command = Command::new("unshare");
        command.arg("-Urm");
        command
    };
    if !unshare().arg("true").status().is_ok_and(|s| s.success()) {
        eprintln!("übersprungen: keine eigenen Namensräume ({test})");
        return false;
    }
    let status = unshare()
        .arg(std::env::current_exe().unwrap())
        .args(["--exact", test, "--nocapture"])
        .env("DUALFILE_TEST_NAMESPACE", "1")
        .status()
        .unwrap();
    assert!(status.success(), "{test} im eigenen Namensraum");
    false
}
/// Another drive at `path`, holding one file `x`.
fn mount_drive(path: &Path) {
    let mount = std::process::Command::new("mount")
        .args(["-t", "tmpfs", "none"])
        .arg(path)
        .status();
    assert!(mount.unwrap().success());
    fs::write(path.join("x"), "chi").unwrap();
}
/// What `x` on that drive holds now; the drive goes, so that the folders can be cleared.
fn unmount_drive(path: &Path) -> Option<Vec<u8>> {
    let content = fs::read(path.join("x")).ok();
    let unmount = std::process::Command::new("umount").arg(path).status();
    assert!(unmount.unwrap().success());
    content
}

#[test]
fn a_move_takes_nothing_out_of_a_drive_mounted_inside_the_folder() {
    if !in_namespace(
        "undo::drive_tests::a_move_takes_nothing_out_of_a_drive_mounted_inside_the_folder",
    ) {
        return;
    }
    let (home, other) = two_drives();
    let source = p(home.path().join("tree"));
    let stick = source.path().join("stick");
    fs::create_dir_all(&stick).unwrap();
    fs::write(source.path().join("a"), "alpha").unwrap();
    mount_drive(&stick);
    let report = move_across(std::slice::from_ref(&source), other.path());
    assert_eq!(unmount_drive(&stick).unwrap(), b"chi");
    assert!(!other.path().join("tree/stick").exists());
    assert_eq!(report.failed.len(), 1, "{:?}", report.failed);
    assert_eq!(report.failed[0].0, p(&stick));
    assert!(matches!(report.failed[0].1, Error::MountPoint(_)));
    // Everything else has moved; nothing lies in both places.
    assert!(stick.is_dir() && !source.path().join("a").exists());
    assert_eq!(fs::read(other.path().join("tree/a")).unwrap(), b"alpha");
    assert!(report.warnings.is_empty() && report.kept_copies.is_empty());
}

#[test]
fn undo_takes_nothing_out_of_a_drive_mounted_into_the_moved_folder_since() {
    if !in_namespace(
        "undo::drive_tests::undo_takes_nothing_out_of_a_drive_mounted_into_the_moved_folder_since",
    ) {
        return;
    }
    let m = Moved::new(|_| {});
    fs::create_dir(m.there("stick")).unwrap();
    mount_drive(&m.there("stick"));
    let result = m.undo(Default::default(), &JobHandle::silent());
    assert_eq!(unmount_drive(&m.there("stick")).unwrap(), b"chi");
    assert!(!m.here("stick").exists());
    assert_eq!(result.failed, [(m.target.clone(), UndoError::Partial)]);
    assert!(!m.undone());
    // Everything else is back; nothing lies in both places.
    assert_eq!(fs::read(m.here("a")).unwrap(), b"alpha");
    assert!(m.there("stick").is_dir() && !m.there("a").exists());
    // Without the drive the rest follows.
    let result = m.undo(Default::default(), &JobHandle::silent());
    assert!(result.failed.is_empty(), "{:?}", result.failed);
    assert!(m.undone() && !m.target.path().exists());
}

#[test]
fn a_kept_copy_is_only_mentioned_while_both_are_what_the_move_left() {
    for original_goes in [false, true] {
        let (tmp, report) = partly_moved(ops::MoveStrategy::ForceCopy);
        let moved = (
            p(tmp.path().join("in/tree/a")),
            p(tmp.path().join("out/tree/a")),
        );
        let journal = UndoJournal::new();
        let id = journal.record_move(&[moved], false).unwrap().unwrap();
        journal.note_kept_copies(id, report.kept_copies);
        if original_goes {
            fs::remove_file(tmp.path().join("in/tree/locked/x")).unwrap();
        } else {
            // Something else lies under the name of the copy now.
            set_mode(&tmp.path().join("out/tree/locked"), 0o700);
            fs::write(tmp.path().join("out/tree/locked/y"), "other").unwrap();
            let copy = tmp.path().join("out/tree/locked/x");
            fs::rename(tmp.path().join("out/tree/locked/y"), copy).unwrap();
        }
        let result = journal.undo(id, &LocalVfs, &JobHandle::silent()).unwrap();
        assert!(result.failed.is_empty(), "{:?}", result.failed);
        assert_eq!(result.kept_copies, [], "{original_goes}");
        set_mode(&tmp.path().join("out/tree/locked"), 0o700);
    }
}

#[test]
fn undo_takes_nothing_out_of_a_drive_mounted_over_the_moved_folder() {
    if !in_namespace(
        "undo::drive_tests::undo_takes_nothing_out_of_a_drive_mounted_over_the_moved_folder",
    ) {
        return;
    }
    for begun in [false, true] {
        let m = Moved::new(|_| {});
        if begun {
            // A first attempt that stopped half way: the next one does not try to rename.
            let job = JobHandle::silent();
            let stop = job.clone();
            let hooks = crate::safe_remove::Hooks {
                before_check: Some(std::rc::Rc::new(move |_| stop.cancel())),
                ..Default::default()
            };
            assert!(m.undo(hooks, &job).cancelled);
        }
        mount_drive(m.target.path());
        let result = m.undo(Default::default(), &JobHandle::silent());
        assert_eq!(unmount_drive(m.target.path()).unwrap(), b"chi", "{begun}");
        assert!(!m.here("x").exists() && !m.undone());
        assert_eq!(result.failed.len(), 1, "{:?}", result.failed);
        // Without the drive the folder comes back.
        let result = m.undo(Default::default(), &JobHandle::silent());
        assert!(result.failed.is_empty(), "{:?}", result.failed);
        assert!(m.undone() && !m.target.path().exists());
        assert_eq!(fs::read(m.here("b")).unwrap(), b"beta");
    }
}

#[test]
fn a_folder_bound_into_the_tree_is_left_alone_without_a_mount_id_from_statx() {
    if !in_namespace(
        "undo::drive_tests::a_folder_bound_into_the_tree_is_left_alone_without_a_mount_id_from_statx",
    ) {
        return;
    }
    let (home, other) = two_drives();
    let source = p(home.path().join("tree"));
    let (bound, elsewhere) = (source.path().join("bound"), home.path().join("elsewhere"));
    fs::create_dir_all(&bound).unwrap();
    fs::create_dir(&elsewhere).unwrap();
    fs::write(elsewhere.join("x"), "chi").unwrap();
    let mut bind = std::process::Command::new("mount");
    bind.arg("--bind").arg(&elsewhere).arg(&bound);
    assert!(bind.status().unwrap().success());
    crate::safe_remove::HOOKS.set(crate::safe_remove::Hooks {
        no_mount_id: true,
        ..Default::default()
    });
    let report = move_across(std::slice::from_ref(&source), other.path());
    crate::safe_remove::HOOKS.set(Default::default());
    assert_eq!(unmount_drive(&bound).unwrap(), b"chi");
    assert_eq!(fs::read(elsewhere.join("x")).unwrap(), b"chi");
    assert!(matches!(
        report.failed.as_slice(),
        [(_, Error::MountPoint(_))]
    ));
}

#[test]
fn folders_inside_a_folder_move_without_a_mount_id_from_statx() {
    let (home, other) = two_drives();
    let source = p(home.path().join("tree"));
    fs::create_dir_all(source.path().join("sub/deeper")).unwrap();
    fs::write(source.path().join("sub/deeper/a"), "alpha").unwrap();
    crate::safe_remove::HOOKS.set(crate::safe_remove::Hooks {
        no_mount_id: true,
        ..Default::default()
    });
    let report = move_across(std::slice::from_ref(&source), other.path());
    crate::safe_remove::HOOKS.set(Default::default());
    assert!(report.failed.is_empty(), "{:?}", report.failed);
    assert!(!source.path().exists());
    let moved = other.path().join("tree/sub/deeper/a");
    assert_eq!(fs::read(moved).unwrap(), b"alpha");
}
