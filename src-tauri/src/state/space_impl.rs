use super::*;
use crate::space::*;
use dualfile_core::poison::MutexExt;
use dualfile_core::{dupes, usage};

impl AppState {
    pub(super) fn scan_root(
        &self,
        raw: &str,
        refuse_symlinks: bool,
    ) -> Result<(PathBuf, PathBuf), UiError> {
        let logical = crate::validate::scan_path(raw, &self.home)?;
        if refuse_symlinks
            && logical.ancestors().any(|path| {
                std::fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink())
            })
        {
            return Err(invalid());
        }
        let path = std::fs::canonicalize(&logical)
            .map_err(|error| io_error("Ordner lesen", &logical, &error))?;
        let metadata =
            std::fs::metadata(&path).map_err(|error| io_error("Ordner lesen", &path, &error))?;
        if !metadata.is_dir() {
            return Err(UiError::new("notDirectory", "Der Pfad ist kein Ordner"));
        }
        Ok((logical, path))
    }
    pub(super) fn local_exclusions(
        &self,
        roots: &[PathBuf],
        include_projects: &[String],
    ) -> Result<(Arc<dualfile_core::exclude::ExclusionSet>, Vec<PathBuf>), UiError> {
        use dualfile_core::exclude::{ExclusionSet, ScanRoot, MAX_PROJECTS};
        if include_projects.len() > MAX_PROJECTS {
            return Err(invalid());
        }
        let included = include_projects
            .iter()
            .map(|raw| crate::validate::scan_path(raw, &self.home).map_err(|_| invalid()))
            .collect::<Result<Vec<_>, _>>()?;
        let roots: Vec<_> = roots.iter().map(|root| ScanRoot::local(root)).collect();
        let (set, _) = ExclusionSet::compile(&self.load_core_settings().0.exclusions, &roots);
        Ok((Arc::new(set), included))
    }

    /// Takes the single measurement slot; `None` if `id` was already cancelled.
    pub fn folder_size_begin(&self, id: u64) -> Result<Option<JobHandle>, UiError> {
        let mut slot = self.folder_size_job.lock_unpoisoned();
        if slot.cancelled.take() == Some(id) {
            return Ok(None);
        }
        if slot.active.is_some() {
            return Err(invalid());
        }
        let job = JobHandle::silent();
        slot.active = Some((id, job.clone()));
        Ok(Some(job))
    }

    pub fn folder_size_end(&self) {
        self.folder_size_job.lock_unpoisoned().active = None;
    }

    // The synchronous cancel can overtake the asynchronous start, so keep its id.
    pub fn folder_size_cancel(&self, id: u64) {
        let mut slot = self.folder_size_job.lock_unpoisoned();
        match &slot.active {
            Some((active, job)) if *active == id => job.cancel(),
            _ => slot.cancelled = Some(id),
        }
    }

    // Inline measurements need only the total, never a drill-down slot or a visible job.
    pub fn folder_size(&self, raw: &str, job: &JobHandle) -> Result<Option<(u64, bool)>, UiError> {
        let logical = crate::validate::scan_path(raw, &self.home)?;
        let Some(mounts) = self.preview_mount_table(true) else {
            return Ok(None);
        };
        if dualfile_core::drives::path_on_network(&logical, &mounts) || job.is_cancelled() {
            return Ok(None);
        }
        let (_, path) = self.scan_root(raw, false)?;
        // Everything counts, as in other file managers: the scan exclusions do not apply here.
        let result = usage::measure_usage(
            &path,
            &usage::UsageOptions {
                max_entries: 1,
                skip_mounts: mounts
                    .lines()
                    .filter_map(|line| line.split_whitespace().nth(4))
                    .map(|point| PathBuf::from(dualfile_core::drives::unescape(point)))
                    .filter(|point| point.starts_with(&path))
                    .collect(),
                ..Default::default()
            },
            job,
            &mut |_| {},
        )?;
        Ok((!result.cancelled).then_some((result.root.totals.size, result.incomplete)))
    }

    pub fn usage_start(&self, path: &str, options: UsageOptionsDto) -> Result<u64, UiError> {
        let (logical, path) = self.scan_root(path, false)?;
        let (exclusions, include_projects) =
            self.local_exclusions(std::slice::from_ref(&logical), &options.include_projects)?;
        self.usage.start(|slot| {
            self.submit_job_titled(
                "Platzbelegung".into(),
                JobTitleDto::new("space", path.to_string_lossy(), 0),
                JobPaths::read(vec![path.to_string_lossy().into_owned()]),
                move |_| {
                    Box::new(move |job| {
                        let result = usage::measure_usage(
                            &path,
                            &usage::UsageOptions {
                                one_file_system: options.one_file_system,
                                logical_root: Some(logical),
                                exclusions: Some(exclusions),
                                include_projects,
                                ..Default::default()
                            },
                            job,
                            &mut |p| {
                                job.scan_progress(p.entries_seen, p.bytes);
                                slot.lock_unpoisoned().progress = ScanProgress {
                                    stage: "size".into(),
                                    entries: p.entries_seen,
                                    bytes: p.bytes,
                                    total: None,
                                };
                            },
                        );
                        let mut slot = slot.lock_unpoisoned();
                        slot.seconds = slot.started.elapsed().as_secs_f64();
                        let mut report = OpReport::default();
                        match result {
                            Ok(r) => {
                                report.cancelled = r.cancelled;
                                slot.result = Some(r);
                            }
                            Err(e) => {
                                slot.error = Some(UiError::from(e));
                                report.failed.push((
                                    VPath::local(path).unwrap(),
                                    dualfile_core::Error::InvalidInput("Messung fehlgeschlagen"),
                                ));
                            }
                        }
                        report
                    })
                },
            )
        })
    }
    pub fn usage_node(&self, id: u64, node_path: Option<&str>) -> Result<UsagePageDto, UiError> {
        let path = node_path
            .map(|p| crate::validate::scan_path(p, &self.home))
            .transpose()?;
        usage_page(&self.usage.get(id)?.lock_unpoisoned(), path.as_deref())
    }
    pub fn usage_close(&self, id: u64) -> Result<(), UiError> {
        self.usage.close(id)?;
        self.jobs.cancel(id);
        Ok(())
    }
    pub fn dupes_start(&self, roots: &[String], options: DupesOptionsDto) -> Result<u64, UiError> {
        if roots.is_empty() || roots.len() > 64 || options.kinds.len() > 11 {
            return Err(invalid());
        }
        let kinds = options
            .kinds
            .iter()
            .map(|id| dualfile_core::filekind::FileKind::from_id(id))
            .collect::<Option<Vec<_>>>()
            .ok_or_else(invalid)?;
        let (logical_roots, roots): (Vec<_>, Vec<_>) = roots
            .iter()
            .map(|r| self.scan_root(r, false))
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .unzip();
        let (exclusions, include_projects) =
            self.local_exclusions(&logical_roots, &options.include_projects)?;
        self.dupes.start(|slot| {
            self.submit_job_titled(
                "Duplikate finden".into(),
                JobTitleDto::new("dupes", roots[0].to_string_lossy(), roots.len() - 1),
                JobPaths::read(
                    roots
                        .iter()
                        .map(|p| p.to_string_lossy().into_owned())
                        .collect(),
                ),
                move |_| {
                    Box::new(move |job| {
                        let result = dupes::find_duplicates(
                            &roots,
                            &dupes::DupeOptions {
                                min_size: options.min_size,
                                kinds,
                                logical_roots,
                                exclusions: Some(exclusions),
                                include_projects,
                                ..Default::default()
                            },
                            job,
                            &mut |p| {
                                job.scan_progress(p.done, p.bytes_read);
                                slot.lock_unpoisoned().progress = ScanProgress {
                                    stage: match p.stage {
                                        dupes::DupeStage::Size => "size",
                                        dupes::DupeStage::PartialHash => "partialHash",
                                        dupes::DupeStage::FullHash => "fullHash",
                                    }
                                    .into(),
                                    entries: p.done,
                                    bytes: p.bytes_read,
                                    total: p.total,
                                };
                            },
                        );
                        let mut slot = slot.lock_unpoisoned();
                        slot.seconds = slot.started.elapsed().as_secs_f64();
                        let mut report = OpReport::default();
                        match result {
                            Ok(r) => {
                                report.cancelled = r.cancelled;
                                slot.result = Some(r);
                            }
                            Err(e) => {
                                slot.error = Some(UiError::from(e));
                                report.failed.push((
                                    VPath::local(&roots[0]).unwrap(),
                                    dualfile_core::Error::InvalidInput("Messung fehlgeschlagen"),
                                ));
                            }
                        }
                        report
                    })
                },
            )
        })
    }
    pub fn dupes_page(
        &self,
        id: u64,
        offset: usize,
        limit: usize,
    ) -> Result<DupesPageDto, UiError> {
        self.dupes_review_page(id, offset, limit, None)
    }
    pub fn dupes_review_page(
        &self,
        id: u64,
        offset: usize,
        limit: usize,
        window: Option<&crate::space::DupeReviewWindow>,
    ) -> Result<DupesPageDto, UiError> {
        crate::space::dupes_review_page(
            &self.dupes.get(id)?.lock_unpoisoned(),
            offset,
            limit,
            window,
        )
    }
    pub fn dupes_close(&self, id: u64) -> Result<(), UiError> {
        self.dupes.close(id)?;
        self.jobs.cancel(id);
        Ok(())
    }
    pub fn dupes_suggest(
        &self,
        id: u64,
        rule: KeepRuleDto,
        folder: &str,
    ) -> Result<Vec<KeepSuggestionDto>, UiError> {
        let folder = crate::validate::scan_path(folder, &self.home)?;
        let slot = self.dupes.get(id)?;
        let slot = slot.lock_unpoisoned();
        Ok(suggestions(
            slot.result.as_ref().ok_or_else(gone)?,
            rule,
            folder,
        ))
    }
    pub fn dupes_trash(
        &self,
        id: u64,
        choices: Vec<KeepChoice>,
    ) -> Result<TrashResultDto, UiError> {
        let slot = self.dupes.get(id)?;
        let mut held = slot.lock_unpoisoned();
        if held.result.as_ref().ok_or_else(gone)?.cancelled {
            return Err(crate::space::invalid());
        }
        let (items, skipped) = trash_candidates(held.result.as_ref().ok_or_else(gone)?, &choices)?;
        let result = held.result.take().ok_or_else(gone)?;
        drop(held);
        let items = items
            .iter()
            .map(|p| VPath::local(p).map_err(UiError::from))
            .collect::<Result<Vec<_>, _>>()?;
        let mut checks = HashMap::new();
        let requested: std::collections::HashSet<_> = items.iter().map(VPath::path).collect();
        for choice in &choices {
            let group = &result.groups[choice.group_index];
            let keep = group
                .entries
                .iter()
                .position(|entry| entry.path == std::path::Path::new(&choice.keep_path))
                .ok_or_else(invalid)?;
            for (entry, value) in group.entries.iter().enumerate() {
                if requested.contains(value.path.as_path()) {
                    checks.insert(value.path.clone(), (choice.group_index, entry, keep));
                }
            }
        }
        let dirs = parent_dirs(&items);
        let recorder = self.undo_recorder(dirs.clone());
        // One existing trash operation and one journal record, even across multiple groups.
        let job_id = self.submit_job_titled(
            "Papierkorb: Duplikate".into(),
            JobTitleDto::new("dupesTrash", "", 0),
            dirs,
            move |_| {
                Box::new(move |job| {
                    let mut report =
                        ops::trash_items_checked(&LocalVfs, &items, job, &mut |path| {
                            let Some(&(group, entry, keep)) = checks.get(path.path()) else {
                                return Some("changed".into());
                            };
                            let group = &result.groups[group];
                            candidate_reason(
                                group.size,
                                &group.entries[entry],
                                &group.entries[keep],
                            )
                            .map(str::to_owned)
                        });
                    recorder.record(recorder.journal.record_trash(&report));
                    // Consume the snapshot after use. UI rescans after the job completes.
                    slot.lock_unpoisoned().result = None;
                    report.cancelled |= job.is_cancelled();
                    report
                })
            },
        )?;
        Ok(TrashResultDto { job_id, skipped })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Sink;
    impl EventSink for Sink {
        fn emit(&self, _: CoreEventDto) {}
    }
    #[test]
    fn dupes_never_touch_deselected_files() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("data");
        std::fs::create_dir(&root).unwrap();
        for name in ["keeper", "retained", "selected", "unloaded"] {
            std::fs::write(root.join(name), b"same").unwrap();
        }
        let mtime = std::fs::metadata(root.join("retained"))
            .unwrap()
            .modified()
            .unwrap();
        let state = AppState::new(Arc::new(Sink), dir.path().into(), dir.path().join("config"));
        let id = state
            .dupes_start(
                &[root.to_string_lossy().into_owned()],
                DupesOptionsDto {
                    kinds: vec![],
                    min_size: 1,
                    include_projects: vec![],
                },
            )
            .unwrap();
        state.jobs.wait(id).unwrap();
        let path = |name| root.join(name).to_string_lossy().into_owned();
        let result = state
            .dupes_trash(
                id,
                vec![KeepChoice {
                    group_index: 0,
                    keep_path: path("keeper"),
                    also_keep: vec![path("retained")],
                    trash_paths: Some(vec![path("selected")]),
                }],
            )
            .unwrap();
        assert_eq!(
            state.jobs.wait(result.job_id).unwrap().state,
            JobState::Done
        );
        for name in ["keeper", "retained", "unloaded"] {
            assert_eq!(std::fs::read(root.join(name)).unwrap(), b"same");
        }
        assert_eq!(
            std::fs::metadata(root.join("retained"))
                .unwrap()
                .modified()
                .unwrap(),
            mtime
        );
        assert!(!root.join("selected").exists());
    }
    #[test]
    fn dupes_never_touch_excluded_files() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("data");
        let hidden = root.join("node_modules/c");
        std::fs::create_dir_all(hidden.parent().unwrap()).unwrap();
        for path in [root.join("a"), root.join("b"), hidden.clone()] {
            std::fs::write(path, b"same").unwrap();
        }
        let mtime = std::fs::metadata(&hidden).unwrap().modified().unwrap();
        let state = AppState::new(Arc::new(Sink), dir.path().into(), dir.path().join("config"));
        let root = root.to_string_lossy().into_owned();
        let opts = DupesOptionsDto {
            kinds: vec![],
            min_size: 1,
            include_projects: vec![],
        };
        let id = state
            .dupes_start(std::slice::from_ref(&root), opts)
            .unwrap();
        state.jobs.wait(id).unwrap();
        let page = state.dupes_page(id, 0, 100).unwrap();
        assert_eq!(page.groups.len(), 1);
        assert_eq!(page.groups[0].entries.len(), 2);
        assert_eq!(page.exclusions.skipped, 1);
        assert!(page
            .groups
            .iter()
            .flat_map(|group| &group.entries)
            .all(|e| !e.path.ends_with("/c")));
        let suggestions = state.dupes_suggest(id, KeepRuleDto::Oldest, &root).unwrap();
        assert!(suggestions
            .iter()
            .all(|s| !s.choice.keep_path.ends_with("/c") && s.redundant_count == 1));
        let result = state
            .dupes_trash(id, suggestions.into_iter().map(|s| s.choice).collect())
            .unwrap();
        let status = state.jobs.wait(result.job_id).unwrap();
        assert_eq!(status.state, JobState::Done);
        assert_eq!(std::fs::read(&hidden).unwrap(), b"same");
        assert_eq!(
            std::fs::metadata(&hidden).unwrap().modified().unwrap(),
            mtime
        );
    }

    #[test]
    fn dupes_never_touch_files_outside_the_kind_filter() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("data");
        let hidden = root.join("c.txt");
        std::fs::create_dir_all(hidden.parent().unwrap()).unwrap();
        for path in [root.join("a.mp4"), root.join("b.mp4"), hidden.clone()] {
            std::fs::write(path, b"same").unwrap();
        }
        let mtime = std::fs::metadata(&hidden).unwrap().modified().unwrap();
        let state = AppState::new(Arc::new(Sink), dir.path().into(), dir.path().join("config"));
        let root = root.to_string_lossy().into_owned();
        let opts = DupesOptionsDto {
            kinds: vec!["video".into()],
            min_size: 1,
            include_projects: vec![],
        };
        let id = state
            .dupes_start(std::slice::from_ref(&root), opts)
            .unwrap();
        state.jobs.wait(id).unwrap();
        let page = state.dupes_page(id, 0, 100).unwrap();
        assert_eq!(page.groups.len(), 1);
        assert_eq!(page.groups[0].entries.len(), 2);
        assert_eq!(page.kind_filter.unwrap().skipped, 1);
        assert!(page
            .groups
            .iter()
            .flat_map(|group| &group.entries)
            .all(|e| !e.path.ends_with("/c.txt")));
        let suggestions = state.dupes_suggest(id, KeepRuleDto::Oldest, &root).unwrap();
        assert!(suggestions
            .iter()
            .all(|s| !s.choice.keep_path.ends_with("/c.txt") && s.redundant_count == 1));
        let result = state
            .dupes_trash(id, suggestions.into_iter().map(|s| s.choice).collect())
            .unwrap();
        let status = state.jobs.wait(result.job_id).unwrap();
        assert_eq!(status.state, JobState::Done);
        assert_eq!(std::fs::read(&hidden).unwrap(), b"same");
        assert_eq!(
            std::fs::metadata(&hidden).unwrap().modified().unwrap(),
            mtime
        );
    }

    #[test]
    fn dupes_start_rejects_unknown_kinds() {
        let dir = tempfile::tempdir().unwrap();
        let state = AppState::new(Arc::new(Sink), dir.path().into(), dir.path().join("config"));
        let root = dir.path().to_string_lossy().into_owned();
        for kinds in [vec!["folder".into()], vec!["video".into(); 12]] {
            let error = state
                .dupes_start(
                    std::slice::from_ref(&root),
                    DupesOptionsDto {
                        kinds,
                        min_size: 1,
                        include_projects: vec![],
                    },
                )
                .unwrap_err();
            assert_eq!(error.kind, "invalidInput");
        }
    }

    #[test]
    fn include_projects_rejects_more_than_200_paths() {
        let dir = tempfile::tempdir().unwrap();
        let state = AppState::new(Arc::new(Sink), dir.path().into(), dir.path().join("config"));
        let root = dir.path().to_string_lossy().into_owned();
        let err = state
            .dupes_start(
                std::slice::from_ref(&root),
                DupesOptionsDto {
                    kinds: vec![],
                    min_size: 1,
                    include_projects: vec![root.clone(); 201],
                },
            )
            .unwrap_err();
        assert_eq!(err.kind, "invalidInput");
    }

    #[test]
    fn duplicates_use_one_trash_job_and_one_undo_entry() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("data");
        std::fs::create_dir(&root).unwrap();
        for name in ["a", "b", "c"] {
            std::fs::write(root.join(name), b"same").unwrap();
        }
        let state = AppState::new(Arc::new(Sink), dir.path().into(), dir.path().join("config"));
        let id = state
            .dupes_start(
                &[root.to_string_lossy().into_owned()],
                DupesOptionsDto {
                    kinds: vec![],
                    min_size: 1,
                    include_projects: vec![],
                },
            )
            .unwrap();
        state.jobs.wait(id).unwrap();
        let before = state.jobs.list().len();
        let keep = root.join("a");
        let slot = state.dupes.get(id).unwrap();
        slot.lock().unwrap().result.as_mut().unwrap().cancelled = true;
        assert_eq!(
            state
                .dupes_trash(
                    id,
                    vec![KeepChoice {
                        group_index: 0,
                        also_keep: Vec::new(),
                        trash_paths: None,
                        keep_path: keep.to_string_lossy().into_owned()
                    }]
                )
                .err()
                .unwrap()
                .kind,
            "invalidInput"
        );
        assert_eq!(state.jobs.list().len(), before);
        slot.lock().unwrap().result.as_mut().unwrap().cancelled = false;
        let result = state
            .dupes_trash(
                id,
                vec![KeepChoice {
                    group_index: 0,
                    also_keep: Vec::new(),
                    trash_paths: None,
                    keep_path: keep.to_string_lossy().into_owned(),
                }],
            )
            .unwrap();
        let status = state.jobs.wait(result.job_id).unwrap();
        assert_eq!(status.state, JobState::Done);
        assert_eq!(state.jobs.list().len(), before + 1);
        assert!(keep.exists());
        assert!(!root.join("b").exists());
        assert!(!root.join("c").exists());
        let history = state.undo_list();
        assert_eq!(history.len(), 1);
        state.undo_run(history[0].id);
        assert!(root.join("b").exists());
        assert!(root.join("c").exists());
    }
}

#[cfg(test)]
#[test]
fn usage_and_similar_pages_include_exclusion_counts() {
    struct Sink;
    impl EventSink for Sink {
        fn emit(&self, _: CoreEventDto) {}
    }
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("data");
    std::fs::create_dir_all(root.join("node_modules")).unwrap();
    std::fs::write(root.join("node_modules/image.png"), "skip").unwrap();
    std::fs::write(root.join("file.txt"), "keep").unwrap();
    let state = AppState::new(Arc::new(Sink), dir.path().into(), dir.path().join("config"));
    let root = root.to_string_lossy().into_owned();
    let usage = state
        .usage_start(
            &root,
            UsageOptionsDto {
                one_file_system: true,
                include_projects: vec![],
            },
        )
        .unwrap();
    assert_eq!(state.jobs.wait(usage).unwrap().state, JobState::Done);
    let page = state.usage_node(usage, None).unwrap();
    assert_eq!(page.exclusions.skipped, 1);
    assert_eq!(page.children.len(), 1);
    let similar = state
        .similar_start(
            &[root],
            crate::similar_space::SimilarOptionsDto {
                min_size: 1,
                max_distance: 6.0,
                include_projects: vec![],
            },
        )
        .unwrap();
    assert_eq!(state.jobs.wait(similar).unwrap().state, JobState::Done);
    let page = state.similar_page(similar, 0, 100).unwrap();
    assert_eq!(page.exclusions.skipped, 1);
    assert_eq!(serde_json::to_value(page).unwrap()["incomplete"], false);
}

#[cfg(unix)]
#[test]
fn usage_alias_uses_resolved_job_path_and_conflicts_with_reserved_target() {
    struct Sink;
    impl EventSink for Sink {
        fn emit(&self, _: CoreEventDto) {}
    }
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("target");
    std::fs::create_dir(&target).unwrap();
    let alias = dir.path().join("alias");
    std::os::unix::fs::symlink(&target, &alias).unwrap();
    let state = AppState::new(Arc::new(Sink), dir.path().into(), dir.path().join("config"));
    let options = || UsageOptionsDto {
        one_file_system: true,
        include_projects: vec![],
    };
    let resolved = target.canonicalize().unwrap();
    let reservation = crate::mount_guard::registry()
        .unmount(resolved.clone())
        .unwrap();
    assert_eq!(
        state
            .usage_start(alias.to_str().unwrap(), options())
            .unwrap_err()
            .kind,
        "busy"
    );
    drop(reservation);
    let id = state
        .usage_start(alias.to_str().unwrap(), options())
        .unwrap();
    state.jobs.wait(id).unwrap();
    let status = state.jobs().into_iter().find(|job| job.id == id).unwrap();
    assert_eq!(status.title.unwrap().first, resolved.to_string_lossy());
}
