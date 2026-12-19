use super::{date, DateSource, Reason, SortRule};
use crate::{
    error::{from_io, Error},
    exclude::{ExclusionSet, ExclusionSettings, IgnoreFile, NameGlob, ScanRoot},
    filekind::{self, MountTable},
    names::{validate_name_for, NameProfile},
    ops::{JobHandle, NAME_SCAN_LIMITS},
    scan_fs::{self, Meta},
    vfs::{Scheme, VPath},
};
use std::{
    collections::{BTreeMap, HashSet},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant, SystemTime},
};

pub const PLAN_ROW_LIMIT: usize = 20_000;
pub const PLAN_TIME_BUDGET: Duration = Duration::from_secs(30);

pub struct SortRequest<'a> {
    pub source_dir: VPath,
    pub target_root: VPath,
    pub names: Option<Vec<String>>,
    pub rules: &'a [SortRule],
    pub exclusions: Option<&'a ExclusionSet>,
    pub exclusion_settings: Option<&'a ExclusionSettings>,
    pub mount_info: Option<&'a str>,
    pub require_writable: bool,
    pub profile: NameProfile,
    pub mounts: Option<&'a MountTable>,
    pub now: SystemTime,
}

#[derive(Debug)]
pub enum PlanError {
    Core(Error),
    ProjectFolder(String),
    TargetExcluded,
}

impl From<Error> for PlanError {
    fn from(error: Error) -> Self {
        Self::Core(error)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Truncated {
    Rows,
    Time,
}

#[derive(Clone, Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SortSkipped {
    pub folders: usize,
    pub links: usize,
    pub special: usize,
    pub hidden: usize,
    pub excluded: usize,
    pub unrepresentable: usize,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Move,
    Unassigned(Reason),
    Blocked(Reason),
}

impl SortRow {
    pub(super) fn leaf(&self) -> &str {
        self.name.rsplit('/').next().unwrap()
    }
}
pub struct SortRow {
    pub cross_drive: bool,
    pub symlink: bool,
    pub(super) snapshot: Meta,
    pub name: String,
    pub size: u64,
    pub modified: Option<SystemTime>,
    pub identity: Option<(u64, u64)>,
    pub outcome: Outcome,
    pub rule: Option<(String, String)>,
    pub target_dir: Option<String>,
    pub target_dir_exists: bool,
    pub date_text: Option<String>,
    pub preview_allowed: bool,
}

pub struct SortPlan {
    pub free_bytes: Option<u64>,
    pub(super) target_mount: Option<u64>,
    pub(super) exclusions: Option<ExclusionSet>,
    pub(super) settings: Option<ExclusionSettings>,
    pub(super) folders: BTreeMap<PathBuf, (u64, u64)>,
    pub resolved_source: VPath,
    pub resolved_target: VPath,
    pub(super) source_identity: Option<(u64, u64)>,
    pub(super) target_identity: Option<(u64, u64)>,
    pub token: u64,
    pub source_dir: VPath,
    pub target_root: VPath,
    pub profile: NameProfile,
    pub rows: Vec<SortRow>,
    pub skipped: SortSkipped,
    pub notes: Vec<String>,
    pub ignore_unverified: bool,
    pub truncated: Option<Truncated>,
    #[cfg(test)]
    pub(super) rule_checks: usize,
    #[cfg(test)]
    pub(super) target_lists: usize,
    #[cfg(test)]
    pub(super) capture_reads: usize,
}

fn check_place(path: &VPath) -> Result<(), Error> {
    if path.scheme() != Scheme::Local || path.outer().is_some() || path.path().parent().is_none() {
        return Err(Error::Unsupported("unsupportedPlace"));
    }
    Ok(())
}

pub fn plan(request: &SortRequest<'_>, job: &JobHandle) -> Result<SortPlan, PlanError> {
    let start = Instant::now();
    plan_with_limits(request, job, PLAN_ROW_LIMIT, || {
        start.elapsed() >= PLAN_TIME_BUDGET
    })
}

pub(super) fn plan_with_limits(
    request: &SortRequest<'_>,
    job: &JobHandle,
    row_limit: usize,
    expired: impl Fn() -> bool,
) -> Result<SortPlan, PlanError> {
    static TOKENS: AtomicU64 = AtomicU64::new(1);
    check_place(&request.source_dir)?;
    check_place(&request.target_root)?;
    let resolve = |root: &VPath, allow_missing: bool| -> Result<VPath, Error> {
        let path = root.path();
        let resolved = match scan_fs::root(path) {
            Err(error)
                if allow_missing
                    && error.kind() == std::io::ErrorKind::NotFound
                    && std::fs::symlink_metadata(path)
                        .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound) =>
            {
                scan_fs::root(path.parent().unwrap())
                    .map(|parent| parent.join(path.file_name().unwrap()))
            }
            result => result,
        }
        .map_err(|error| from_io("sortPlan", path, error))?;
        let root = VPath::local(resolved)?;
        check_place(&root)?;
        if request.require_writable
            && cfg!(target_os = "linux")
            && !super::run::writable_directory(root.path())
        {
            return Err(Error::Unsupported("unsupportedPlace"));
        }
        Ok(root)
    };
    let resolved_source = resolve(&request.source_dir, false)?;
    let resolved_target = if request.source_dir == request.target_root {
        resolved_source.clone()
    } else {
        resolve(&request.target_root, !request.require_writable)?
    };
    let source = resolved_source.path();
    let target = resolved_target.path();
    let source_roots = [
        ScanRoot::local(request.source_dir.path()),
        ScanRoot::local(source),
    ];
    let target_roots = [
        ScanRoot::local(request.target_root.path()),
        ScanRoot::local(target),
    ];
    let compiled = request.exclusion_settings.map(|settings| {
        let roots: Vec<_> = source_roots.iter().chain(&target_roots).cloned().collect();
        ExclusionSet::compile(settings, &roots).0
    });
    let exclusions = compiled.as_ref().or(request.exclusions);
    let access = SortRequest {
        target_root: resolved_target.clone(),
        source_dir: resolved_source.clone(),
        profile: request.mount_info.map_or(request.profile, |table| {
            crate::names::profile_for(&resolved_target, Some(table))
        }),
        names: request.names.clone(),
        ..*request
    };

    let target_mount = super::run::mount_id(target);
    let source_mount = super::run::mount_id(source);
    let cross = target_mount.is_some() && target_mount != source_mount;
    #[cfg(test)]
    let cross = cross || FORCE_COPY.get();
    let local = filekind::local_for_content(&resolved_source, request.mounts)
        && filekind::local_for_content(&resolved_target, request.mounts);
    let mut plan = SortPlan {
        free_bytes: super::transfer::available(target),
        exclusions: exclusions.cloned(),
        settings: request.exclusion_settings.cloned(),
        folders: BTreeMap::new(),
        target_mount,
        source_identity: scan_fs::metadata(source)
            .ok()
            .filter(|meta| meta.dir)
            .and_then(|meta| meta.identity),
        target_identity: scan_fs::metadata(target)
            .ok()
            .filter(|meta| meta.dir)
            .and_then(|meta| meta.identity),
        token: TOKENS.fetch_add(1, Ordering::Relaxed),
        source_dir: request.source_dir.clone(),
        target_root: request.target_root.clone(),
        resolved_source: resolved_source.clone(),
        resolved_target: resolved_target.clone(),
        profile: access.profile,
        rows: Vec::new(),
        skipped: SortSkipped::default(),
        notes: Vec::new(),
        ignore_unverified: false,
        truncated: None,
        #[cfg(test)]
        rule_checks: 0,
        #[cfg(test)]
        target_lists: 0,
        #[cfg(test)]
        capture_reads: 0,
    };
    if let Some(set) = exclusions {
        if [request.target_root.path(), target]
            .into_iter()
            .any(|path| {
                set.entry(
                    &ScanRoot::local(path.parent().unwrap()),
                    Path::new(path.file_name().unwrap()),
                    true,
                )
                .is_some()
            })
        {
            return Err(PlanError::TargetExcluded);
        }
        for (roots, path, is_source) in [
            (&source_roots, source, true),
            (&target_roots, target, false),
        ] {
            match scan_fs::children(path) {
                Err(error) if !is_source && error.kind() == std::io::ErrorKind::NotFound => {
                    continue
                }
                Err(error) => return Err(from_io("sortPlan", path, error).into()),
                Ok(children) => {
                    for child in children {
                        if job.checkpoint() || expired() {
                            plan.truncated = Some(Truncated::Time);
                            return Ok(plan);
                        }
                        let child = child.map_err(|error| from_io("sortPlan", path, error))?;
                        if let Some(hit) = roots.iter().find_map(|root| {
                            set.marker(
                                root,
                                child.file_name().and_then(|name| name.to_str()).into_iter(),
                            )
                        }) {
                            return Err(if is_source {
                                PlanError::ProjectFolder(hit.label.into())
                            } else {
                                PlanError::TargetExcluded
                            });
                        }
                    }
                }
            }
        }
    }
    let mut ignores = Vec::new();
    if let Some(set) = exclusions {
        let mut tally = set.tally();
        if tally.gitignore {
            match scan_fs::metadata(&source.join(".gitignore")) {
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Ok(meta)
                    if meta.file
                        && filekind::local_for_content(&access.source_dir, request.mounts) =>
                {
                    ignores.extend(IgnoreFile::read(source, &mut tally));
                    plan.ignore_unverified = ignores.is_empty() || tally.gitignore_truncated;
                }
                _ => plan.ignore_unverified = true,
            }
        }
    }
    if plan.ignore_unverified {
        return Ok(plan);
    }
    let mut rules = Vec::new();
    for rule in request.rules.iter().filter(|rule| rule.enabled) {
        let glob = rule
            .when
            .name_pattern
            .as_deref()
            .map(|pattern| NameGlob::new(pattern, rule.when.ignore_case))
            .transpose();
        match glob {
            Ok(glob) if rule.valid() => rules.push((rule, glob)),
            _ => plan.notes.push(rule.name.clone()),
        }
    }
    let selected = request
        .names
        .as_ref()
        .map(|names| names.iter().map(String::as_str).collect::<HashSet<_>>());
    let mut seen = 0;
    let mut destinations: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let source_device = plan.source_identity.map(|id| id.0);

    let children = scan_fs::children(source).map_err(|error| from_io("sortPlan", source, error))?;
    let mut checked = HashSet::new();
    let mut pending = vec![children];
    while let Some(children) = pending.last_mut() {
        let Some(child) = children.next() else {
            pending.pop();
            continue;
        };
        if job.checkpoint() || expired() {
            plan.truncated = Some(Truncated::Time);
            break;
        }
        let child = child.map_err(|error| from_io("sortPlan", source, error))?;
        let Some(name) = child.file_name().and_then(|name| name.to_str()) else {
            if selected.is_none() {
                plan.skipped.unrepresentable += 1;
            }
            continue;
        };
        let relative = child.strip_prefix(source).unwrap();
        let top = child.parent() == Some(source);
        if top && selected.as_ref().is_some_and(|names| !names.contains(name)) {
            continue;
        }
        seen += usize::from(top);
        if name.starts_with('.') {
            plan.skipped.hidden += 1;
            continue;
        }
        let Ok(meta) = scan_fs::metadata(&child) else {
            plan.skipped.special += 1;
            continue;
        };
        let link = !meta.file && std::fs::symlink_metadata(&child).is_ok_and(|m| m.is_symlink());
        if exclusions.is_some_and(|set| {
            source_roots
                .iter()
                .any(|root| set.entry(root, relative, meta.dir).is_some())
        }) || IgnoreFile::hit(&ignores, &child, meta.dir).is_some()
        {
            plan.skipped.excluded += 1;
            continue;
        }
        if meta.dir {
            if cross
                && local
                && selected.is_some()
                && super::run::mount_id(&child) == source_mount
                && pending.len() < 64
                && plan.folders.len() < PLAN_ROW_LIMIT
                && allowed(
                    exclusions,
                    request.source_dir.path(),
                    source,
                    relative,
                    true,
                    &mut checked,
                )
            {
                if let (Some(id), Ok(entries)) = (meta.identity, scan_fs::children(&child)) {
                    plan.folders.insert(child.clone(), id);
                    pending.push(entries);
                    continue;
                }
            }
            plan.skipped.folders += 1;
            continue;
        }
        if link && !cross {
            plan.skipped.links += 1;
            continue;
        }
        if !meta.file && !cross {
            plan.skipped.special += 1;
            continue;
        }
        if !top
            && !allowed(
                exclusions,
                request.source_dir.path(),
                source,
                relative,
                false,
                &mut checked,
            )
        {
            plan.skipped.excluded += 1;
            continue;
        }
        let mut row = evaluate(
            &access,
            &rules,
            &child,
            name,
            &meta,
            #[cfg(test)]
            &mut plan.rule_checks,
            #[cfg(test)]
            &mut plan.capture_reads,
        );
        row.cross_drive = cross;
        row.symlink = link;
        row.preview_allowed &= meta.file;
        if !top {
            row.name = relative.to_str().unwrap().into();
            if let Some(dir) = &mut row.target_dir {
                dir.push('/');
                dir.push_str(relative.parent().unwrap().to_str().unwrap());
            }
        }
        if (!meta.file && !link)
            || meta.links != 1
            || (cross
                && std::fs::symlink_metadata(&child).is_ok_and(|m| {
                    use std::os::unix::fs::MetadataExt;
                    m.mode() & 0o6000 != 0 || m.uid() != rustix::process::geteuid().as_raw()
                }))
        {
            row.outcome = Outcome::Blocked(Reason::ProtectedObject)
        }
        if row.outcome == Outcome::Move && cross && !local {
            row.outcome = Outcome::Blocked(Reason::DifferentDrive)
        }
        if row.outcome == Outcome::Move && validate_name_for(name, access.profile).is_err() {
            row.outcome = Outcome::Blocked(Reason::TargetNameInvalid);
        }
        if row.outcome == Outcome::Move && source_mount.is_none() {
            row.outcome = Outcome::Blocked(Reason::TargetUnverified);
        }
        if row.outcome == Outcome::Move {
            if super::run::entry_mount_id(&child) != source_mount {
                row.outcome = Outcome::Blocked(Reason::DifferentDrive);
            } else if let Some(relative) = &row.target_dir {
                destinations
                    .entry(relative.clone())
                    .or_default()
                    .push(plan.rows.len());
            }
        }
        plan.rows.push(row);
        if plan.rows.len() == row_limit {
            plan.truncated = Some(Truncated::Rows);
            break;
        }
    }
    if plan.truncated.is_none() {
        plan.skipped.special += selected
            .as_ref()
            .map_or(0, |names| names.len().saturating_sub(seen));
    }
    for (relative, indices) in destinations {
        let directory = target.join(&relative);
        let keys = indices
            .iter()
            .map(|&index| name_key(plan.rows[index].leaf(), plan.profile))
            .collect();
        let facts = target_facts(
            &directory,
            plan.target_identity.map(|id| id.0).or(source_device),
            target_mount.or(source_mount),
            access.profile,
            &keys,
            &expired,
            #[cfg(test)]
            &mut plan.target_lists,
        );
        if expired() {
            plan.truncated = Some(Truncated::Time);
        }
        let same_folder = !expired()
            && scan_fs::metadata(&directory).is_ok_and(|meta| {
                meta.dir && meta.identity.is_some() && meta.identity == plan.source_identity
            });
        for index in indices {
            let row = &mut plan.rows[index];
            row.target_dir_exists = facts.as_ref().is_ok_and(Option::is_some);
            if same_folder {
                row.outcome = Outcome::Unassigned(Reason::AlreadyInPlace);
                row.target_dir = None;
                continue;
            }
            if cross
                && !allowed(
                    exclusions,
                    request.target_root.path(),
                    target,
                    &Path::new(&relative).join(row.leaf()),
                    false,
                    &mut checked,
                )
            {
                row.outcome = Outcome::Blocked(Reason::Excluded);
                continue;
            }
            let reason = match &facts {
                Err(reason) => Some(*reason),
                Ok(Some(names)) if names.contains(&name_key(row.leaf(), access.profile)) => {
                    Some(Reason::TargetExists)
                }
                Ok(Some(_)) => match scan_fs::metadata(&directory.join(row.leaf())) {
                    Ok(_) => Some(Reason::TargetExists),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
                    Err(_) => Some(Reason::TargetUnverified),
                },
                Ok(None) => None,
            };
            if let Some(reason) = reason {
                row.outcome = Outcome::Blocked(reason);
            }
        }
    }
    plan.rows.sort_unstable_by(|a, b| a.name.cmp(&b.name));
    let mut reserved = HashSet::new();
    for row in &mut plan.rows {
        if row.outcome == Outcome::Move {
            let directory = name_key(row.target_dir.as_deref().unwrap(), plan.profile);
            if !reserved.insert((directory, name_key(row.leaf(), plan.profile))) {
                row.outcome = Outcome::Blocked(Reason::DuplicateTarget);
            }
        }
    }
    Ok(plan)
}

pub(super) fn name_key(name: &str, profile: NameProfile) -> String {
    match profile {
        NameProfile::Standard => name.into(),
        NameProfile::Compatible => name.to_lowercase(),
    }
}

fn target_facts(
    directory: &Path,
    source_device: Option<u64>,
    source_mount: Option<u64>,
    profile: NameProfile,
    keys: &HashSet<String>,
    expired: &impl Fn() -> bool,
    #[cfg(test)] lists: &mut usize,
) -> Result<Option<HashSet<String>>, Reason> {
    if expired() {
        return Err(Reason::TargetUnverified);
    }
    let mut exists = true;
    let mut parent = PathBuf::new();
    for part in directory.components() {
        parent.push(part);
        match scan_fs::metadata(&parent) {
            Ok(meta) if meta.dir => {
                if parent == directory
                    && (meta.identity.map(|id| id.0) != source_device
                        || super::run::mount_id(&parent) != source_mount)
                {
                    return Err(Reason::DifferentDrive);
                }
            }
            Ok(_) if std::fs::symlink_metadata(&parent).is_ok_and(|meta| meta.is_symlink()) => {
                return Err(Reason::TargetSymlink);
            }
            Ok(_) => return Err(Reason::TargetNotFolder),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let nearest = parent
                    .parent()
                    .and_then(|path| scan_fs::metadata(path).ok());
                if nearest.and_then(|meta| meta.identity.map(|id| id.0)) != source_device
                    || parent.parent().and_then(super::run::mount_id) != source_mount
                {
                    return Err(Reason::DifferentDrive);
                }
                exists = false;
                break;
            }
            Err(_) => return Err(Reason::TargetUnverified),
        }
    }
    if !exists {
        return Ok(None);
    }
    let mut names = HashSet::new();
    if profile == NameProfile::Compatible {
        #[cfg(test)]
        {
            *lists += 1;
        }
        for (index, child) in scan_fs::children(directory)
            .map_err(|_| Reason::TargetUnverified)?
            .enumerate()
        {
            if expired() || index >= NAME_SCAN_LIMITS.0 {
                return Err(Reason::TargetUnverified);
            }
            let child = child.map_err(|_| Reason::TargetUnverified)?;
            let name = child
                .file_name()
                .and_then(|name| name.to_str())
                .ok_or(Reason::TargetUnverified)?;
            let key = name_key(name, profile);
            if keys.contains(&key) {
                names.insert(key);
            }
        }
    }
    Ok(Some(names))
}

fn evaluate(
    request: &SortRequest<'_>,
    rules: &[(&SortRule, Option<NameGlob>)],
    path: &Path,
    name: &str,
    meta: &Meta,
    #[cfg(test)] checks: &mut usize,
    #[cfg(test)] reads: &mut usize,
) -> SortRow {
    let mut row = SortRow {
        cross_drive: false,
        symlink: false,
        snapshot: meta.clone(),
        name: name.into(),
        size: meta.len,
        modified: meta.modified,
        identity: meta.identity,
        outcome: Outcome::Unassigned(Reason::NoRule),
        rule: None,
        target_dir: None,
        target_dir_exists: false,
        date_text: None,
        preview_allowed: VPath::local(path)
            .is_ok_and(|path| filekind::local_for_content(&path, request.mounts)),
    };
    let extension = path
        .extension()
        .and_then(|ext| ext.to_str())
        .filter(|ext| !ext.is_empty())
        .map(str::to_lowercase);
    let mut modified = None;
    for (rule, glob) in rules {
        #[cfg(test)]
        {
            *checks += 1;
        }
        let when = &rule.when;
        if (!when.extensions.is_empty()
            && extension.as_ref().is_none_or(|ext| {
                !when
                    .extensions
                    .iter()
                    .any(|candidate| candidate.to_lowercase() == *ext)
            }))
            || glob.as_ref().is_some_and(|glob| !glob.matches(name))
            || when.size_min.is_some_and(|min| meta.len < min)
            || when.size_max.is_some_and(|max| meta.len > max)
        {
            continue;
        }
        if !when.kinds.is_empty() {
            let kind_matches = filekind::kind_by_extension(name)
                .is_some_and(|kind| when.kinds.iter().any(|id| id == kind.id()));
            if !kind_matches {
                continue;
            }
        }
        if when.date_from.is_some() || when.date_to.is_some() {
            let value = modified.get_or_insert_with(|| date::modified(meta.modified));
            let Some(value) = value.as_ref() else {
                row.outcome = Outcome::Unassigned(Reason::ModifiedMissing);
                row.rule = Some((rule.id.clone(), rule.name.clone()));
                return row;
            };
            if when.date_from.as_ref().is_some_and(|from| value < from)
                || when.date_to.as_ref().is_some_and(|to| value > to)
            {
                continue;
            }
        }
        if !when.kinds.is_empty() && filekind::is_ambiguous(name) {
            row.outcome = Outcome::Unassigned(Reason::TypeAmbiguous);
            continue;
        }
        row.rule = Some((rule.id.clone(), rule.name.clone()));
        let target = resolve_target(
            request,
            rule,
            path,
            meta,
            extension.as_deref(),
            &mut row.date_text,
            #[cfg(test)]
            reads,
        );
        row.outcome = match target {
            Ok(target) if request.target_root.path().join(&target) == request.source_dir.path() => {
                Outcome::Unassigned(Reason::AlreadyInPlace)
            }
            Ok(target) => {
                row.target_dir = Some(target);
                if cfg!(target_os = "linux") && row.identity.is_some() {
                    Outcome::Move
                } else {
                    Outcome::Blocked(Reason::UnsupportedPlace)
                }
            }
            Err(reason) => Outcome::Unassigned(reason),
        };
        break;
    }
    row
}

fn resolve_target(
    request: &SortRequest<'_>,
    rule: &SortRule,
    path: &Path,
    meta: &Meta,
    extension: Option<&str>,
    date_text: &mut Option<String>,
    #[cfg(test)] reads: &mut usize,
) -> Result<String, Reason> {
    let mut target = rule.target.clone();
    if ["{YYYY}", "{MM}", "{DD}"]
        .iter()
        .any(|part| target.contains(part))
    {
        let value = match rule.date {
            DateSource::Modified => date::modified(meta.modified).ok_or(Reason::ModifiedMissing)?,
            DateSource::Exif => {
                let location = VPath::local(path).map_err(|_| Reason::DateUnreadable)?;
                if !meta.file
                    || meta.len > 64 << 20
                    || !filekind::local_for_content(&location, request.mounts)
                {
                    return Err(Reason::DateUnreadable);
                }
                let file = scan_fs::open_file(path).map_err(|_| Reason::DateUnreadable)?;
                let current = Meta::from_std(file.metadata().map_err(|_| Reason::DateUnreadable)?);
                if current.identity != meta.identity
                    || current.len != meta.len
                    || current.modified != meta.modified
                {
                    return Err(Reason::DateUnreadable);
                }
                #[cfg(test)]
                {
                    *reads += 1;
                }
                date::capture(crate::mediatags::read_capture_date(&file), request.now)?
            }
        };
        target = target
            .replace("{YYYY}", &value[..4])
            .replace("{MM}", &value[5..7])
            .replace("{DD}", &value[8..]);
        *date_text = Some(value);
    }
    if target.contains("{ext}") {
        target = target.replace("{ext}", extension.ok_or(Reason::ExtMissing)?);
    }
    if target
        .split('/')
        .any(|part| validate_name_for(part, request.profile).is_err())
    {
        return Err(Reason::TemplateInvalid);
    }
    Ok(target)
}

// Re-evaluate ancestor rules and project markers, including existing rule-created
// destination folders. Any unreadable ignore file makes the path ineligible.
fn allowed(
    set: Option<&ExclusionSet>,
    logical: &Path,
    root: &Path,
    relative: &Path,
    is_folder: bool,
    checked: &mut HashSet<PathBuf>,
) -> bool {
    let Some(set) = set else { return true };
    let mut tally = set.tally();
    let mut ignores = Vec::new();
    let mut prefix = PathBuf::new();
    for component in relative
        .components()
        .map(Some)
        .chain(is_folder.then_some(None))
    {
        let dir = root.join(&prefix);
        let aliases = [
            ScanRoot::local(&logical.join(&prefix)),
            ScanRoot::local(&dir),
        ];
        if !checked.contains(&dir) {
            match scan_fs::children(&dir) {
                Ok(children) => {
                    for child in children {
                        let Ok(child) = child else { return false };
                        if aliases.iter().any(|base| {
                            set.marker(base, child.file_name().and_then(|n| n.to_str()).into_iter())
                                .is_some()
                        }) {
                            return false;
                        }
                    }
                    checked.insert(dir.clone());
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                Err(_) => return false,
            }
        }
        if tally.gitignore {
            match scan_fs::metadata(&dir.join(".gitignore")) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                Ok(m) if m.file => {
                    let Some(ignore) = IgnoreFile::read(&dir, &mut tally) else {
                        return false;
                    };
                    if tally.gitignore_truncated {
                        return false;
                    }
                    ignores.push(ignore);
                }
                _ => return false,
            }
        }
        let Some(component) = component else { break };
        prefix.push(component);
        let folder = is_folder || prefix != relative;
        if [logical, root]
            .iter()
            .any(|base| set.entry(&ScanRoot::local(base), &prefix, folder).is_some())
            || IgnoreFile::hit(&ignores, &root.join(&prefix), folder).is_some()
        {
            return false;
        }
    }
    true
}

#[cfg(test)]
thread_local! {pub(super) static FORCE_COPY:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};}

impl SortPlan {
    pub fn exclusions_unchanged(&self, current: &ExclusionSettings) -> bool {
        self.settings.as_ref().is_none_or(|saved| saved == current)
    }
}

type ReviewedRoot = (VPath, VPath, Option<(u64, u64)>);

/// Shared by a batch and its undo items. Both directions must stay on the
/// reviewed roots, even if a removable drive disappears between operations.
pub(crate) struct Review {
    roots: [ReviewedRoot; 2],
    set: Option<ExclusionSet>,
    pub(crate) settings: Option<ExclusionSettings>,
}
impl Review {
    pub(crate) fn space_for_undo(&self, required: u64) -> bool {
        let root = &self.roots[0].1;
        super::transfer::available(root.path()).is_some_and(|free| free >= required)
    }
    pub(super) fn capture(plan: &SortPlan) -> Self {
        Self {
            roots: [
                (
                    plan.source_dir.clone(),
                    plan.resolved_source.clone(),
                    plan.source_identity,
                ),
                (
                    plan.target_root.clone(),
                    plan.resolved_target.clone(),
                    plan.target_identity,
                ),
            ],
            set: plan.exclusions.clone(),
            settings: plan.settings.clone(),
        }
    }
    pub(crate) fn permits(&self, original: &VPath, target: &VPath) -> bool {
        let Some(mounts) = MountTable::current() else {
            return false;
        };
        self.roots
            .iter()
            .zip([original, target])
            .all(|((logical, root, id), entry)| {
                let Ok(relative) = entry.path().strip_prefix(root.path()) else {
                    return false;
                };
                filekind::local_for_content(entry, Some(&mounts))
                    && id.is_some()
                    && scan_fs::metadata(root.path()).is_ok_and(|m| m.dir && m.identity == *id)
                    && allowed(
                        self.set.as_ref(),
                        logical.path(),
                        root.path(),
                        relative,
                        false,
                        &mut HashSet::new(),
                    )
            })
    }
}
