use super::*;
use std::collections::HashSet;

/// The profile identifies the place. The runtime root prevents a changed profile
/// or a new connection from silently redirecting an old destructive operation.
#[derive(Clone, Debug)]
pub struct RemoteLocation {
    pub profile_id: String,
    pub name: String,
    pub root: VPath,
}

pub enum RemoteOperation<'a> {
    Rename(&'a [(VPath, VPath)]),
    Move(&'a [(VPath, VPath)]),
    /// Kind, size and the modification time set by Dualfile itself.
    Copy(&'a [(VPath, EntryKind, u64, Option<SystemTime>)]),
    MakeDir(&'a VPath),
    MakeFile(&'a VPath),
    Unavailable(UndoKind, &'a [VPath], UndoError),
}

fn server_error(error: Error) -> UndoError {
    match error {
        Error::Disconnected => UndoError::Disconnected,
        Error::NotFound(_) => UndoError::NotFound,
        _ => UndoError::ServerCheck,
    }
}

/// SFTP and many SMB servers keep whole seconds only.
fn whole_seconds(time: SystemTime) -> Option<SystemTime> {
    let since = time.duration_since(SystemTime::UNIX_EPOCH).ok()?;
    Some(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(since.as_secs()))
}

fn inspect(vfs: &dyn Vfs, path: &VPath) -> Result<Fingerprint> {
    let entry = vfs.undo_stat(path).map_err(server_error)?;
    if entry.error.is_some() || entry.kind == EntryKind::Symlink {
        return Err(UndoError::Unsupported);
    }
    Ok(Fingerprint {
        kind: entry.kind,
        size: if entry.kind == EntryKind::Dir {
            0
        } else {
            entry.size
        },
        modified: entry.modified.and_then(whole_seconds),
    })
}

impl UndoJournal {
    pub fn record_remote(
        &self,
        location: RemoteLocation,
        vfs: &dyn Vfs,
        op: RemoteOperation<'_>,
    ) -> Result<Option<UndoId>> {
        use RemoteOperation::*;
        let root = &location.root;
        if !matches!(
            root.scheme(),
            Scheme::Sftp | Scheme::Smb | Scheme::Ftp | Scheme::Webdav
        ) || location.profile_id.is_empty()
            || root.conn_id().is_none()
        {
            return Ok(None);
        }
        let mut items = Vec::new();
        let kind = match op {
            Rename(_) => UndoKind::Rename,
            Move(_) => UndoKind::Move,
            Copy(_) => UndoKind::Copy,
            MakeDir(_) => UndoKind::MakeDir,
            MakeFile(_) => UndoKind::MakeFile,
            Unavailable(kind, ..) => kind,
        };
        let mut paths = Vec::new();
        let mut targets = HashSet::new();
        let mut originals = HashSet::new();
        let mut reason = None;
        let owned = |p: &VPath| {
            p.scheme() == root.scheme() && p.conn_id() == root.conn_id() && p.parent().is_some()
        };
        type Expected = Option<(EntryKind, u64, Option<SystemTime>)>;
        let mut add = |target: &VPath, original: Option<&VPath>, expected: Expected| {
            paths.push(original.unwrap_or(target).clone());
            if reason.is_some() {
                return;
            }
            let checked = (|| {
                if !owned(target)
                    || vfs.remote_endpoint() != root.conn_id().map(|id| (root.scheme(), id))
                    || original.is_some_and(|p| !owned(p) || !originals.insert(p.clone()))
                    || !targets.insert(target.clone())
                {
                    return Err(UndoError::Unsupported);
                }
                // Removing a file needs proof from its upload. Without content there is
                // nothing to lose, but WebDAV could meet a folder and delete all of it.
                let modified = match expected {
                    Some((EntryKind::File, size, modified))
                        if size > 0 || target.scheme() == Scheme::Webdav =>
                    {
                        let own = modified
                            .filter(|_| matches!(target.scheme(), Scheme::Sftp | Scheme::Smb));
                        Some(own.and_then(whole_seconds).ok_or(UndoError::NoRevision)?)
                    }
                    _ => None,
                };
                let mut fingerprint = inspect(vfs, target)?;
                if modified.is_none() {
                    fingerprint.modified = None;
                }
                if expected.is_some_and(|(k, s, _)| {
                    k != fingerprint.kind
                        || (k == EntryKind::File
                            && (s, modified) != (fingerprint.size, fingerprint.modified))
                }) {
                    return Err(UndoError::Changed);
                }
                if original.is_none()
                    && fingerprint.kind == EntryKind::Dir
                    && target.scheme() == Scheme::Webdav
                {
                    return Err(UndoError::UnsafeFolder);
                }
                items.push(Item {
                    target: target.clone(),
                    original: original.cloned(),
                    fingerprint,
                    done: false,
                    verified: None,
                });
                Ok(())
            })();
            reason = checked.err();
        };
        match op {
            Rename(pairs) | Move(pairs) => {
                for (a, b) in pairs {
                    add(b, Some(a), None);
                }
            }
            Copy(created) => {
                for (p, k, s, modified) in created {
                    add(p, None, Some((*k, *s, *modified)));
                }
            }
            MakeDir(p) => add(p, None, Some((EntryKind::Dir, 0, None))),
            MakeFile(p) => add(p, None, Some((EntryKind::File, 0, None))),
            Unavailable(_, entries, error) => {
                paths.extend_from_slice(entries);
                reason = Some(error);
            }
        }
        if paths.is_empty() {
            return Ok(None);
        }
        if !originals.is_disjoint(&targets) {
            reason = Some(UndoError::Conflict);
        }
        let blocked = reason.map(|error| {
            items.clear();
            (
                error,
                paths[0]
                    .path()
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                paths.len() - 1,
            )
        });
        items.sort_by_key(|i| std::cmp::Reverse(i.target.path().components().count()));
        self.push(kind, items, Vec::new(), Vec::new(), Some(location), blocked)
    }
}

// A directory replaced with a link could otherwise redirect a checked leaf.
fn check_parents(vfs: &dyn Vfs, path: &VPath) -> Result<()> {
    let mut parents = Vec::new();
    let mut current = path.parent();
    while let Some(parent) = current {
        current = parent.parent();
        if current.is_some() {
            parents.push(parent);
        }
    }
    for parent in parents.iter().rev() {
        if inspect(vfs, parent)?.kind != EntryKind::Dir {
            return Err(UndoError::Changed);
        }
    }
    Ok(())
}

fn check(vfs: &dyn Vfs, item: &Item, planned: &HashSet<&VPath>) -> Result<()> {
    check_parents(vfs, &item.target)?;
    let mut now = inspect(vfs, &item.target)?;
    if item.fingerprint.modified.is_none() {
        now.modified = None;
    }
    if now != item.fingerprint {
        return Err(UndoError::Changed);
    }
    if let Some(original) = &item.original {
        if original.parent() != item.target.parent() {
            check_parents(vfs, original)?;
        }
        match vfs.undo_stat(original) {
            Err(Error::NotFound(_)) => (),
            Ok(_) => return Err(UndoError::Conflict),
            Err(error) => return Err(server_error(error)),
        }
    } else if item.fingerprint.kind == EntryKind::Dir {
        for child in vfs.undo_children(&item.target).map_err(server_error)? {
            if child.error.is_some() || !planned.contains(&item.target.join(&child.name)?) {
                return Err(UndoError::Changed);
            }
        }
    }
    Ok(())
}

pub(super) fn run(record: &mut Record, vfs: &dyn Vfs, job: &JobHandle) -> UndoReport {
    let mut report = UndoReport::default();
    // Reject known conflicts across the whole batch before the first mutation.
    // Recheck each item immediately before acting, including actual emptiness.
    let mut failure = None;
    {
        let planned = record
            .items
            .iter()
            .filter(|i| !i.done)
            .map(|i| &i.target)
            .collect();
        for item in record.items.iter().filter(|i| !i.done) {
            if job.checkpoint() {
                report.cancelled = true;
                break;
            }
            if let Err(e) = check(vfs, item, &planned) {
                failure = Some((item.target.clone(), e));
                break;
            }
        }
    }
    if failure.is_none() && !report.cancelled {
        for item in record.items.iter_mut().filter(|i| !i.done) {
            if job.checkpoint() {
                report.cancelled = true;
                break;
            }
            if let Err(e) = check(vfs, item, &HashSet::new()) {
                failure = Some((item.target.clone(), e));
                break;
            }
            let result = match &item.original {
                Some(original) => vfs.rename(&item.target, original, ReplaceMode::NoReplace),
                None => vfs.undo_remove(&item.target, item.fingerprint.kind),
            };
            if let Err(error) = result {
                let reason = match error {
                    Error::Exists(_) => UndoError::Conflict,
                    Error::DirectoryNotEmpty(_) => UndoError::Changed,
                    _ => {
                        // A lost reply can mean the server already applied the command.
                        record.entry.blocked = Some(UndoError::Uncertain);
                        UndoError::Uncertain
                    }
                };
                failure = Some((item.target.clone(), reason));
                break;
            }
            item.done = true;
            report.done.push(item.target.clone());
            report.items.push(UndoItemOutcome {
                target: item.target.clone(),
                original: item.original.clone(),
                result: Ok(()),
            });
        }
    }
    if let Some((path, error)) = failure {
        report.failed.push((path.clone(), error));
        report.items.push(UndoItemOutcome {
            target: path,
            original: None,
            result: Err(error),
        });
    }
    report.remaining = record
        .items
        .iter()
        .filter(|i| !i.done)
        .map(|i| i.target.clone())
        .collect();
    record.entry.undone = report.remaining.is_empty() && !report.cancelled;
    report
}
