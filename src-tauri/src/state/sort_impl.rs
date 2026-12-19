use super::*;
use crate::sort::{plan_dto, SortPlanDto, SortPlanPageDto};
use dualfile_core::{
    filekind::MountTable,
    sort::{self, PlanError, SortRequest},
    vfs::Scheme,
};
use std::time::SystemTime;

fn invalid_token() -> UiError {
    UiError::new("invalidToken", "invalidToken")
}

impl AppState {
    pub fn sort_plan(
        &self,
        source: &str,
        target_root: &str,
        names: Option<Vec<String>>,
    ) -> Result<SortPlanDto, UiError> {
        let place = |raw| {
            let path = self
                .path(raw)
                .map_err(|_| UiError::new("unsupported", "unsupportedPlace"))?;
            if path.scheme() != Scheme::Local
                || path.outer().is_some()
                || path.path().parent().is_none()
            {
                return Err(UiError::new("unsupported", "unsupportedPlace"));
            }
            Ok(path)
        };
        let source = place(source)?;
        let target_root = place(target_root)?;
        for path in [&source, &target_root] {
            self.require_writable(std::slice::from_ref(path))?;
        }
        let (settings, _) = self.load_core_settings();
        let mount_info = self.mount_table();
        let mounts = mount_info.as_deref().and_then(MountTable::parse);
        let plan = sort::plan(
            &SortRequest {
                source_dir: source,
                target_root,
                names,
                rules: &settings.sort.rules,
                exclusions: None,
                exclusion_settings: Some(&settings.exclusions),
                require_writable: true,
                mount_info: mount_info.as_deref(),
                profile: NameProfile::Standard,
                mounts: mounts.as_ref(),
                now: SystemTime::now(),
            },
            &ops::JobHandle::silent(),
        )
        .map_err(|error| match error {
            PlanError::Core(dualfile_core::Error::Unsupported(_)) => {
                UiError::new("unsupported", "unsupportedPlace")
            }
            PlanError::Core(_) => UiError::new("sortPlanFailed", "sortPlanFailed"),
            PlanError::ProjectFolder(label) => UiError {
                label: Some(label),
                ..UiError::new("projectFolder", "projectFolder")
            },
            PlanError::TargetExcluded => UiError::new("targetExcluded", "targetExcluded"),
        })?;
        let dto = plan_dto(&plan);
        self.sorts.insert(plan);
        Ok(dto)
    }

    pub fn sort_plan_page(
        &self,
        token: &str,
        offset: u64,
        limit: u64,
    ) -> Result<SortPlanPageDto, UiError> {
        self.sorts
            .page(
                token,
                offset.try_into().unwrap_or(usize::MAX),
                limit.try_into().unwrap_or(usize::MAX),
            )
            .ok_or_else(invalid_token)
    }

    pub fn sort_run(&self, token: &str, names: Vec<String>) -> Result<u64, UiError> {
        let plan = self
            .sorts
            .take_checked(token, &names)
            .map_err(|_| UiError::new("invalidInput", "sortSelection"))?
            .ok_or_else(invalid_token)?;
        if !plan.exclusions_unchanged(&self.load_core_settings().0.exclusions) {
            return Err(invalid_token());
        }
        let selected = sort::select(&plan, &names)?;
        let mut dirs = vec![
            vpath_text(&plan.source_dir),
            vpath_text(&plan.resolved_source),
        ];
        for root in [&plan.target_root, &plan.resolved_target] {
            dirs.push(vpath_text(root));
            for row in &selected {
                let Some(relative) = row.target_dir.as_deref() else {
                    continue;
                };
                let mut directory = root.clone();
                for component in relative.split('/') {
                    let Ok(next) = directory.join(component) else {
                        break;
                    };
                    dirs.push(vpath_text(&next));
                    directory = next;
                }
            }
        }
        dirs.sort_unstable();
        dirs.dedup();
        let recorder = self.undo_recorder(dirs.clone());
        let paths = JobPaths {
            touched: [
                &plan.source_dir,
                &plan.resolved_source,
                &plan.target_root,
                &plan.resolved_target,
            ]
            .into_iter()
            .map(vpath_text)
            .collect(),
            dirs,
        };
        let source_name = plan
            .source_dir
            .path()
            .file_name()
            .unwrap_or_default()
            .to_string_lossy();
        let title = JobTitleDto::new("sort", source_name.as_ref(), 0);
        let name = format!("Einsortieren: {source_name}");
        self.submit_job_titled(name, title, paths, move |_| {
            Box::new(move |job| {
                let Ok(result) = sort::run(&plan, &names, job) else {
                    return ops::OpReport {
                        failed: names
                            .iter()
                            .filter_map(|name| plan.source_dir.join(name).ok())
                            .map(|path| (path, dualfile_core::Error::InvalidInput("sortSelection")))
                            .collect(),
                        ..Default::default()
                    };
                };
                let (recorded, incomplete) = result.record_undo(&recorder.journal);
                let mut report = result.operations;
                for (source, reason) in result.reasons {
                    if let Ok(serde_json::Value::String(code)) = serde_json::to_value(reason) {
                        report.warnings.push((source, code));
                    }
                }
                if !report.created.is_empty() {
                    if matches!(recorded, Ok(Some(_))) {
                        report
                            .warnings
                            .push((plan.source_dir.clone(), "undoRecorded".into()));
                    }
                    if incomplete || !matches!(recorded, Ok(Some(_))) {
                        report
                            .warnings
                            .push((plan.source_dir.clone(), "undoIncomplete".into()));
                    }
                    recorder.record(recorded);
                }
                report
            })
        })
    }
}
