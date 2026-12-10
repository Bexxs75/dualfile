//! Bounded scan sessions. Closing a running session cannot resurrect its result.
use crate::convert::UiError;
use dualfile_core::poison::MutexExt;
use dualfile_core::{
    dupes::{suggest_keep, DupeResult, KeepRule},
    usage::{UsageNode, UsageResult, UsageTotals},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Instant,
};

pub fn invalid() -> UiError {
    UiError::new("invalidInput", "Ungültige Scan-Auswahl")
}
pub fn gone() -> UiError {
    UiError::new("notFound", "Das Messergebnis ist nicht (mehr) vorhanden")
}
#[derive(Default, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanProgress {
    pub stage: String,
    pub entries: u64,
    pub bytes: u64,
    pub total: Option<u64>,
}
pub struct Slot<T> {
    pub result: Option<T>,
    pub thumbnail_cancel: dualfile_core::ops::JobHandle,
    pub error: Option<UiError>,
    pub progress: ScanProgress,
    pub started: Instant,
    pub seconds: f64,
}
impl<T> Default for Slot<T> {
    fn default() -> Self {
        Self {
            result: None,
            thumbnail_cancel: dualfile_core::ops::JobHandle::silent(),
            error: None,
            progress: ScanProgress::default(),
            started: Instant::now(),
            seconds: 0.0,
        }
    }
}
pub struct ScanStore<T> {
    slots: Mutex<HashMap<u64, Arc<Mutex<Slot<T>>>>>,
}
impl<T> Default for ScanStore<T> {
    fn default() -> Self {
        Self {
            slots: Mutex::new(HashMap::new()),
        }
    }
}
impl<T> ScanStore<T> {
    // Submission holds this lock until the job id is installed, including queued jobs.
    pub fn start(
        &self,
        submit: impl FnOnce(Arc<Mutex<Slot<T>>>) -> Result<u64, UiError>,
    ) -> Result<u64, UiError> {
        let mut slots = self.slots.lock_unpoisoned();
        if slots.len() >= 2 {
            return Err(UiError::new(
                "invalidInput",
                "Es sind schon zwei Messungen offen",
            ));
        }
        let slot = Arc::new(Mutex::new(Slot::default()));
        let id = submit(slot.clone())?;
        slots.insert(id, slot);
        Ok(id)
    }
    pub fn get(&self, id: u64) -> Result<Arc<Mutex<Slot<T>>>, UiError> {
        self.slots
            .lock_unpoisoned()
            .get(&id)
            .cloned()
            .ok_or_else(gone)
    }
    pub fn close(&self, id: u64) -> Result<(), UiError> {
        self.slots
            .lock_unpoisoned()
            .remove(&id)
            .map(|slot| slot.lock_unpoisoned().thumbnail_cancel.cancel())
            .ok_or_else(gone)
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageOptionsDto {
    #[serde(default)]
    pub include_projects: Vec<String>,
    pub one_file_system: bool,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DupesOptionsDto {
    #[serde(default)]
    pub kinds: Vec<String>,
    #[serde(default)]
    pub include_projects: Vec<String>,
    pub min_size: u64,
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TotalsDto {
    pub size: u64,
    pub allocated: u64,
    pub files: u64,
    pub directories: u64,
}
impl From<UsageTotals> for TotalsDto {
    fn from(t: UsageTotals) -> Self {
        Self {
            size: t.size,
            allocated: t.allocated,
            files: t.files,
            directories: t.directories,
        }
    }
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageEntryDto {
    pub path: String,
    pub totals: TotalsDto,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsagePageDto {
    pub kinds: Vec<KindTotalsDto>,
    pub exclusions: crate::exclusions::ExclusionSummaryDto,
    pub ready: bool,
    pub progress: ScanProgress,
    pub seconds: f64,
    pub path: String,
    pub totals: Option<TotalsDto>,
    pub children: Vec<UsageEntryDto>,
    pub other: Option<TotalsDto>,
    pub issues: Vec<(String, String)>,
    pub skipped_count: u64,
    pub incomplete: bool,
}
fn find_node<'a>(node: &'a UsageNode, path: &Path) -> Option<&'a UsageNode> {
    if node.path == path {
        Some(node)
    } else {
        node.children.iter().find_map(|n| find_node(n, path))
    }
}
pub fn usage_page(slot: &Slot<UsageResult>, path: Option<&Path>) -> Result<UsagePageDto, UiError> {
    if let Some(e) = &slot.error {
        return Err(e.clone());
    }
    let mut page = UsagePageDto {
        kinds: vec![],
        exclusions: Default::default(),
        ready: false,
        progress: slot.progress.clone(),
        seconds: slot.seconds,
        path: String::new(),
        totals: None,
        children: vec![],
        other: None,
        issues: vec![],
        skipped_count: 0,
        incomplete: false,
    };
    if let Some(r) = &slot.result {
        let n = match path {
            Some(p) => find_node(&r.root, p).ok_or_else(invalid)?,
            None => &r.root,
        };
        page.exclusions = (&r.exclusions).into();
        page.ready = true;
        page.path = n.path.to_string_lossy().into_owned();
        page.totals = Some(n.totals.into());
        page.kinds = dualfile_core::filekind::FileKind::ALL
            .into_iter()
            .filter_map(|kind| {
                let totals = r.kinds.get(kind);
                (totals.files > 0).then(|| KindTotalsDto {
                    kind: kind.id(),
                    totals: totals.into(),
                })
            })
            .collect();
        page.kinds.sort_by(|a, b| {
            b.totals
                .allocated
                .cmp(&a.totals.allocated)
                .then_with(|| a.kind.cmp(b.kind))
        });
        page.other = n.other.map(Into::into);
        page.children = n
            .children
            .iter()
            .map(|n| UsageEntryDto {
                path: n.path.to_string_lossy().into_owned(),
                totals: n.totals.into(),
            })
            .collect();
        page.children.sort_by(|a, b| {
            b.totals
                .allocated
                .cmp(&a.totals.allocated)
                .then(a.path.cmp(&b.path))
        });
        page.issues = r
            .skipped
            .iter()
            .map(|(p, e)| (p.clone(), crate::convert::scan_issue(*e).into()))
            .collect();
        page.skipped_count = r.skipped_count;
        page.incomplete = r.incomplete || r.cancelled;
    }
    Ok(page)
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeepChoice {
    pub group_index: usize,
    pub keep_path: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub also_keep: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trash_paths: Option<Vec<String>>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum KeepRuleDto {
    Oldest,
    Newest,
    ShortestPath,
    InFolder,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DupeEntryDto {
    pub path: String,
    pub modified: Option<i64>,
    pub protected: bool,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DupeGroupDto {
    pub confirmed: bool,
    pub group_index: usize,
    pub size: u64,
    pub reclaimable_bytes: u64,
    pub entries: Vec<DupeEntryDto>,
    pub entries_total: usize,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DupesPageDto {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind_filter: Option<KindFilterDto>,
    pub exclusions: crate::exclusions::ExclusionSummaryDto,
    pub ready: bool,
    pub progress: ScanProgress,
    pub total: usize,
    pub reclaimable_bytes: u64,
    pub groups: Vec<DupeGroupDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_offset: Option<usize>,
    pub incomplete: bool,
    pub cancelled: bool,
    pub issues: Vec<(String, String)>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DupeReviewWindow {
    pub row_limit: usize,
    #[serde(default)]
    pub member_offset: usize,
    #[serde(default)]
    pub keep_paths: Option<Vec<String>>,
}

#[cfg(test)]
fn dupes_page(
    slot: &Slot<DupeResult>,
    offset: usize,
    limit: usize,
) -> Result<DupesPageDto, UiError> {
    dupes_review_page(slot, offset, limit, None)
}

pub fn dupes_review_page(
    slot: &Slot<DupeResult>,
    offset: usize,
    limit: usize,
    window: Option<&DupeReviewWindow>,
) -> Result<DupesPageDto, UiError> {
    if let Some(e) = &slot.error {
        return Err(e.clone());
    }
    let mut page = DupesPageDto {
        kind_filter: None,
        exclusions: Default::default(),
        ready: false,
        progress: slot.progress.clone(),
        total: 0,
        reclaimable_bytes: 0,
        groups: vec![],
        next_offset: window.map(|_| offset),
        incomplete: false,
        cancelled: false,
        issues: vec![],
    };
    if let Some(r) = &slot.result {
        page.exclusions = (&r.exclusions).into();
        page.ready = true;
        page.total = r.groups.len();
        let filter = &r.kind_filter;
        if !filter.kinds.is_empty() {
            page.kind_filter = Some(KindFilterDto {
                kinds: filter.kinds.iter().map(|kind| kind.id()).collect(),
                skipped: filter.skipped,
                sniffed: filter.sniffed,
            });
        }
        page.reclaimable_bytes = r.groups.iter().map(|g| g.reclaimable_bytes).sum();
        page.incomplete = r.incomplete;
        page.cancelled = r.cancelled;
        page.issues = r
            .skipped
            .iter()
            .map(|(p, e)| (p.clone(), crate::convert::scan_issue(*e).into()))
            .collect();
        let mut budget = window.map_or(usize::MAX, |window| window.row_limit.min(20_000));
        for (i, group) in r
            .groups
            .iter()
            .enumerate()
            .skip(offset)
            .take(limit.clamp(1, 100))
        {
            let keeper = if let Some(paths) = window.and_then(|window| window.keep_paths.as_ref()) {
                let keeper = paths.get(i - offset).and_then(|path| {
                    group
                        .entries
                        .iter()
                        .find(|entry| entry.path == Path::new(path))
                });
                if keeper.is_none() {
                    page.next_offset = Some(i + 1);
                    continue;
                }
                keeper
            } else {
                None
            };
            if budget < 3 {
                break;
            }
            if window.is_some() {
                page.next_offset = Some(i + 1);
            }
            let start = if i == offset {
                window.map_or(0, |window| window.member_offset)
            } else {
                0
            };
            let mut members = group
                .entries
                .iter()
                .skip(start)
                .take(budget - 1)
                .collect::<Vec<_>>();
            if let Some(keeper) = keeper {
                if start == 0 && !members.iter().any(|entry| entry.path == keeper.path) {
                    if let Some(last) = members.last_mut() {
                        *last = keeper;
                    }
                }
            }
            budget -= members.len() + 1;
            page.groups.push(DupeGroupDto {
                confirmed: true,
                group_index: i,
                size: group.size,
                reclaimable_bytes: group.reclaimable_bytes,
                entries_total: group.entries.len(),
                entries: members
                    .into_iter()
                    .map(|entry| DupeEntryDto {
                        path: entry.path.to_string_lossy().into_owned(),
                        modified: entry.modified.map(crate::convert::millis),
                        protected: entry.hard_links > 1 || !entry.linked_paths.is_empty(),
                    })
                    .collect(),
            });
        }
    }
    Ok(page)
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeepSuggestionDto {
    pub confirmed: bool,
    #[serde(flatten)]
    pub choice: KeepChoice,
    pub redundant_count: usize,
    pub redundant_bytes: u64,
}
pub fn suggestions(
    result: &DupeResult,
    rule: KeepRuleDto,
    folder: PathBuf,
) -> Vec<KeepSuggestionDto> {
    result
        .groups
        .iter()
        .enumerate()
        .filter_map(|(i, g)| {
            suggest_keep(
                g,
                match rule {
                    KeepRuleDto::Oldest => KeepRule::Oldest,
                    KeepRuleDto::Newest => KeepRule::Newest,
                    KeepRuleDto::ShortestPath => KeepRule::ShortestPath,
                    KeepRuleDto::InFolder => KeepRule::InFolder(folder.clone()),
                },
            )
            .map(|s| {
                let count = g
                    .entries
                    .iter()
                    .filter(|e| {
                        e.path != s.keep.path && e.hard_links <= 1 && e.linked_paths.is_empty()
                    })
                    .count();
                KeepSuggestionDto {
                    confirmed: true,
                    choice: KeepChoice {
                        group_index: i,
                        also_keep: Vec::new(),
                        trash_paths: None,
                        keep_path: s.keep.path.to_string_lossy().into_owned(),
                    },
                    redundant_count: count,
                    redundant_bytes: (count as u64).saturating_mul(g.size),
                }
            })
        })
        .collect()
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkippedDto {
    pub path: String,
    pub reason: String,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrashResultDto {
    pub job_id: u64,
    pub skipped: Vec<SkippedDto>,
}
pub(crate) fn unchanged(path: &Path, size: u64, modified: Option<std::time::SystemTime>) -> bool {
    // Reject symlink components as well as leaf links; a replaced ancestor must not redirect trash.
    if path
        .ancestors()
        .any(|p| std::fs::symlink_metadata(p).map_or(true, |m| m.file_type().is_symlink()))
    {
        return false;
    }
    std::fs::symlink_metadata(path).is_ok_and(|m| {
        m.is_file() && m.len() == size && modified.is_some() && m.modified().ok() == modified
    })
}
/// Recheck the keeper as well as the candidate immediately before each trash call.
pub fn candidate_reason(
    size: u64,
    entry: &dualfile_core::dupes::DupeEntry,
    keep: &dualfile_core::dupes::DupeEntry,
) -> Option<&'static str> {
    if entry.path == keep.path {
        return Some("keeperChanged");
    }
    if !unchanged(&keep.path, size, keep.modified) {
        return Some("keeperChanged");
    }
    if entry.hard_links > 1 || !entry.linked_paths.is_empty() || current_links(&entry.path) > 1 {
        return Some("hardlink");
    }
    if !unchanged(&entry.path, size, entry.modified) {
        return Some("changed");
    }
    None
}

/// Fail closed for a changed/missing keeper. Each group is accepted at most once.
pub fn trash_candidates(
    result: &DupeResult,
    choices: &[KeepChoice],
) -> Result<(Vec<String>, Vec<SkippedDto>), UiError> {
    let mut groups = HashSet::new();
    let mut paths = HashSet::new();
    let mut skipped = vec![];
    let retained: HashSet<_> = choices
        .iter()
        .flat_map(|choice| {
            std::iter::once(Path::new(&choice.keep_path))
                .chain(choice.also_keep.iter().map(Path::new))
        })
        .collect();
    for c in choices {
        if !groups.insert(c.group_index) {
            return Err(invalid());
        }
        let g = result.groups.get(c.group_index).ok_or_else(invalid)?;
        let members: std::collections::HashMap<&Path, _> = g
            .entries
            .iter()
            .map(|entry| (entry.path.as_path(), entry))
            .collect();
        let keep = members
            .get(Path::new(&c.keep_path))
            .copied()
            .ok_or_else(invalid)?;
        let mut exclusions = HashSet::new();
        for path in &c.also_keep {
            if Path::new(path) == keep.path
                || !members.contains_key(Path::new(path))
                || !exclusions.insert(Path::new(path))
            {
                return Err(invalid());
            }
        }
        let candidates: Vec<_> = if let Some(wanted) = &c.trash_paths {
            let mut seen = HashSet::new();
            wanted
                .iter()
                .map(|path| {
                    if retained.contains(Path::new(path)) || !seen.insert(Path::new(path)) {
                        return Err(invalid());
                    }
                    members.get(Path::new(path)).copied().ok_or_else(invalid)
                })
                .collect::<Result<_, _>>()?
        } else {
            g.entries
                .iter()
                .filter(|entry| !retained.contains(entry.path.as_path()))
                .collect()
        };
        for e in candidates {
            let reason = candidate_reason(g.size, e, keep);
            let path = e.path.to_string_lossy().into_owned();
            if let Some(reason) = reason {
                skipped.push(SkippedDto {
                    path,
                    reason: reason.into(),
                });
            } else {
                paths.insert(path);
            }
        }
    }
    let mut paths: Vec<_> = paths.into_iter().collect();
    paths.sort();
    Ok((paths, skipped))
}
pub(crate) fn current_links(path: &Path) -> u64 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        std::fs::symlink_metadata(path).map_or(0, |m| m.nlink())
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        1
    }
}

#[derive(Serialize)]
pub struct KindTotalsDto {
    pub kind: &'static str,
    pub totals: TotalsDto,
}

#[derive(Serialize)]
pub struct KindFilterDto {
    pub kinds: Vec<&'static str>,
    pub skipped: u64,
    pub sniffed: u64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use dualfile_core::dupes::{DupeEntry, DupeGroup};
    fn fixture() -> (tempfile::TempDir, DupeResult) {
        let dir = tempfile::tempdir().unwrap();
        let entries = ["a", "b", "c"]
            .iter()
            .map(|name| {
                let path = dir.path().join(name);
                std::fs::write(&path, b"same").unwrap();
                DupeEntry {
                    modified: std::fs::metadata(&path).unwrap().modified().ok(),
                    path,
                    linked_paths: vec![],
                    hard_links: 1,
                }
            })
            .collect();
        (
            dir,
            DupeResult {
                groups: vec![DupeGroup {
                    hash: "hash".into(),
                    size: 4,
                    entries,
                    reclaimable_bytes: 8,
                }],
                ..Default::default()
            },
        )
    }
    fn choice(r: &DupeResult) -> KeepChoice {
        KeepChoice {
            group_index: 0,
            also_keep: Vec::new(),
            trash_paths: None,
            keep_path: r.groups[0].entries[0].path.to_string_lossy().into_owned(),
        }
    }
    #[test]
    fn trash_candidates_validates_also_keep() {
        let (_dir, result) = fixture();
        let path = |index: usize| {
            result.groups[0].entries[index]
                .path
                .to_string_lossy()
                .into_owned()
        };
        for also_keep in [vec![path(0)], vec![path(1), path(1)], vec!["/other".into()]] {
            let choice = KeepChoice {
                also_keep,
                ..choice(&result)
            };
            assert_eq!(
                trash_candidates(&result, &[choice]).unwrap_err().kind,
                "invalidInput"
            );
        }
        let choice = KeepChoice {
            also_keep: vec![path(1)],
            ..choice(&result)
        };
        let (candidates, skipped) = trash_candidates(&result, &[choice]).unwrap();
        assert_eq!(candidates, [path(2)]);
        assert!(skipped.is_empty());
    }

    #[test]
    fn trash_candidates_ignores_groups_not_in_choices() {
        let (_first_dir, mut first) = fixture();
        let (_second_dir, mut second) = fixture();
        first.groups.append(&mut second.groups);
        let (candidates, skipped) = trash_candidates(&first, &[choice(&first)]).unwrap();
        assert_eq!(candidates.len(), 2);
        assert!(skipped.is_empty());
        for entry in &first.groups[1].entries {
            assert!(!candidates.iter().any(|path| Path::new(path) == entry.path));
        }
    }

    #[test]
    fn dupes_review_pages_bound_members_and_show_the_keeper() {
        let (_dir, result) = fixture();
        let path = result.groups[0].entries[2]
            .path
            .to_string_lossy()
            .into_owned();
        let slot = Slot {
            result: Some(result),
            ..Default::default()
        };
        let page = dupes_review_page(
            &slot,
            0,
            100,
            Some(&DupeReviewWindow {
                row_limit: 3,
                member_offset: 0,
                keep_paths: Some(vec![path.clone()]),
            }),
        )
        .unwrap();
        assert_eq!(page.groups[0].entries_total, 3);
        assert_eq!(page.groups[0].entries.len(), 2);
        assert_eq!(page.groups[0].entries[1].path, path);
        let page = dupes_review_page(
            &slot,
            0,
            100,
            Some(&DupeReviewWindow {
                row_limit: 3,
                member_offset: 2,
                keep_paths: None,
            }),
        )
        .unwrap();
        assert_eq!(page.groups[0].entries.len(), 1);
        assert_eq!(page.groups[0].entries[0].path, path);
    }
    #[test]
    fn dupes_review_budget_skips_groups_without_a_review_keeper() {
        let (_first_dir, mut first) = fixture();
        let (_second_dir, mut second) = fixture();
        let keeper = second.groups[0].entries[0]
            .path
            .to_string_lossy()
            .into_owned();
        first.groups.append(&mut second.groups);
        let slot = Slot {
            result: Some(first),
            ..Default::default()
        };
        let window = DupeReviewWindow {
            row_limit: 3,
            member_offset: 0,
            keep_paths: Some(vec![String::new(), keeper]),
        };
        let empty = dupes_review_page(&slot, 0, 1, Some(&window)).unwrap();
        assert!(empty.groups.is_empty());
        assert_eq!(empty.next_offset, Some(1));
        let page = dupes_review_page(&slot, 0, 2, Some(&window)).unwrap();
        assert_eq!(page.next_offset, Some(2));
        assert_eq!(page.groups.len(), 1);
        assert_eq!(page.groups[0].group_index, 1);
        assert_eq!(page.groups[0].entries.len(), 2);
    }

    #[test]
    fn held_limit_and_close_running_cannot_resurrect() {
        let store = ScanStore::<u8>::default();
        let mut worker = None;
        store
            .start(|slot| {
                worker = Some(slot);
                Ok(1)
            })
            .unwrap();
        store.start(|_| Ok(2)).unwrap();
        assert_eq!(store.start(|_| Ok(3)).unwrap_err().kind, "invalidInput");
        store.close(1).unwrap();
        worker.unwrap().lock().unwrap().result = Some(7);
        assert!(store.get(1).is_err());
        store.start(|_| Ok(3)).unwrap();
    }
    #[test]
    fn untrusted_keeper_and_repeated_group_rejected() {
        let (_d, r) = fixture();
        let mut c = choice(&r);
        c.keep_path = "/outside".into();
        assert_eq!(trash_candidates(&r, &[c]).unwrap_err().kind, "invalidInput");
        assert!(trash_candidates(&r, &[choice(&r), choice(&r)]).is_err());
    }
    #[test]
    fn one_kept_and_changed_files_skipped() {
        let (_d, r) = fixture();
        let c = choice(&r);
        let (paths, skipped) = trash_candidates(&r, std::slice::from_ref(&c)).unwrap();
        assert_eq!(paths.len(), 2);
        assert!(!paths.contains(&c.keep_path));
        assert!(skipped.is_empty());
        std::fs::write(&r.groups[0].entries[1].path, b"changed").unwrap();
        let (paths, skipped) = trash_candidates(&r, &[c]).unwrap();
        assert_eq!(paths.len(), 1);
        assert_eq!(skipped[0].reason, "changed");
    }
    #[test]
    fn missing_keeper_protects_whole_group() {
        let (_d, r) = fixture();
        std::fs::remove_file(&r.groups[0].entries[0].path).unwrap();
        let (paths, skipped) = trash_candidates(&r, &[choice(&r)]).unwrap();
        assert!(paths.is_empty());
        assert_eq!(skipped.len(), 2);
    }
    #[test]
    fn changed_timestamp_is_skipped_even_with_same_size() {
        let (_d, r) = fixture();
        let file = std::fs::File::options()
            .write(true)
            .open(&r.groups[0].entries[1].path)
            .unwrap();
        file.set_times(std::fs::FileTimes::new().set_modified(std::time::UNIX_EPOCH))
            .unwrap();
        let (paths, skipped) = trash_candidates(&r, &[choice(&r)]).unwrap();
        assert_eq!(paths.len(), 1);
        assert_eq!(skipped[0].reason, "changed");
    }
    #[test]
    fn recorded_aliases_are_never_redundant() {
        let (_d, mut r) = fixture();
        r.groups[0].entries[1]
            .linked_paths
            .push(PathBuf::from("/alias"));
        let (paths, skipped) = trash_candidates(&r, &[choice(&r)]).unwrap();
        assert_eq!(paths.len(), 1);
        assert_eq!(skipped[0].reason, "hardlink");
    }
    #[cfg(unix)]
    #[test]
    fn newly_created_hardlink_sibling_is_never_redundant() {
        let (_d, r) = fixture();
        let a = &r.groups[0].entries[0].path;
        let b = &r.groups[0].entries[1].path;
        std::fs::remove_file(b).unwrap();
        std::fs::hard_link(a, b).unwrap();
        let (paths, skipped) = trash_candidates(&r, &[choice(&r)]).unwrap();
        assert!(!paths.contains(&b.to_string_lossy().into_owned()));
        assert_eq!(skipped[0].reason, "hardlink");
    }
    #[cfg(unix)]
    #[test]
    fn symlink_replacement_is_skipped() {
        let (_d, r) = fixture();
        let a = &r.groups[0].entries[0].path;
        let b = &r.groups[0].entries[1].path;
        std::fs::remove_file(b).unwrap();
        std::os::unix::fs::symlink(a, b).unwrap();
        let (paths, skipped) = trash_candidates(&r, &[choice(&r)]).unwrap();
        assert_eq!(paths.len(), 1);
        assert_eq!(skipped[0].reason, "changed");
    }
    #[test]
    fn backend_keep_rules_and_ties_delegate_to_core() {
        let (_d, mut r) = fixture();
        for e in &mut r.groups[0].entries {
            e.modified = Some(std::time::UNIX_EPOCH);
        }
        for rule in [
            KeepRuleDto::Oldest,
            KeepRuleDto::Newest,
            KeepRuleDto::ShortestPath,
            KeepRuleDto::InFolder,
        ] {
            let choices = suggestions(&r, rule, PathBuf::from("/unrelated"));
            assert_eq!(choices[0].choice.keep_path, choice(&r).keep_path);
            assert_eq!(choices[0].redundant_count, 2);
        }
    }
    #[test]
    fn pagination_and_membership_are_bounded() {
        let (_d, r) = fixture();
        let slot = Slot {
            result: Some(r),
            ..Default::default()
        };
        assert_eq!(dupes_page(&slot, 0, 1000).unwrap().groups.len(), 1);
        assert!(dupes_page(&slot, usize::MAX, 1000)
            .unwrap()
            .groups
            .is_empty());
        let usage = Slot {
            result: Some(UsageResult {
                kinds: Default::default(),
                exclusions: Default::default(),
                root: UsageNode {
                    path: "/chosen".into(),
                    totals: UsageTotals::default(),
                    children: vec![],
                    other: None,
                },
                skipped: vec![],
                skipped_count: 0,
                incomplete: false,
                cancelled: false,
            }),
            ..Default::default()
        };
        assert!(usage_page(&usage, Some(Path::new("/outside"))).is_err());
    }
    #[test]
    fn usage_page_carries_kinds() {
        let dir = tempfile::tempdir().unwrap();
        let sub = dir.path().join("sub");
        std::fs::create_dir(&sub).unwrap();
        std::fs::write(sub.join("a.png"), b"a").unwrap();
        std::fs::write(dir.path().join("b.ts"), b"b").unwrap();
        let result = dualfile_core::usage::measure_usage(
            dir.path(),
            &Default::default(),
            &dualfile_core::ops::JobHandle::silent(),
            &mut |_| {},
        )
        .unwrap();
        let slot = Slot {
            result: Some(result),
            ..Default::default()
        };
        for path in [None, Some(sub.as_path())] {
            let page = usage_page(&slot, path).unwrap();
            assert_eq!(
                page.kinds.iter().map(|row| row.kind).collect::<Vec<_>>(),
                ["code", "image"]
            );
            assert!(page.kinds.iter().all(|row| row.totals.files == 1));
        }
    }
}
