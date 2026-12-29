//! Trash for a drive that offers no trash of its own (#153): its root belongs to somebody else,
//! so the item goes to the home trash on another file system. Two real file systems, with the
//! mount table simulated as in `trash_mounts.rs`; the machine's own trash is never touched.
#![cfg(target_os = "linux")]
use dualfile_core::ops::{self, JobHandle};
use dualfile_core::undo::UndoJournal;
use dualfile_core::vfs::{LocalVfs, VPath, Vfs};
use dualfile_core::{error::Error, trash_view};
use std::{
    fs,
    os::unix::fs::{symlink, MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
    process::Command,
};

const CHILD: &str = "DUALFILE_TRASH_OTHER_DRIVE_TEST";

fn mode(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}
fn p(path: &Path) -> VPath {
    VPath::local(path).unwrap()
}
fn names(dir: &Path) -> Vec<String> {
    let entries = fs::read_dir(dir).into_iter().flatten();
    let mut names: Vec<_> = entries
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

struct Places {
    /// A folder of the user on the drive.
    mine: PathBuf,
    trash: PathBuf,
}
impl Places {
    fn in_trash(&self) -> (Vec<String>, Vec<String>) {
        (
            names(&self.trash.join("files")),
            names(&self.trash.join("info")),
        )
    }
    fn restore_all(&self) -> Result<Vec<String>, Error> {
        let ids: Vec<_> = trash_view::list()
            .unwrap()
            .entries
            .into_iter()
            .map(|entry| entry.id)
            .collect();
        trash_view::restore(&ids)
    }
}

/// Runs `test` in a child process, with the drive on a second file system.
fn run(name: &str, test: impl FnOnce(&Places)) {
    if let Some(root) = std::env::var_os(CHILD) {
        let root = PathBuf::from(root);
        test(&Places {
            mine: fs::read_link(root.join("drive")).unwrap().join("mine"),
            trash: root.join("host-data/Trash"),
        });
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let dev = fs::metadata(root.path()).unwrap().dev();
    let drive = ["/dev/shm", "/var/tmp", env!("CARGO_MANIFEST_DIR")]
        .into_iter()
        .filter(|path| fs::metadata(path).is_ok_and(|meta| meta.dev() != dev))
        .find_map(|path| {
            tempfile::Builder::new()
                .prefix("dualfile-test-")
                .tempdir_in(path)
                .ok()
        })
        .expect("ein zweites beschreibbares Dateisystem (etwa /dev/shm)");
    symlink(drive.path(), root.path().join("drive")).unwrap();
    for dir in ["bin", "host-data"] {
        fs::create_dir(root.path().join(dir)).unwrap();
    }
    fs::create_dir(drive.path().join("mine")).unwrap();
    // As the root of a drive that belongs to root: no trash can be created there.
    mode(drive.path(), 0o555);
    fs::write(
        root.path().join("mounts"),
        format!("test {} tmpfs rw 0 0\n", drive.path().display()),
    )
    .unwrap();
    let spawn = root.path().join("bin/flatpak-spawn");
    fs::write(
        &spawn,
        r#"#!/bin/sh
for last; do :; done
[ "$last" = /proc/mounts ] && exec cat "$DUALFILE_TRASH_OTHER_DRIVE_TEST/mounts"
exec /usr/bin/head -c 1048576 "$last"
"#,
    )
    .unwrap();
    mode(&spawn, 0o755);
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name, "--nocapture"])
        .env(CHILD, root.path())
        .env("FLATPAK_ID", "com.dualfileapp.Dualfile")
        .env("HOME", root.path())
        .env("XDG_DATA_HOME", root.path().join("private-data"))
        .env("HOST_XDG_DATA_HOME", root.path().join("host-data"))
        .env(
            "PATH",
            format!("{}/bin:/usr/bin:/bin", root.path().display()),
        )
        .output()
        .unwrap();
    mode(drive.path(), 0o755);
    // So that the folder can be removed whatever the test left behind.
    let _ = Command::new("chmod")
        .args(["-R", "u+rwX"])
        .args([drive.path(), root.path()])
        .output();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn is_root() -> bool {
    // Root may write everywhere: there is no drive without a trash.
    fs::metadata("/proc/self").unwrap().uid() == 0
}

fn tree(at: &Path) {
    fs::create_dir_all(at.join("inner")).unwrap();
    fs::write(at.join("a.txt"), "alpha").unwrap();
    fs::write(at.join("inner/b.txt"), "beta").unwrap();
    symlink("../a.txt", at.join("inner/link")).unwrap();
    mode(&at.join("a.txt"), 0o640);
}
fn assert_tree(at: &Path) {
    assert_eq!(fs::read_to_string(at.join("a.txt")).unwrap(), "alpha");
    assert_eq!(fs::read_to_string(at.join("inner/b.txt")).unwrap(), "beta");
    let link = fs::read_link(at.join("inner/link")).unwrap();
    assert_eq!(link, Path::new("../a.txt"));
    let meta = fs::metadata(at.join("a.txt")).unwrap();
    assert_eq!(meta.permissions().mode() & 0o777, 0o640);
}

#[test]
fn cancelling_during_copy_or_verification_preserves_the_source() {
    use dualfile_core::ops::{ProgressEvent, ProgressSink};
    use std::sync::{Arc, Mutex};

    struct CancelOnBytes {
        job: Mutex<Option<JobHandle>>,
        verifying: bool,
    }
    impl ProgressSink for CancelOnBytes {
        fn event(&self, event: ProgressEvent) {
            let ProgressEvent::BytesCopied {
                bytes, total_bytes, ..
            } = event
            else {
                return;
            };
            // The second half of the byte counter is the SHA-256 readback.
            if bytes > 0 && (bytes > total_bytes / 2) == self.verifying {
                if let Some(job) = self.job.lock().unwrap().take() {
                    job.cancel();
                }
            }
        }
    }

    if is_root() {
        return;
    }
    run(
        "cancelling_during_copy_or_verification_preserves_the_source",
        |places| {
            let folder = places.mine.join("folder");
            tree(&folder);
            for verifying in [false, true] {
                let sink = Arc::new(CancelOnBytes {
                    job: Mutex::new(None),
                    verifying,
                });
                let job = JobHandle::new(sink.clone());
                *sink.job.lock().unwrap() = Some(job.clone());
                let report = ops::trash_items(&LocalVfs, &[p(&folder)], &job);
                assert!(job.is_cancelled() && report.cancelled);
                assert!(report.done.is_empty() && report.failed.is_empty());
                assert_tree(&folder);
                assert_eq!(places.in_trash(), (vec![], vec![]));
            }
        },
    );
}

#[test]
fn a_trashed_item_comes_back_to_its_drive() {
    if is_root() {
        return;
    }
    run("a_trashed_item_comes_back_to_its_drive", |places| {
        let (file, folder) = (places.mine.join("f.txt"), places.mine.join("folder"));
        fs::write(&file, "payload").unwrap();
        tree(&folder);
        for item in [&file, &folder] {
            LocalVfs.trash(&p(item)).unwrap();
            assert!(!item.exists());
        }
        assert_eq!(names(&places.trash.join("files")), ["f.txt", "folder"]);
        assert_tree(&places.trash.join("files/folder"));
        // The trash view brings them back over the drive boundary.
        assert_eq!(places.restore_all().unwrap().len(), 2);
        assert_eq!(fs::read_to_string(&file).unwrap(), "payload");
        assert_tree(&folder);
        assert_eq!(places.in_trash(), (vec![], vec![]));
        // Undo must leave an older copy of the same original in the home trash.
        LocalVfs.trash(&p(&file)).unwrap();
        fs::write(&file, "new").unwrap();
        let job = JobHandle::silent();
        let report = ops::trash_items(&LocalVfs, &[p(&file), p(&folder)], &job);
        assert!(report.failed.is_empty(), "{:?}", report.failed);
        let journal = UndoJournal::new();
        let id = journal.record_trash(&report).unwrap().unwrap();
        let undone = journal.undo(id, &LocalVfs, &job).unwrap();
        assert!(undone.failed.is_empty(), "{:?}", undone.failed);
        assert_eq!(fs::read_to_string(&file).unwrap(), "new");
        assert_tree(&folder);
        assert_eq!(
            fs::read_to_string(places.trash.join("files/f.txt")).unwrap(),
            "payload"
        );
    });
}

#[test]
fn what_cannot_be_removed_stays_whole_and_leaves_nothing_in_the_trash() {
    if is_root() {
        return;
    }
    run(
        "what_cannot_be_removed_stays_whole_and_leaves_nothing_in_the_trash",
        |places| {
            // Nothing can be removed from the folder `inner`.
            let folder = places.mine.join("folder");
            tree(&folder);
            mode(&folder.join("inner"), 0o555);
            let error = LocalVfs.trash(&p(&folder)).unwrap_err();
            assert!(matches!(error, Error::PermissionDenied(_)), "{error:?}");
            assert_tree(&folder);
            assert_eq!(places.in_trash(), (vec![], vec![]));
            // Nothing can be removed from the folder that holds the item.
            mode(&places.mine, 0o555);
            let error = LocalVfs.trash(&p(&folder)).unwrap_err();
            assert!(matches!(error, Error::PermissionDenied(_)), "{error:?}");
            assert_tree(&folder);
            assert_eq!(places.in_trash(), (vec![], vec![]));
            // One file cannot be read: the copy stops, what it had copied goes again.
            mode(&places.mine, 0o755);
            mode(&folder.join("inner"), 0o755);
            mode(&folder.join("inner/b.txt"), 0o000);
            let error = LocalVfs.trash(&p(&folder)).unwrap_err();
            assert!(matches!(error, Error::PermissionDenied(_)), "{error:?}");
            mode(&folder.join("inner/b.txt"), 0o644);
            assert_tree(&folder);
            assert_eq!(places.in_trash(), (vec![], vec![]));
        },
    );
}

#[test]
fn a_link_to_a_folder_is_trashed_as_a_link() {
    if is_root() {
        return;
    }
    run("a_link_to_a_folder_is_trashed_as_a_link", |places| {
        // Also one that leads to where the trash itself lies.
        let home = places.trash.parent().unwrap().to_path_buf();
        fs::write(home.join("keep.txt"), "keep").unwrap();
        let link = places.mine.join("home");
        symlink(&home, &link).unwrap();
        LocalVfs.trash(&p(&link)).unwrap();
        assert!(link.symlink_metadata().is_err());
        let trashed = places.trash.join("files/home");
        assert_eq!(fs::read_link(&trashed).unwrap(), home);
        places.restore_all().unwrap();
        assert_eq!(fs::read_link(&link).unwrap(), home);
        assert_eq!(fs::read_to_string(home.join("keep.txt")).unwrap(), "keep");
        assert_eq!(places.in_trash(), (vec![], vec![]));
    });
}

#[test]
fn a_restore_that_fails_leaves_the_trash_as_it_is() {
    if is_root() {
        return;
    }
    run("a_restore_that_fails_leaves_the_trash_as_it_is", |places| {
        let folder = places.mine.join("folder");
        tree(&folder);
        LocalVfs.trash(&p(&folder)).unwrap();
        let trashed = places.trash.join("files/folder");
        // Taken place: nothing is replaced.
        fs::create_dir(&folder).unwrap();
        let error = places.restore_all().unwrap_err();
        assert!(matches!(error, Error::Exists(_)), "{error:?}");
        assert!(names(&folder).is_empty());
        assert_tree(&trashed);
        fs::remove_dir(&folder).unwrap();
        // One file cannot be read: the begun copy goes again, so that a second try works.
        mode(&trashed.join("inner/b.txt"), 0o000);
        assert!(places.restore_all().is_err());
        assert!(!folder.exists());
        mode(&trashed.join("inner/b.txt"), 0o644);
        assert_tree(&trashed);
        assert_eq!(names(&places.trash.join("info")), ["folder.trashinfo"]);
        places.restore_all().unwrap();
        assert_tree(&folder);
        assert_eq!(places.in_trash(), (vec![], vec![]));
    });
}
