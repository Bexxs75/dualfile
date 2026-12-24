//! Trash over a drive boundary (#153): an item of a drive without a trash of its own goes to the
//! home trash, and comes back from there, by the checked move of the app. The vendored `trash`
//! crate only renames; it calls [`move_across`] where that is impossible.
use std::collections::HashMap;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

use rustix::fs::{accessat, Access, AtFlags, CWD};
use trash::os_limited::MoveFailure;

use crate::error::{from_io, Error, Result};
use crate::ops::{move_as, JobHandle, OpReport, VerifyMode};
use crate::safe_remove::same_bytes;
use crate::vfs::{LocalVfs, VPath};

/// Moves `path` to the trash. The second value is the reason if the checked move failed; it says
/// more than the error of the crate.
pub(crate) fn delete(path: &Path) -> std::result::Result<(), (trash::Error, Option<Error>)> {
    with_mover(|across| trash::os_limited::delete_with(path, across))
}

/// Brings `items` back to their original places; see [`delete`] for the error.
pub(crate) fn restore(
    items: Vec<trash::TrashItem>,
) -> std::result::Result<(), (trash::Error, Option<Error>)> {
    with_mover(|across| trash::os_limited::restore_all_with(items, across))
}

fn with_mover(
    run: impl FnOnce(trash::os_limited::MoveAcross<'_>) -> std::result::Result<(), trash::Error>,
) -> std::result::Result<(), (trash::Error, Option<Error>)> {
    let mut reason = None;
    let result = run(&mut |from, to| {
        reason = None;
        move_across(from, to).map_err(|(error, target_kept)| {
            let kind = match &error {
                // The crate then tries the next name in the trash.
                Error::Exists(_) => std::io::ErrorKind::AlreadyExists,
                _ => std::io::ErrorKind::Other,
            };
            let source = std::io::Error::new(kind, error.to_string());
            reason = Some(error);
            MoveFailure {
                source,
                target_kept,
            }
        })
    });
    result.map_err(|error| (error, reason))
}

/// Copies, reads the copy back, compares, and only then removes the source. If nothing could be
/// removed, the copy goes again; otherwise it stays (`true`), as part of it is the only one.
fn move_across(from: &Path, to: &Path) -> std::result::Result<(), (Error, bool)> {
    let early = |error| (error, false);
    let meta = fs::symlink_metadata(from)
        .map_err(|e| early(from_io("Papierkorb-Eintrag prüfen", from, e)))?;
    removable(from, meta.is_dir()).map_err(early)?;
    if meta.is_symlink() {
        // Without the check of a move whether the target lies inside the source: that follows
        // the link, and a link to the home folder would be refused.
        return move_link(from, to).map_err(early);
    }
    let source = VPath::local(from).map_err(early)?;
    let target = VPath::local(to).map_err(early)?;
    let job = JobHandle::silent().with_verify(VerifyMode::Sha256);
    let mut report = move_as(
        &LocalVfs,
        &source,
        &LocalVfs,
        &target,
        &HashMap::new(),
        &job,
    );
    if report.done.contains(&source) {
        return Ok(());
    }
    let error = match report.failed.is_empty() {
        false => report.failed.remove(0).1,
        true if report.skipped.contains(&source) => return Err(early(Error::Exists(to.into()))),
        true => Error::SourceRetained(from.into()),
    };
    if report.done.is_empty() {
        discard(&report, from, to);
    }
    Err((error, fs::symlink_metadata(to).is_ok()))
}

fn move_link(from: &Path, to: &Path) -> Result<()> {
    let read = || fs::read_link(from).map_err(|e| from_io("Linkziel lesen", from, e));
    let link = read()?;
    std::os::unix::fs::symlink(&link, to).map_err(|e| from_io("Link anlegen", to, e))?;
    let removed = read().and_then(|now| match now == link {
        true => fs::remove_file(from).map_err(|e| from_io("Quelle entfernen", from, e)),
        false => Err(Error::ChangedSincePlan(from.into())),
    });
    if removed.is_err() {
        let _ = fs::remove_file(to);
    }
    removed
}

/// Refuses before the copy what could not be removed after it: every folder that holds something
/// must be writable. Otherwise a folder would end up partly here and partly in the trash.
fn removable(path: &Path, folder: bool) -> Result<()> {
    let writable = |dir: &Path| {
        accessat(
            CWD,
            dir,
            Access::WRITE_OK | Access::EXEC_OK,
            AtFlags::EACCESS,
        )
        .map_err(|e| from_io("Rechte prüfen", dir, e.into()))
    };
    if let Some(parent) = path.parent() {
        writable(parent)?;
    }
    let mut dirs = Vec::new();
    if folder {
        dirs.push(path.to_path_buf());
    }
    while let Some(dir) = dirs.pop() {
        let fail = |e| from_io("Ordner lesen", &dir, e);
        let mut empty = true;
        for entry in fs::read_dir(&dir).map_err(fail)? {
            let entry = entry.map_err(fail)?;
            empty = false;
            if entry.file_type().map_err(fail)?.is_dir() {
                dirs.push(entry.path());
            }
        }
        if !empty {
            writable(&dir)?;
        }
    }
    Ok(())
}

/// Removes the copy of a move that removed nothing: only files, links and folders that move
/// created itself, and only files whose source still holds the same. The rest stays.
fn discard(report: &OpReport, from: &Path, to: &Path) {
    let same = |target: &VPath| -> Option<bool> {
        let below = target.path().strip_prefix(to).ok()?;
        let source = match below.as_os_str().is_empty() {
            true => from.to_path_buf(),
            false => from.join(below),
        };
        let mut copy = fs::File::open(target.path()).ok()?;
        let mut original = fs::File::open(source).ok()?;
        same_bytes(&mut original, &mut copy, target, &JobHandle::silent()).ok()
    };
    for (target, inode) in &report.written {
        let path = target.path();
        if fs::symlink_metadata(path).is_ok_and(|meta| (meta.dev(), meta.ino()) == *inode)
            && same(target) == Some(true)
        {
            let _ = fs::remove_file(path);
        }
    }
    for (_, target) in &report.kept_copies {
        if target.path().is_symlink() {
            let _ = fs::remove_file(target.path());
        }
    }
    for dir in report.created_dirs.iter().rev() {
        if dir.matches_current() {
            let _ = fs::remove_dir(dir.path.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::safe_remove::{Hooks, HOOKS};
    use crate::undo::drive_tests::two_drives;
    use std::rc::Rc;

    fn folder(at: &Path) {
        fs::create_dir(at).unwrap();
        fs::write(at.join("a"), "alpha").unwrap();
        fs::write(at.join("b"), "beta").unwrap();
    }
    fn hooked(hooks: Hooks, from: &Path, to: &Path) -> (Error, bool) {
        HOOKS.set(hooks);
        let result = move_across(from, to);
        HOOKS.set(Hooks::default());
        result.unwrap_err()
    }

    #[test]
    fn a_move_that_removed_something_keeps_its_copy() {
        let (home, drive) = two_drives();
        let (from, to) = (drive.path().join("tree"), home.path().join("tree"));
        folder(&from);
        let source = from.clone();
        // `b` changes after `a` was removed.
        let hooks = Hooks {
            before_check: Some(Rc::new(move |path| {
                if path.path().ends_with("b") && !source.join("a").exists() {
                    fs::write(source.join("b"), "beta, newer").unwrap();
                }
            })),
            ..Hooks::default()
        };
        let (_, target_kept) = hooked(hooks, &from, &to);
        assert!(target_kept);
        assert_eq!(fs::read(to.join("a")).unwrap(), b"alpha");
        assert_eq!(fs::read(from.join("b")).unwrap(), b"beta, newer");
    }

    #[test]
    fn a_damaged_copy_never_costs_the_source() {
        let (home, drive) = two_drives();
        let (from, to) = (drive.path().join("tree"), home.path().join("tree"));
        folder(&from);
        let hooks = Hooks {
            published: Some(Rc::new(|path| {
                if path.path().ends_with("b") {
                    fs::write(path.path(), "BETA").unwrap();
                }
            })),
            ..Hooks::default()
        };
        hooked(hooks, &from, &to);
        assert_eq!(fs::read(from.join("a")).unwrap(), b"alpha");
        assert_eq!(fs::read(from.join("b")).unwrap(), b"beta");
    }

    #[test]
    fn a_taken_name_is_left_alone() {
        let (home, drive) = two_drives();
        let (from, to) = (drive.path().join("tree"), home.path().join("tree"));
        folder(&from);
        fs::write(&to, "foreign").unwrap();
        let (error, target_kept) = move_across(&from, &to).unwrap_err();
        assert!(matches!(error, Error::Exists(_)) && !target_kept);
        assert_eq!(fs::read(&to).unwrap(), b"foreign");
        assert!(from.join("a").exists());
    }
}
