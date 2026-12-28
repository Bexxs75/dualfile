use super::*;
use crate::convert::{UndoEntryDto, UndoResultDto};
use dualfile_core::undo::{RemoteLocation, RemoteOperation, UndoError, UndoId, UndoJournal};

pub(super) fn roots(pairs: &[(VPath, VPath)]) -> Vec<(VPath, VPath)> {
    let targets: std::collections::HashSet<_> =
        pairs.iter().map(|(_, target)| target.path()).collect();
    pairs
        .iter()
        .filter(|(_, target)| {
            !target
                .path()
                .ancestors()
                .skip(1)
                .any(|parent| targets.contains(parent))
        })
        .cloned()
        .collect()
}

/// Whether renaming the roots back undoes a whole move on a server.
pub(super) fn can_move_back(
    report: &OpReport,
    roots: &[(VPath, VPath)],
    sources: &[VPath],
) -> bool {
    !roots.is_empty()
        && !report.replaced
        // The old folders are still there and would block their own names.
        && !report.warnings.iter().any(|(_, code)| code == "webdavFoldersKept")
        && roots.iter().all(|(source, _)| sources.contains(source))
        && report.removed_source_dirs.iter().all(|dir| {
            roots
                .iter()
                .any(|(source, _)| dir.path.path().starts_with(source.path()))
        })
}

pub(super) struct Recorder {
    pub journal: Arc<UndoJournal>,
    dirs: Vec<String>,
    all_dirs: Arc<Mutex<HashMap<u64, Vec<String>>>>,
    sink: Arc<dyn EventSink>,
}
impl Recorder {
    pub fn remote(&self, location: RemoteLocation, vfs: &dyn Vfs, op: RemoteOperation<'_>) {
        self.record(self.journal.record_remote(location, vfs, op));
    }
    pub fn record_copy(&self, report: &OpReport) {
        let directories: std::collections::HashSet<_> =
            report.created_dirs.iter().map(|dir| &dir.path).collect();
        let paths = report
            .created
            .iter()
            .filter(|(_, target)| !directories.contains(target))
            .map(|(_, target)| target.clone())
            .collect::<Vec<_>>();
        self.record(self.journal.record_copy_written(
            &paths,
            report.replaced,
            report.created_dirs.clone(),
            &report.written,
        ));
    }

    /// A move also notes the copies whose source stayed: undo leaves them and says so.
    pub fn record_move(&self, result: Result<Option<UndoId>, UndoError>, report: &OpReport) {
        if let Ok(Some(id)) = result {
            self.journal
                .note_kept_copies(id, report.kept_copies.clone());
        }
        self.record(result);
    }

    pub fn record(&self, result: Result<Option<UndoId>, UndoError>) {
        match result {
            Ok(Some(id)) => {
                let mut dirs = lock(&self.all_dirs);
                dirs.insert(id, self.dirs.clone());
                let live = self.journal.list();
                dirs.retain(|id, _| live.iter().any(|e| e.id == *id));
                drop(dirs);
                self.sink.emit(CoreEventDto::UndoChanged);
            }
            Err(error) => log::warn!("Rückgängig-Eintrag konnte nicht gespeichert werden: {error}"),
            Ok(None) => {}
        }
    }
}
impl AppState {
    pub(super) fn undo_recorder(&self, dirs: Vec<String>) -> Recorder {
        Recorder {
            journal: self.undo.clone(),
            dirs,
            all_dirs: self.undo_dirs.clone(),
            sink: self.shared.sink.clone(),
        }
    }
    pub(super) fn undo_location(&self, path: &VPath) -> Option<RemoteLocation> {
        self.undo_endpoint(path.scheme(), path.conn_id()?)
    }

    pub(super) fn undo_endpoint(&self, scheme: Scheme, id: &str) -> Option<RemoteLocation> {
        lock(&self.connections.active)
            .iter()
            .find_map(|(profile, active)| {
                let info = &active.info;
                (info.id == id && scheme == info.root.scheme()).then(|| RemoteLocation {
                    profile_id: profile.clone(),
                    name: info.name.clone(),
                    root: info.root.clone(),
                })
            })
    }

    fn undo_connected(&self, location: &RemoteLocation) -> bool {
        location.root.conn_id().is_some_and(|id| {
            lock(&self.connections.active)
                .get(&location.profile_id)
                .is_some_and(|a| a.info.id == id)
                && self.connections.backend.is_live(id)
        })
    }

    pub fn undo_list(&self) -> Vec<UndoEntryDto> {
        self.undo
            .list()
            .into_iter()
            .map(|mut entry| {
                if !entry.undone
                    && entry.blocked.is_none()
                    && entry
                        .remote
                        .as_ref()
                        .is_some_and(|r| !self.undo_connected(r))
                {
                    entry.blocked = Some(UndoError::Disconnected);
                }
                entry.into()
            })
            .collect()
    }
    /// The command waits on a worker; queued/running job events expose its ID for cancellation.
    pub fn undo_run(&self, id: u64) -> UndoResultDto {
        let journal = self.undo.clone();
        let sink = self.shared.sink.clone();
        let dirs = lock(&self.undo_dirs).get(&id).cloned().unwrap_or_default();
        let remote = journal
            .list()
            .into_iter()
            .find(|e| e.id == id)
            .and_then(|e| e.remote);
        if remote.as_ref().is_some_and(|r| !self.undo_connected(r)) {
            return UndoResultDto::from_report(Err(UndoError::Disconnected));
        }
        let router = self.router.clone();
        let table = self.mount_table();
        let exclusions = self.load_core_settings().0.exclusions;
        let result = Arc::new(Mutex::new(None));
        let output = result.clone();
        let submission = self.submit_job("Rückgängig".into(), dirs, move |_| {
            Box::new(move |job| {
                let result = UndoResultDto::from_report(if let Some(location) = remote {
                    router
                        .vfs_for(&location.root)
                        .map_err(|_| UndoError::Disconnected)
                        .and_then(|vfs| journal.undo(id, &*vfs, job))
                } else {
                    journal.undo_reviewed(
                        id,
                        &LocalVfs,
                        job,
                        &|p| {
                            table.as_deref().is_some_and(|table| {
                                !dualfile_core::drives::path_on_network(p.path(), table)
                            })
                        },
                        Some(&exclusions),
                    )
                });
                if result.done > 0 || result.ok || !result.errors.is_empty() {
                    sink.emit(CoreEventDto::UndoChanged);
                }
                // Job errors contain only fixed codes and an empty path, never OS details.
                let report = OpReport {
                    done: (0..result.done)
                        .map(|_| VPath::local("/").unwrap())
                        .collect(),
                    cancelled: result.cancelled,
                    failed: result
                        .errors
                        .iter()
                        .map(|e| {
                            (
                                VPath::local("/").unwrap(),
                                dualfile_core::Error::Unsupported(e),
                            )
                        })
                        .collect(),
                    ..OpReport::default()
                };
                *lock(&output) = Some(result);
                report
            })
        });
        let job_id = match submission {
            Ok(id) => id,
            Err(_) => {
                return UndoResultDto {
                    ok: false,
                    done: 0,
                    remaining: 0,
                    errors: vec!["io"],
                    cancelled: false,
                    job_id: 0,
                    items: Vec::new(),
                    more: 0,
                    removed_dirs: 0,
                    kept_copies: 0,
                }
            }
        };
        let status = self.jobs.wait(job_id);
        if let Some(report) = status
            .as_ref()
            .and_then(|s| s.report.as_ref())
            .filter(|r| r.panic_changes.is_some())
        {
            let mut answer =
                UndoResultDto::from_report(Ok(self.undo.interrupted_undo(id, &report.done)));
            answer.job_id = job_id;
            answer.ok = false;
            answer.errors.push("uncertain");
            return answer;
        }
        let mut answer = lock(&result).take().unwrap_or_else(|| UndoResultDto {
            ok: false,
            done: 0,
            remaining: 0,
            errors: if status
                .as_ref()
                .is_some_and(|s| s.state == JobState::Cancelled)
            {
                vec![]
            } else {
                vec!["io"]
            },
            cancelled: status.is_some_and(|s| s.state == JobState::Cancelled),
            job_id,
            items: Vec::new(),
            more: 0,
            removed_dirs: 0,
            kept_copies: 0,
        });
        answer.job_id = job_id;
        answer
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_move_that_left_its_webdav_folders_cannot_be_moved_back() {
        let path = |raw: &str| VPath::webdav("id", raw).unwrap();
        let roots = [(path("/a/tree"), path("/b/tree"))];
        let sources = [path("/a/tree")];
        let mut report = OpReport::default();
        assert!(can_move_back(&report, &roots, &sources));
        let notice = (path("/a/tree"), "webdavFoldersKept".to_owned());
        report.warnings.push(notice);
        assert!(!can_move_back(&report, &roots, &sources));
    }
}
