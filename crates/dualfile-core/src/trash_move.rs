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
use crate::safe_remove::{look, same_bytes};
use crate::vfs::{LocalVfs, VPath};

// Preserve the more specific reason when the checked move failed.
type TrashResult<T> = std::result::Result<T, (trash::Error, Option<Error>)>;

/// Moves `path` to the trash and reports the payload's device and inode if available.
pub(crate) fn delete(path: &Path, job: &JobHandle) -> TrashResult<Option<(u64, u64)>> {
    let mut payload = None;
    with_mover(job, |across| {
        payload = trash::os_limited::delete_with(path, across)?;
        Ok(())
    })?;
    // Read at the place it was moved to: what lies at `path` may have changed just before.
    Ok(payload
        .and_then(|to| fs::symlink_metadata(to).ok())
        .map(|m| (m.dev(), m.ino())))
}

/// Brings `items` back to their original places; see [`delete`] for the error.
pub(crate) fn restore(items: Vec<trash::TrashItem>) -> TrashResult<()> {
    with_mover(&JobHandle::silent(), |across| {
        trash::os_limited::restore_all_with(items, across)
    })
}

fn with_mover(
    job: &JobHandle,
    run: impl FnOnce(trash::os_limited::MoveAcross<'_>) -> std::result::Result<(), trash::Error>,
) -> TrashResult<()> {
    let mut reason = None;
    let result = run(&mut |from, to| {
        reason = None;
        move_across(from, to, job).map_err(|(error, target_kept)| {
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
fn move_across(from: &Path, to: &Path, job: &JobHandle) -> std::result::Result<(), (Error, bool)> {
    let early = |error| (error, false);
    let meta = fs::symlink_metadata(from)
        .map_err(|e| early(from_io("Papierkorb-Eintrag prüfen", from, e)))?;
    removable(from, meta.is_dir(), job).map_err(early)?;
    if meta.is_symlink() {
        // Without the check of a move whether the target lies inside the source: that follows
        // the link, and a link to the home folder would be refused.
        return move_link(from, to);
    }
    let source = VPath::local(from).map_err(early)?;
    let target = VPath::local(to).map_err(early)?;
    let job = job.with_verify(VerifyMode::Sha256);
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
        // Once something is removed a cancel is no longer harmless: report what stayed.
        true if report.cancelled && report.done.is_empty() => Error::Cancelled,
        true if report.skipped.contains(&source) => return Err(early(Error::Exists(to.into()))),
        true => Error::SourceRetained(from.into()),
    };
    if report.done.is_empty() {
        discard(&report, from, to);
    }
    Err((error, fs::symlink_metadata(to).is_ok()))
}

fn move_link(from: &Path, to: &Path) -> std::result::Result<(), (Error, bool)> {
    let early = |error| (error, false);
    let source = VPath::local(from).map_err(early)?;
    let target = VPath::local(to).map_err(early)?;
    let original = look(&LocalVfs, &source).map_err(early)?;
    let link = original
        .link_text()
        .ok_or_else(|| early(Error::ChangedSincePlan(from.into())))?;
    std::os::unix::fs::symlink(link, to).map_err(|e| early(from_io("Link anlegen", to, e)))?;
    let late = |error| (error, fs::symlink_metadata(to).is_ok());
    let copy = look(&LocalVfs, &target).map_err(late)?;
    #[cfg(test)]
    if let Some(hook) = crate::safe_remove::HOOKS.with_borrow(|hooks| hooks.published.clone()) {
        hook(&target);
    }
    // Never unlink the destination on failure. Its name may already belong to someone else.
    if look(&LocalVfs, &source).map_err(late)? != original {
        return Err(late(Error::ChangedSincePlan(from.into())));
    }
    if copy.link_text() != Some(link) || look(&LocalVfs, &target).map_err(late)? != copy {
        return Err(late(Error::ChangedSincePlan(to.into())));
    }
    fs::remove_file(from).map_err(|e| late(from_io("Quelle entfernen", from, e)))
}

/// Refuses before the copy what could not be removed after it: every folder that holds something
/// must be writable. Otherwise a folder would end up partly here and partly in the trash.
fn removable(path: &Path, folder: bool, job: &JobHandle) -> Result<()> {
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
            if job.checkpoint() {
                return Err(Error::Cancelled);
            }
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
    for (source, target) in &report.kept_copies {
        let Some(proof) = report.proofs.get(source) else {
            continue;
        };
        if proof.target.link_text().is_some()
            && look(&LocalVfs, source).is_ok_and(|now| now == proof.source)
            && look(&LocalVfs, target).is_ok_and(|now| now == proof.target)
        {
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
        let result = move_across(from, to, &JobHandle::silent());
        HOOKS.set(Hooks::default());
        result.unwrap_err()
    }

    #[test]
    fn a_cancel_during_removal_keeps_the_copy_and_is_not_a_plain_cancel() {
        let (home, drive) = two_drives();
        let (from, to) = (drive.path().join("tree"), home.path().join("tree"));
        folder(&from);
        let job = JobHandle::silent();
        let cancel = job.clone();
        let seen = std::cell::Cell::new(0);
        HOOKS.set(Hooks {
            before_check: Some(Rc::new(move |_: &VPath| {
                if seen.replace(seen.get() + 1) == 1 {
                    cancel.cancel();
                }
            })),
            ..Hooks::default()
        });
        let result = move_across(&from, &to, &job);
        HOOKS.set(Hooks::default());
        let (error, target_kept) = result.unwrap_err();
        assert!(matches!(error, Error::SourceRetained(_)) && target_kept);
        assert_eq!(fs::read(to.join("a")).unwrap(), b"alpha");
        assert_eq!(fs::read(to.join("b")).unwrap(), b"beta");
        assert!(from.exists() && fs::read_dir(&from).unwrap().count() < 2);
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
        let (error, target_kept) = move_across(&from, &to, &JobHandle::silent()).unwrap_err();
        assert!(matches!(error, Error::Exists(_)) && !target_kept);
        assert_eq!(fs::read(&to).unwrap(), b"foreign");
        assert!(from.join("a").exists());
    }

    #[test]
    fn a_changed_source_leaves_the_published_link_in_the_trash() {
        let (home, drive) = two_drives();
        let (from, to) = (drive.path().join("link"), home.path().join("link"));
        std::os::unix::fs::symlink("original", &from).unwrap();
        let source = from.clone();
        let hooks = Hooks {
            published: Some(Rc::new(move |_| {
                fs::remove_file(&source).unwrap();
                fs::write(&source, "foreign").unwrap();
            })),
            ..Hooks::default()
        };
        let (_, target_kept) = hooked(hooks, &from, &to);
        assert_eq!(fs::read_link(&to).unwrap(), Path::new("original"));
        assert!(target_kept);
    }

    #[test]
    fn a_replaced_link_target_never_costs_the_source() {
        for change_source in [false, true] {
            let (home, drive) = two_drives();
            let (from, to) = (drive.path().join("link"), home.path().join("link"));
            std::os::unix::fs::symlink("original", &from).unwrap();
            let source = from.clone();
            let hooks = Hooks {
                published: Some(Rc::new(move |path| {
                    fs::remove_file(path.path()).unwrap();
                    fs::write(path.path(), "foreign").unwrap();
                    if change_source {
                        fs::remove_file(&source).unwrap();
                        std::os::unix::fs::symlink("changed", &source).unwrap();
                    }
                })),
                ..Hooks::default()
            };
            hooked(hooks, &from, &to);
            assert!(from.is_symlink());
            assert_eq!(fs::read(&to).unwrap(), b"foreign");
        }
    }

    #[test]
    fn discard_leaves_a_foreign_link_in_a_copied_folder() {
        let (home, drive) = two_drives();
        let (from, to) = (drive.path().join("tree"), home.path().join("tree"));
        fs::create_dir(&from).unwrap();
        std::os::unix::fs::symlink("original", from.join("link")).unwrap();
        let target = to.join("link");
        let hooks = Hooks {
            before_check: Some(Rc::new(move |_| {
                fs::remove_file(&target).unwrap();
                std::os::unix::fs::symlink("foreign", &target).unwrap();
            })),
            ..Hooks::default()
        };
        hooked(hooks, &from, &to);
        assert_eq!(
            fs::read_link(from.join("link")).unwrap(),
            Path::new("original")
        );
        assert_eq!(
            fs::read_link(to.join("link")).unwrap(),
            Path::new("foreign")
        );
    }
}
