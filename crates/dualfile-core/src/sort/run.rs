use super::{Outcome, Reason, SortPlan, SortRow};
use crate::{
    error::{Error, Result},
    ops::{JobHandle, OpReport, ProgressEvent},
    scan_fs::{self, Meta},
    undo::{UndoError, UndoId, UndoJournal},
    vfs::{FileStat, VPath},
};
use std::collections::HashSet;

#[derive(Default)]
pub struct SortReport {
    pub operations: OpReport,
    pub reasons: Vec<(VPath, Reason)>,
    undo_evidence: Vec<(VPath, VPath, Meta)>,
}

impl SortReport {
    pub fn record_undo(
        &self,
        journal: &UndoJournal,
    ) -> (std::result::Result<Option<UndoId>, UndoError>, bool) {
        let moves: Vec<_> = self
            .undo_evidence
            .iter()
            .filter_map(|(source, target, observed)| {
                let current = scan_fs::metadata(target.path()).ok()?;
                if !current.file
                    || current.identity != observed.identity
                    || current.len != observed.len
                    || current.modified != observed.modified
                {
                    return None;
                }
                Some((
                    source.clone(),
                    target.clone(),
                    FileStat {
                        size: observed.len,
                        modified: observed.modified,
                    },
                ))
            })
            .collect();
        let incomplete = moves.len() != self.undo_evidence.len();
        let recorded = journal.record_reviewed_moves(moves, self.operations.created_dirs.clone());
        (recorded, incomplete)
    }
}

pub fn select<'a>(plan: &'a SortPlan, names: &[String]) -> Result<Vec<&'a SortRow>> {
    if names.is_empty() || names.len() > plan.rows.len() {
        return Err(Error::InvalidInput("sortSelection"));
    }
    let requested: HashSet<_> = names.iter().collect();
    let rows: Vec<_> = plan
        .rows
        .iter()
        .filter(|row| row.outcome == Outcome::Move && requested.contains(&row.name))
        .collect();
    if rows.len() != names.len() || requested.len() != names.len() {
        return Err(Error::InvalidInput("sortSelection"));
    }
    Ok(rows)
}

pub fn run(plan: &SortPlan, names: &[String], job: &JobHandle) -> Result<SortReport> {
    run_with_hook(plan, names, job, |_, _| {})
}

pub(super) fn run_with_hook(
    plan: &SortPlan,
    names: &[String],
    job: &JobHandle,
    #[allow(unused_variables)] mut hook: impl FnMut(&SortRow, bool),
) -> Result<SortReport> {
    let rows = select(plan, names)?;
    let mut report = SortReport::default();
    for row in rows {
        if job.checkpoint() {
            report.operations.cancelled = true;
            break;
        }
        let source = plan
            .source_dir
            .join_entry(&row.name)
            .unwrap_or_else(|_| plan.source_dir.clone());
        let paths = (|| {
            let actual_source = plan.resolved_source.join(&row.name)?;
            let relative = row
                .target_dir
                .as_deref()
                .ok_or(Error::InvalidInput("sortTarget"))?;
            let mut directory = plan.resolved_target.clone();
            for component in relative.split('/') {
                crate::names::validate_name_for(component, plan.profile)?;
                directory = directory.join(component)?;
            }
            let target = directory.join(&row.name)?;
            Ok::<_, Error>((actual_source, directory, target))
        })();
        let Ok((actual_source, directory, target)) = paths else {
            report.reasons.push((source.clone(), Reason::MoveFailed));
            report
                .operations
                .failed
                .push((source.clone(), Error::InvalidInput("sortMoveFailed")));
            job.emit(ProgressEvent::ItemFailed(source));
            continue;
        };
        #[cfg(target_os = "linux")]
        let result = linux::move_row(plan, row, &directory, &mut report.operations, &mut hook);
        #[cfg(not(target_os = "linux"))]
        let result: std::result::Result<Meta, Reason> = Err(Reason::UnsupportedPlace);
        match result {
            Ok(evidence) => {
                report
                    .undo_evidence
                    .push((actual_source, target.clone(), evidence));
                report.operations.done.push(source.clone());
                report.operations.created.push((source.clone(), target));
                report.operations.renamed_in_place = true;
                job.emit(ProgressEvent::ItemDone(source));
            }
            Err(reason) => {
                report.reasons.push((source.clone(), reason));
                if matches!(reason, Reason::MoveFailed | Reason::RollbackFailed) {
                    report
                        .operations
                        .failed
                        .push((source.clone(), Error::InvalidInput("sortMoveFailed")));
                    job.emit(ProgressEvent::ItemFailed(source));
                } else {
                    report.operations.skipped.push(source.clone());
                    job.emit(ProgressEvent::ItemSkipped(source));
                }
            }
        }
    }
    Ok(report)
}

pub(super) fn mount_id(#[allow(unused_variables)] path: &std::path::Path) -> Option<u64> {
    #[cfg(target_os = "linux")]
    return linux::open_directory(path)
        .ok()
        .and_then(|fd| linux::mount(&fd));
    #[cfg(not(target_os = "linux"))]
    None
}

pub(super) fn entry_mount_id(#[allow(unused_variables)] path: &std::path::Path) -> Option<u64> {
    #[cfg(target_os = "linux")]
    return linux::entry_mount(path);
    #[cfg(not(target_os = "linux"))]
    None
}

pub fn writable_directory(#[allow(unused_variables)] path: &std::path::Path) -> bool {
    #[cfg(target_os = "linux")]
    return linux::writable_directory(path);
    #[cfg(not(target_os = "linux"))]
    false
}

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use crate::{names::NameProfile, ops::NAME_SCAN_LIMITS, vfs::CreatedDir};
    use rustix::{
        fd::OwnedFd,
        fs::{
            mkdirat, openat, renameat_with, statat, statx, unlinkat, AtFlags, Dir, Mode, OFlags,
            RenameFlags, StatxFlags, CWD,
        },
        io::Errno,
    };
    use std::{
        fs::File,
        os::unix::fs::MetadataExt,
        path::{Component, Path},
    };

    const DIRECTORY: OFlags = OFlags::DIRECTORY
        .union(OFlags::NOFOLLOW)
        .union(OFlags::CLOEXEC);
    const ENTRY: OFlags = OFlags::PATH.union(OFlags::NOFOLLOW).union(OFlags::CLOEXEC);

    struct NewDir {
        parent: OwnedFd,
        name: std::ffi::OsString,
        evidence: CreatedDir,
    }

    pub(super) fn mount(fd: &OwnedFd) -> Option<u64> {
        let stat = statx(fd, "", AtFlags::EMPTY_PATH, StatxFlags::MNT_ID).ok()?;
        StatxFlags::from_bits_truncate(stat.stx_mask)
            .contains(StatxFlags::MNT_ID)
            .then_some(stat.stx_mnt_id)
    }

    pub(super) fn entry_mount(path: &Path) -> Option<u64> {
        let parent = open_directory(path.parent()?).ok()?;
        let entry = openat(&parent, path.file_name()?, ENTRY, Mode::empty()).ok()?;
        mount(&entry)
    }

    pub(super) fn writable_directory(path: &Path) -> bool {
        use rustix::fs::{accessat, Access};
        open_directory(path).is_ok_and(|fd| {
            accessat(
                &fd,
                ".",
                Access::WRITE_OK | Access::EXEC_OK,
                AtFlags::EACCESS,
            )
            .is_ok()
        })
    }

    fn identity(fd: &OwnedFd) -> Option<(u64, u64)> {
        let stat = rustix::fs::fstat(fd).ok()?;
        Some((stat.st_dev as u64, stat.st_ino as u64))
    }

    fn same_mount(source: &OwnedFd, target: &OwnedFd) -> bool {
        mount(source)
            .zip(mount(target))
            .is_some_and(|(source, target)| source == target)
    }

    fn directory_flags() -> OFlags {
        DIRECTORY | OFlags::RDONLY
    }

    pub(super) fn open_directory(path: &Path) -> Result<OwnedFd> {
        let mut fd = openat(CWD, "/", directory_flags(), Mode::empty())
            .map_err(|error| crate::error::from_io("sortOpen", path, error.into()))?;
        for component in path.components() {
            match component {
                Component::RootDir => {}
                Component::Normal(name) => {
                    fd = openat(&fd, name, directory_flags(), Mode::empty())
                        .map_err(|error| crate::error::from_io("sortOpen", path, error.into()))?
                }
                _ => return Err(Error::InvalidInput("unsupportedPlace")),
            }
        }
        Ok(fd)
    }

    fn target_child_error(parent: &OwnedFd, name: &str) -> Reason {
        if statat(parent, name, AtFlags::SYMLINK_NOFOLLOW).is_ok_and(|stat| {
            rustix::fs::FileType::from_raw_mode(stat.st_mode) == rustix::fs::FileType::Symlink
        }) {
            Reason::TargetSymlink
        } else {
            Reason::TargetNotFolder
        }
    }

    fn open_target_child(parent: &OwnedFd, name: &str) -> std::result::Result<OwnedFd, Reason> {
        openat(parent, name, directory_flags(), Mode::empty())
            .map_err(|_| target_child_error(parent, name))
    }

    fn target_directory(
        plan: &SortPlan,
        row: &SortRow,
        source: &OwnedFd,
        created: &mut Vec<NewDir>,
    ) -> std::result::Result<OwnedFd, Reason> {
        let mut path = plan.resolved_target.path().to_path_buf();
        let mut fd = open_directory(&path).map_err(|_| Reason::TargetNotFolder)?;
        if plan.target_identity.is_none() || identity(&fd) != plan.target_identity {
            return Err(Reason::TargetUnverified);
        }
        for name in row.target_dir.as_deref().unwrap().split('/') {
            crate::names::validate_name_for(name, plan.profile)
                .map_err(|_| Reason::TemplateInvalid)?;
            path.push(name);
            fd = match openat(&fd, name, directory_flags(), Mode::empty()) {
                Ok(child) => child,
                Err(Errno::NOENT) => {
                    if !same_mount(source, &fd) {
                        return Err(Reason::DifferentDrive);
                    }
                    match mkdirat(&fd, name, Mode::from_bits_truncate(0o777)) {
                        Ok(()) => {
                            let child = open_target_child(&fd, name)?;
                            let path = VPath::local(&path).map_err(|_| Reason::TargetNotFolder)?;
                            let metadata = File::from(
                                child.try_clone().map_err(|_| Reason::TargetUnverified)?,
                            )
                            .metadata()
                            .map_err(|_| Reason::TargetUnverified)?;
                            created.push(NewDir {
                                parent: fd,
                                name: name.into(),
                                evidence: CreatedDir {
                                    path,
                                    identity: Some((
                                        metadata.dev(),
                                        metadata.ino(),
                                        metadata.created().ok(),
                                    )),
                                },
                            });
                            child
                        }
                        Err(Errno::EXIST) => open_target_child(&fd, name)?,
                        Err(_) => return Err(Reason::MoveFailed),
                    }
                }
                Err(_) => return Err(target_child_error(&fd, name)),
            };
        }
        if !same_mount(source, &fd) {
            return Err(Reason::DifferentDrive);
        }
        Ok(fd)
    }

    fn inspect(fd: &OwnedFd, name: &str) -> std::result::Result<Meta, Errno> {
        let file = File::from(openat(fd, name, ENTRY, Mode::empty())?);
        file.metadata()
            .map(Meta::from_std)
            .map_err(|error| Errno::from_raw_os_error(error.raw_os_error().unwrap_or(5)))
    }

    fn matches(row: &SortRow, current: &Meta) -> bool {
        current.file
            && current.len == row.size
            && current.modified == row.modified
            && current.identity == row.identity
    }

    fn compatible_name(
        destination: &OwnedFd,
        row: &SortRow,
        profile: NameProfile,
        ignore_exact: bool,
    ) -> std::result::Result<(), Reason> {
        if profile == NameProfile::Compatible {
            let key = super::super::plan::name_key(&row.name, profile);
            for (index, item) in Dir::read_from(destination)
                .map_err(|_| Reason::TargetUnverified)?
                .enumerate()
            {
                if index >= NAME_SCAN_LIMITS.0 {
                    return Err(Reason::TargetUnverified);
                }
                let item = item.map_err(|_| Reason::TargetUnverified)?;
                let name = item
                    .file_name()
                    .to_str()
                    .map_err(|_| Reason::TargetUnverified)?;
                if !(ignore_exact && name == row.name)
                    && super::super::plan::name_key(name, profile) == key
                {
                    return Err(Reason::TargetExists);
                }
            }
        }
        Ok(())
    }

    fn vacant(
        destination: &OwnedFd,
        row: &SortRow,
        profile: NameProfile,
    ) -> std::result::Result<(), Reason> {
        compatible_name(destination, row, profile, false)?;
        match statat(destination, row.name.as_str(), AtFlags::SYMLINK_NOFOLLOW) {
            Ok(_) => Err(Reason::TargetExists),
            Err(Errno::NOENT) => Ok(()),
            Err(_) => Err(Reason::TargetUnverified),
        }
    }

    #[allow(clippy::unnecessary_cast)] // stat integer widths are platform-specific.
    fn remove_created(directory: &NewDir) -> bool {
        let Ok(current) = statat(
            &directory.parent,
            &directory.name,
            AtFlags::SYMLINK_NOFOLLOW,
        ) else {
            return false;
        };
        directory.evidence.matches_current()
            && directory
                .evidence
                .identity
                .is_some_and(|(device, inode, _)| {
                    (device, inode) == (current.st_dev as u64, current.st_ino as u64)
                })
            && unlinkat(&directory.parent, &directory.name, AtFlags::REMOVEDIR).is_ok()
    }

    /// The kernel does not bind rename to an expected inode. An exchanged entry can
    /// briefly appear at the destination before the post-check and rollback. Rollback
    /// has its own check-to-rename race and can fail, e.g. if the source is occupied.
    pub(super) fn move_row(
        plan: &SortPlan,
        row: &SortRow,
        directory: &VPath,
        report: &mut OpReport,
        hook: &mut impl FnMut(&SortRow, bool),
    ) -> std::result::Result<Meta, Reason> {
        let source =
            open_directory(plan.resolved_source.path()).map_err(|_| Reason::SourceMissing)?;
        if plan.source_identity.is_none() || identity(&source) != plan.source_identity {
            return Err(Reason::SourceChanged);
        }
        let name = row.name.as_str();
        let validate_source = || {
            let opened = match openat(&source, name, ENTRY, Mode::empty()) {
                Ok(opened) => opened,
                Err(Errno::NOENT) => return Err(Reason::SourceMissing),
                Err(_) => return Err(Reason::SourceChanged),
            };
            let current = File::from(opened);
            if current
                .metadata()
                .is_ok_and(|meta| matches(row, &Meta::from_std(meta)))
            {
                Ok(current)
            } else {
                Err(Reason::SourceChanged)
            }
        };
        validate_source()?;
        let mut created = Vec::new();
        let result = (|| {
            let destination = target_directory(plan, row, &source, &mut created)?;
            let named_destination =
                open_directory(directory.path()).map_err(|_| Reason::TargetNotFolder)?;
            let named_source =
                open_directory(plan.resolved_source.path()).map_err(|_| Reason::SourceChanged)?;
            if identity(&named_destination) != identity(&destination) {
                return Err(Reason::TargetUnverified);
            }
            if identity(&named_source) != identity(&source) {
                return Err(Reason::SourceChanged);
            }
            vacant(&destination, row, plan.profile)?;
            // Keep the reviewed inode open across the rename and post-check.
            let _reviewed = validate_source()?;
            hook(row, false);
            renameat_with(&source, name, &destination, name, RenameFlags::NOREPLACE).map_err(
                |error| match error {
                    Errno::NOENT => Reason::SourceMissing,
                    Errno::EXIST => Reason::TargetExists,
                    Errno::XDEV => Reason::DifferentDrive,
                    _ => Reason::MoveFailed,
                },
            )?;
            let observed = inspect(&destination, name).ok();
            let collision = compatible_name(&destination, row, plan.profile, true).err();
            let paths_still_match = |path, fd| {
                open_directory(path).ok().and_then(|named| identity(&named)) == identity(fd)
            };
            if observed
                .as_ref()
                .is_some_and(|current| matches(row, current))
                && collision.is_none()
                && paths_still_match(directory.path(), &destination)
                && paths_still_match(plan.resolved_source.path(), &source)
            {
                return Ok(observed.expect("validated destination"));
            }
            hook(row, true);
            if observed.is_some()
                && inspect(&destination, name).ok() == observed
                && renameat_with(&destination, name, &source, name, RenameFlags::NOREPLACE).is_ok()
                && inspect(&source, name).ok() == observed
            {
                return Err(collision.unwrap_or(Reason::RolledBack));
            }
            Err(Reason::RollbackFailed)
        })();
        for directory in created.into_iter().rev() {
            if result.is_ok() || result == Err(Reason::RollbackFailed) {
                report.created_dirs.push(directory.evidence);
            } else if !remove_created(&directory) {
                report
                    .warnings
                    .push((directory.evidence.path.clone(), "cleanupFailed".into()));
                if directory.evidence.matches_current() {
                    report.created_dirs.push(directory.evidence);
                }
            }
        }
        // Undo removes nested newly created directories from deepest to shallowest itself.
        result
    }
}
