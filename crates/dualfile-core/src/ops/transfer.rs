//! Metadata-only previews. Only the server retains the observations used for execution.
use super::*;
use crate::exclude::{ExclusionSet, ExclusionSettings, ExclusionTally, IgnoreFile, ScanRoot};
use std::os::unix::fs::MetadataExt;
use std::path::Path;

pub const LIMIT: usize = 20_000;

pub(super) type Touched = std::collections::HashSet<(u64, u64)>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Stamp {
    kind: EntryKind,
    size: u64,
    modified: Option<std::time::SystemTime>,
    link: Option<String>,
    local: Option<(u64, u64, i64, i64)>,
    /// `Vfs::revision` of the target of a replace, where the server names one.
    revision: Option<String>,
}

fn metadata(path: &Path) -> Result<std::fs::Metadata> {
    std::fs::symlink_metadata(path)
        .map_err(|e| crate::error::from_io("Datei-Information lesen", path, e))
}

fn local_id(path: &VPath) -> Result<(u64, u64, i64, i64)> {
    let m = metadata(path.path())?;
    Ok((m.dev(), m.ino(), m.ctime(), m.ctime_nsec()))
}

impl Stamp {
    fn from_entry(path: &VPath, entry: &Entry) -> Result<Self> {
        let mut host = path;
        while let Some(outer) = host.outer() {
            host = outer;
        }
        let local = if host.scheme() == Scheme::Local {
            Some(local_id(host)?)
        } else {
            None
        };
        Ok(Self {
            kind: entry.kind,
            size: entry.size,
            modified: entry.modified,
            link: entry.link_target.clone(),
            local,
            revision: None,
        })
    }

    pub(super) fn inode(&self) -> Option<(u64, u64)> {
        self.local.map(|(dev, ino, ..)| (dev, ino))
    }

    // Only successful operations in this job can account for a new ctime.
    pub(super) fn matches(&self, vfs: &dyn Vfs, path: &VPath, touched: &Touched) -> bool {
        self.same(stamp(vfs, path), touched)
    }

    /// `matches` for the file a reviewed replace may take away.
    fn is_target(&self, vfs: &dyn Vfs, path: &VPath, touched: &Touched) -> bool {
        self.same(target_stamp(vfs, path), touched)
    }

    /// `Exists` unless the file of the plan still lies at `path`.
    pub(super) fn unchanged_target(&self, vfs: &dyn Vfs, path: &VPath) -> Result<()> {
        if self.is_target(vfs, path, &Touched::new()) {
            Ok(())
        } else {
            Err(Error::Exists(path.path().to_path_buf()))
        }
    }

    pub(super) fn revision(&self) -> Option<&str> {
        self.revision.as_deref()
    }

    fn same(&self, now: Option<Self>, touched: &Touched) -> bool {
        let Some(mut now) = now else {
            return false;
        };
        if let Some(inode) = self.inode() {
            if touched.contains(&inode) && now.inode() == Some(inode) {
                now.local = self.local;
            }
        }
        now == *self
    }

    fn identity(&self, path: &VPath) -> String {
        let data = format!(
            "{path:?}/{:?}/{}/{:?}/{:?}/{:?}",
            self.kind, self.size, self.modified, self.local, self.link
        );
        Sha256::digest(data)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }
}

/// Opaque to the UI. An unreadable identity can never pass the transfer check.
pub fn search_identity(path: &VPath, entry: &Entry) -> String {
    Stamp::from_entry(path, entry).map_or_else(|_| String::new(), |s| s.identity(path))
}

pub fn matches_search(vfs: &dyn Vfs, path: &VPath, expected: &str) -> bool {
    search_stamp(vfs, path, expected).is_some()
}

pub(super) fn search_stamp(vfs: &dyn Vfs, path: &VPath, expected: &str) -> Option<Stamp> {
    stamp(vfs, path).filter(|s| s.identity(path) == expected)
}

fn stamp(vfs: &dyn Vfs, path: &VPath) -> Option<Stamp> {
    read_stamp(vfs, path).ok()
}

fn read_stamp(vfs: &dyn Vfs, path: &VPath) -> Result<Stamp> {
    let entry = vfs.stat(path)?;
    if let Some(message) = entry.error {
        return Err(crate::error::from_io(
            "Datei-Information lesen",
            path.path(),
            std::io::Error::other(message),
        ));
    }
    Stamp::from_entry(path, &entry)
}

/// What a reviewed replace may take away: read past every cache, with the revision where the
/// server names one, and locally a regular file. `None`: nothing to recognise again later.
fn target_stamp(vfs: &dyn Vfs, path: &VPath) -> Option<Stamp> {
    let entry = vfs.stat_fresh(path).ok().filter(|e| e.error.is_none())?;
    // Locally a pipe, a socket and a device are listed as files too.
    if path.scheme() == Scheme::Local && !metadata(path.path()).ok()?.is_file() {
        return None;
    }
    let mut stamp = Stamp::from_entry(path, &entry).ok()?;
    // An error: the server has revisions but vouches for none here, so nothing is replaced.
    stamp.revision = vfs.revision(path).ok()?;
    Some(stamp)
}

fn marked(vfs: &dyn Vfs, dir: &VPath, set: &ExclusionSet, root: &ScanRoot) -> bool {
    set.literal_marker(root, |name| {
        dir.join(name).is_ok_and(|path| vfs.stat(&path).is_ok())
    })
}

#[derive(Clone, serde::Serialize)]
pub struct Row {
    #[serde(skip)]
    pub source: VPath,
    #[serde(skip)]
    original: Option<Stamp>,
    #[serde(skip)]
    protected: bool,
    #[serde(skip)]
    observed: Option<&'static str>,
    /// What lay at the target when it was checked; only that file may be replaced.
    #[serde(skip)]
    target: Option<Stamp>,
    /// Chosen in the plan dialog: replace the file at the target.
    #[serde(skip)]
    replace: bool,
    pub replaceable: bool,
    pub name: String,
    pub size: Option<u64>,
    pub kind: &'static str,
    pub conflict: Option<&'static str>,
    /// False only if this row is certain to be renamed in place.
    #[serde(rename = "needsSpace")]
    pub needs_space: bool,
}

struct Replace;
impl ConflictResolver for Replace {
    fn resolve(&self, _: &Conflict) -> Resolution {
        Resolution::Overwrite
    }
}

#[cfg(test)]
thread_local! {static SPACE: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };}
fn free_space(vfs: &dyn Vfs, path: &VPath) -> Option<u64> {
    #[cfg(test)]
    if let Some(bytes) = SPACE.get() {
        return Some(bytes);
    }
    vfs.space_free(path).map(|s| s.available)
}

/// Search never follows directory links. Reject substituted ancestors even if
/// the leaf is a hard link to the original file.
pub fn below(root: &VPath, source: &VPath) -> bool {
    checked_below(root, source).unwrap_or(false)
}

fn checked_below(root: &VPath, source: &VPath) -> Result<bool> {
    let Ok(rel) = source.path().strip_prefix(root.path()) else {
        return Ok(false);
    };
    if root.scheme() == Scheme::Local {
        for parent in rel
            .ancestors()
            .skip(1)
            .filter(|p| !p.as_os_str().is_empty())
        {
            if !metadata(&root.path().join(parent))?.is_dir() {
                return Ok(false);
            }
        }
    }
    Ok(!rel.as_os_str().is_empty())
}

/// Only a confirmed change may discard a remaining cut item. Propagate read errors for retry.
pub fn validate_search(
    vfs: &dyn Vfs,
    root: &VPath,
    host: &VPath,
    path: &VPath,
    expected: &str,
) -> Result<()> {
    let matches = checked_below(root, host)
        .and_then(|below| Ok(below && read_stamp(vfs, path)?.identity(path) == expected));
    match matches {
        Ok(true) => Ok(()),
        Ok(false) | Err(Error::NotFound(_) | Error::NotADirectory(_)) => {
            Err(Error::ChangedSincePlan(path.path().into()))
        }
        Err(error) => Err(error),
    }
}

/// External targets have no destination rules. Check the complete selection before
/// handing any URI to GTK, including descendants an external client could move.
pub fn check_drag(
    sv: &dyn Vfs,
    root: &VPath,
    paths: &[VPath],
    scope: &ScanRoot,
    settings: &ExclusionSettings,
) -> Result<()> {
    let set = ExclusionSet::compile(settings, std::slice::from_ref(scope)).0;
    let mut cache = Ancestors::new(&set);
    let job = JobHandle::silent();
    for path in paths {
        let dir = sv.stat(path)?.kind == EntryKind::Dir;
        let mut blocked =
            |p: &VPath, d| search_blocked(root, p, d, scope, sv, &set, settings, &job, &mut cache);
        if blocked(path, dir)? {
            return Err(Error::Unsupported("excluded"));
        }
        if dir {
            let scan = scan_names_inner(
                sv,
                std::slice::from_ref(path),
                NameProfile::Standard,
                NAME_SCAN_LIMITS,
                &job,
                false,
            );
            if scan.rejected(&job) {
                return Err(Error::IncompletePlan);
            }
            for (folder, children) in scan.dirs {
                for child in children {
                    if blocked(
                        &folder.join(&child.name)?,
                        child.kind == Some(EntryKind::Dir),
                    )? {
                        return Err(Error::Unsupported("excluded"));
                    }
                }
            }
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn search_blocked(
    root: &VPath,
    source: &VPath,
    is_dir: bool,
    scope: &ScanRoot,
    sv: &dyn Vfs,
    set: &ExclusionSet,
    settings: &ExclusionSettings,
    job: &JobHandle,
    cache: &mut Ancestors,
) -> Result<bool> {
    if !below(root, source) {
        return Err(Error::IncompletePlan);
    }
    let base = root.path();
    let mut dir = root.clone();
    let mut files = Vec::new();
    let mut parts = source.path().strip_prefix(base).unwrap().iter().peekable();
    loop {
        let rel = dir.path().strip_prefix(base).unwrap();
        let blocked = cache.blocked.entry(dir.clone()).or_insert_with(|| {
            let name = if rel.as_os_str().is_empty() {
                base.file_name().map(Path::new).unwrap_or(rel)
            } else {
                rel
            };
            if set.entry(scope, name, true).is_some() {
                return Some(true);
            }
            sv.list_for_name_check(&dir, NAME_SCAN_LIMITS.0, job)
                .ok()
                .map(|entries| {
                    set.marker(&scope.join(rel), entries.iter().map(|e| e.name.as_str()))
                        .is_some()
                })
        });
        if blocked.ok_or(Error::IncompletePlan)? {
            return Ok(true);
        }
        if settings.use_gitignore && !cache.append_ignore(dir.path(), &mut files) {
            return Err(Error::IncompletePlan);
        }
        let Some(name) = parts.next() else {
            return Ok(false);
        };
        let Some(child) = name.to_str().and_then(|n| dir.join(n).ok()) else {
            return Err(Error::IncompletePlan);
        };
        let folder = parts.peek().is_some() || is_dir;
        if set.entry(scope, &rel.join(name), folder).is_some()
            || IgnoreFile::matching(files.iter().map(AsRef::as_ref), child.path(), folder).is_some()
        {
            return Ok(true);
        }
        if !folder {
            return Ok(false);
        }
        dir = child;
    }
}

struct Ancestors {
    blocked: HashMap<VPath, Option<bool>>,
    files: HashMap<std::path::PathBuf, Option<Arc<IgnoreFile>>>,
    tally: ExclusionTally,
}
impl Ancestors {
    // Cache missing files too. An unreadable rule file must never count as empty.
    fn append_ignore(&mut self, dir: &Path, files: &mut Vec<Arc<IgnoreFile>>) -> bool {
        if !self.files.contains_key(dir) {
            let file = match std::fs::symlink_metadata(dir.join(".gitignore")) {
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => None,
                Ok(meta) if meta.is_file() => {
                    let Some(file) = IgnoreFile::read(dir, &mut self.tally) else {
                        return false;
                    };
                    Some(Arc::new(file))
                }
                _ => return false,
            };
            self.files.insert(dir.into(), file);
        }
        if let Some(Some(file)) = self.files.get(dir) {
            files.push(file.clone());
        }
        !self.tally.gitignore_truncated
    }

    fn new(set: &ExclusionSet) -> Self {
        Self {
            blocked: HashMap::new(),
            files: HashMap::new(),
            tally: set.tally(),
        }
    }
}

pub struct Plan {
    pub rows: Vec<Row>,
    pub destination: VPath,
    pub moving: bool,
    /// Fixed with the preview: a later settings change must not turn renames into copies.
    pub verify: VerifyMode,
    pub available: Option<u64>,
    parent: Option<Stamp>,
    search_root: Option<VPath>,
    profile: NameProfile,
    roots: [ScanRoot; 2],
}

impl Plan {
    // Search plans are bound to their root and identities before being issued.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        sv: &dyn Vfs,
        dv: &dyn Vfs,
        sources: &[VPath],
        destination: VPath,
        moving: bool,
        verify: VerifyMode,
        profile: NameProfile,
        rules: (&ExclusionSettings, [ScanRoot; 2]),
    ) -> Self {
        let (settings, roots) = rules;
        let mut plan = Self {
            rows: Vec::new(),
            search_root: None,
            parent: stamp(dv, &destination),
            available: free_space(dv, &destination),
            destination,
            moving,
            verify,
            profile,
            roots,
        };
        let renames = moving && verify == VerifyMode::Off && sv.is_local() && dv.is_local();
        let mounts = renames.then(|| {
            // Links above the entries are legitimate; the mount lookup itself follows none.
            let target = std::fs::canonicalize(plan.destination.path()).ok()?;
            crate::sort::mount_id(&target)
        });
        let mounts = mounts.flatten();
        let set = ExclusionSet::compile(settings, &plan.roots).0;
        let protected =
            sources
                .first()
                .and_then(VPath::parent)
                .is_some_and(|parent| {
                    parent.path().file_name().is_some_and(|name| {
                        set.entry(&plan.roots[0], Path::new(name), true).is_some()
                    }) || marked(sv, &parent, &set, &plan.roots[0])
                })
                || marked(dv, &plan.destination, &set, &plan.roots[1]);
        for source in sources.iter().take(LIMIT) {
            let original = stamp(sv, source);
            let name = source
                .path()
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let kind = match original.as_ref().map(|s| s.kind) {
                Some(EntryKind::Dir) => "dir",
                Some(EntryKind::Symlink) => "symlink",
                _ => "file",
            };
            let size = original
                .as_ref()
                .filter(|s| s.kind != EntryKind::Dir)
                .map(|s| s.size);
            let same_drive = kind != "dir"
                && mounts.as_ref().is_some_and(|mount| {
                    let device = |s: &Option<Stamp>| s.as_ref()?.local.map(|l| l.0);
                    device(&original).is_some()
                        && device(&original) == device(&plan.parent)
                        && source
                            .parent()
                            .and_then(|p| std::fs::canonicalize(p.path()).ok())
                            .and_then(|parent| crate::sort::entry_mount_id(&parent.join(&name)))
                            == Some(*mount)
                });
            let mut row = Row {
                needs_space: !same_drive,
                source: source.clone(),
                protected: protected
                    || (kind == "dir"
                        && marked(sv, source, &set, &plan.roots[0].join(Path::new(&name)))),
                original,
                name,
                size,
                kind,
                observed: None,
                target: None,
                replace: false,
                replaceable: false,
                conflict: None,
            };
            plan.observe(&mut row, dv, &set);
            plan.rows.push(row);
        }
        plan.summarize();
        plan
    }

    pub fn bind_search(
        &mut self,
        root: VPath,
        expected: &[String],
        sv: &dyn Vfs,
        dv: &dyn Vfs,
        settings: &ExclusionSettings,
    ) -> bool {
        if self.rows.len() != expected.len()
            || self.rows.iter().zip(expected).any(|(row, id)| {
                row.original
                    .as_ref()
                    .is_none_or(|s| s.identity(&row.source) != *id)
            })
        {
            return false;
        }
        // Server clipboard selections come from one ordinary folder. Keep the
        // normal parent exclusion checks, with the original stamps bound above.
        if root.scheme().is_remote() {
            return self
                .rows
                .iter()
                .all(|row| row.source.parent().as_ref() == Some(&root));
        }
        if root.scheme() != Scheme::Local
            || self
                .rows
                .iter()
                .any(|row| row.source.scheme() != Scheme::Local || !below(&root, &row.source))
        {
            return false;
        }
        self.search_root = Some(root);
        let set = ExclusionSet::compile(settings, &self.roots).0;
        let mut cache = Ancestors::new(&set);
        let job = JobHandle::silent();
        let target_blocked = marked(dv, &self.destination, &set, &self.roots[1]);
        for i in 0..self.rows.len() {
            let row = &self.rows[i];
            let protected =
                target_blocked || self.search_excluded(row, sv, &set, settings, &job, &mut cache);
            self.rows[i].protected = protected;
            let mut row = self.rows[i].clone();
            self.observe(&mut row, dv, &set);
            self.rows[i] = row;
        }
        self.summarize();
        true
    }

    fn search_excluded(
        &self,
        row: &Row,
        sv: &dyn Vfs,
        set: &ExclusionSet,
        settings: &ExclusionSettings,
        job: &JobHandle,
        cache: &mut Ancestors,
    ) -> bool {
        let Some(root) = &self.search_root else {
            return false;
        };
        search_blocked(
            root,
            &row.source,
            row.kind == "dir",
            &self.roots[0],
            sv,
            set,
            settings,
            job,
            cache,
        )
        .unwrap_or(true)
    }

    pub fn edit(
        &mut self,
        index: usize,
        name: String,
        dv: &dyn Vfs,
        settings: &ExclusionSettings,
    ) -> bool {
        let Some(row) = self.rows.get_mut(index) else {
            return false;
        };
        if row.name == name {
            return true;
        }
        row.name = name;
        let set = ExclusionSet::compile(settings, &self.roots).0;
        let mut row = self.rows[index].clone();
        self.observe(&mut row, dv, &set);
        self.rows[index] = row;
        self.summarize();
        true
    }

    fn observe(&self, row: &mut Row, dv: &dyn Vfs, set: &ExclusionSet) {
        row.observed = self.check(row, dv, set);
        row.target = None;
        // Renaming onto a neighbour is no copy the core can make.
        if row.observed == Some("targetExists") && !self.same_parent(&row.source) {
            row.target = self
                .destination
                .join(&row.name)
                .ok()
                .and_then(|path| target_stamp(dv, &path));
        }
    }

    fn summarize(&mut self) {
        let names = self.rows.iter().map(|r| r.name.clone()).collect::<Vec<_>>();
        for (row, issue) in self.rows.iter_mut().zip(check_batch(&names, self.profile)) {
            row.conflict = row.observed.or(issue.map(|_| "duplicateTarget"));
            // The selection decides about the sum; a row is blocked only if it can never fit.
            if row.conflict.is_none()
                && row.needs_space
                && self
                    .available
                    .zip(row.size)
                    .is_some_and(|(free, size)| size > free)
            {
                row.conflict = Some("noSpace");
            }
            row.replaceable = row.conflict == Some("targetExists")
                && issue.is_none()
                && row.kind == "file"
                && row
                    .target
                    .as_ref()
                    .is_some_and(|t| t.kind == EntryKind::File);
        }
    }

    /// Whether everything still selected fits. Folder sizes are unknown before the copy.
    pub fn fits(&self, dv: &dyn Vfs) -> bool {
        let required = self
            .rows
            .iter()
            .filter(|row| row.needs_space)
            .fold(0u64, |sum, row| sum.saturating_add(row.size.unwrap_or(0)));
        free_space(dv, &self.destination).is_none_or(|free| required <= free)
    }

    fn same_parent(&self, source: &VPath) -> bool {
        source.parent().is_some_and(|p| {
            p == self.destination
                || (p.scheme() == Scheme::Local
                    && self.destination.scheme() == Scheme::Local
                    && identity(p.path())
                        .is_some_and(|id| Some(id) == identity(self.destination.path())))
        })
    }

    fn check(&self, row: &Row, dv: &dyn Vfs, set: &ExclusionSet) -> Option<&'static str> {
        let Some(original) = &row.original else {
            return Some("sourceGone");
        };
        if row.protected {
            return Some("excluded");
        }
        if name_issue(&row.name, self.profile).is_some() {
            return Some("nameInvalid");
        }
        let Ok(target) = self.destination.join(&row.name) else {
            return Some("nameInvalid");
        };
        if self
            .parent
            .as_ref()
            .is_none_or(|p| p.kind != EntryKind::Dir)
        {
            return Some("targetNotFolder");
        }
        let src = &row.source;
        let dir = original.kind == EntryKind::Dir;
        let same_parent = self.same_parent(src);
        if same_parent && src.path().file_name() == target.path().file_name() {
            return Some("samePath");
        }
        if dir && !same_parent && source_destination_error(src, &self.destination).is_some() {
            return Some("insideSource");
        }
        if self.search_root.is_none()
            && set
                .entry(&self.roots[0], Path::new(src.path().file_name()?), dir)
                .is_some()
            || set
                .entry(&self.roots[1], Path::new(&row.name), dir)
                .is_some()
            || self
                .destination
                .path()
                .file_name()
                .is_some_and(|name| set.entry(&self.roots[1], Path::new(name), true).is_some())
        {
            return Some("excluded");
        }
        match dv.stat(&target) {
            Ok(_) => Some("targetExists"),
            Err(Error::NotFound(_)) => None,
            Err(_) => Some("targetUnverified"),
        }
    }

    /// Lets these rows replace the file that is already there. Call before `select`.
    pub fn overwrite(&mut self, indices: &[usize]) -> bool {
        if indices
            .iter()
            .any(|&i| !self.rows.get(i).is_some_and(|r| r.replaceable))
        {
            return false;
        }
        for &i in indices {
            self.rows[i].replace = true;
            self.rows[i].conflict = None;
            // Replacing always copies beside the old file first.
            self.rows[i].needs_space = true;
        }
        true
    }

    pub fn select(&mut self, indices: &[usize]) -> bool {
        let mut selected = std::collections::HashSet::new();
        if indices.is_empty()
            || indices.iter().any(|&i| {
                !selected.insert(i) || self.rows.get(i).is_none_or(|r| r.conflict.is_some())
            })
        {
            return false;
        }
        let mut i = 0;
        self.rows.retain(|_| {
            i += 1;
            selected.contains(&(i - 1))
        });
        true
    }

    fn parent_matches(&self, dv: &dyn Vfs) -> bool {
        let Some(now) = stamp(dv, &self.destination) else {
            return false;
        };
        self.parent.as_ref().is_some_and(|before| {
            now.kind == EntryKind::Dir
                && before.local.map(|s| (s.0, s.1)) == now.local.map(|s| (s.0, s.1))
        })
    }

    pub fn run(
        &self,
        sv: &dyn Vfs,
        dv: &dyn Vfs,
        settings: &ExclusionSettings,
        job: &JobHandle,
    ) -> OpReport {
        let mut touched = Touched::new();
        let verify = self.verify;
        let mut report = OpReport {
            reviewed_transfer: true,
            ..Default::default()
        };
        let set = ExclusionSet::compile(settings, &self.roots).0;
        let mut job = job.clone();
        job.reviewed = Some(self.profile);
        job.error_resolver = None;
        job.verify = verify;
        job.moving = self.moving;
        // Wildcard markers require a listing. Keep that work out of the preview.
        let Some(parent) = self.rows.first().and_then(|row| row.source.parent()) else {
            return report;
        };
        let mut cache = Ancestors::new(&set);
        let blocked = [(sv, &parent), (dv, &self.destination)]
            .into_iter()
            .zip(&self.roots)
            .skip(usize::from(self.search_root.is_some()))
            .find_map(|((vfs, path), root)| {
                if path
                    .path()
                    .file_name()
                    .is_some_and(|n| set.entry(root, Path::new(n), true).is_some())
                {
                    return Some("excluded");
                }
                match vfs.list_for_name_check(path, NAME_SCAN_LIMITS.0, &job) {
                    Ok(entries) => set
                        .marker(root, entries.iter().map(|e| e.name.as_str()))
                        .map(|_| "excluded"),
                    Err(_) => Some("targetUnverified"),
                }
            });
        for row in &self.rows {
            if job.checkpoint() {
                report.cancelled = true;
                break;
            }
            if self.search_root.is_none() {
                // Read the rules afresh, and let no row use up the rule budget of the next.
                cache = Ancestors::new(&set);
            }
            let src = &row.source;
            let skip = |r: &mut OpReport, code: &str| {
                r.skipped.push(src.clone());
                r.warnings.push((src.clone(), code.into()));
                job.emit(ProgressEvent::ItemSkipped(src.clone()));
            };
            if let Some(reason) = row.conflict.or(blocked) {
                skip(&mut report, reason);
                continue;
            }
            if dv.is_read_only() || (self.moving && sv.is_read_only()) || !self.parent_matches(dv) {
                skip(&mut report, "targetChanged");
                continue;
            }
            if self.search_excluded(row, sv, &set, settings, &job, &mut cache) {
                skip(&mut report, "excluded");
                continue;
            }
            let unchanged = || {
                row.original
                    .as_ref()
                    .is_some_and(|s| s.matches(sv, src, &touched))
            };
            if !unchanged() {
                skip(&mut report, "sourceChanged");
                continue;
            }
            let Ok(dst) = self.destination.join(&row.name) else {
                skip(&mut report, "nameInvalid");
                continue;
            };
            // A row to replace needs the very file of the plan; any other needs a free name.
            let target_unchanged = || match &row.target {
                Some(seen) if row.replace => seen.is_target(dv, &dst, &touched),
                _ => matches!(dv.stat(&dst), Err(Error::NotFound(_))),
            };
            let expected = row.replace.then_some("targetExists");
            if let Some(reason) = self.check(row, dv, &set).filter(|r| Some(*r) != expected) {
                skip(
                    &mut report,
                    if reason == "targetExists" {
                        "targetChanged"
                    } else {
                        reason
                    },
                );
                continue;
            }
            let scan = if row.kind == "dir" {
                scan_names_inner(
                    sv,
                    std::slice::from_ref(src),
                    self.profile,
                    NAME_SCAN_LIMITS,
                    &job,
                    false,
                )
            } else {
                NameScan::default()
            };
            if scan.rejected(&job) {
                skip(&mut report, "targetUnverified");
                continue;
            }
            if self.excluded(row, &scan, &set, settings, &job, &mut cache) {
                skip(&mut report, "excluded");
                continue;
            }
            if !unchanged() {
                skip(&mut report, "sourceChanged");
                continue;
            }
            if !self.parent_matches(dv) || !target_unchanged() {
                skip(&mut report, "targetChanged");
                continue;
            }
            // Preserve local file identity and permissions on a same-device move.
            // A row to replace takes the copy path, which checks for the same file on both sides.
            if self.moving
                && !row.replace
                && verify == VerifyMode::Off
                && sv.is_local()
                && dv.is_local()
                && row.kind != "dir"
            {
                match dv.rename(src, &dst, ReplaceMode::NoReplace) {
                    Ok(()) => {
                        touched.extend(row.original.as_ref().and_then(Stamp::inode));
                        job.record_done(src);
                        job.record_change(&dst);
                        report.renamed_in_place = true;
                        report.done.push(src.clone());
                        report.created.push((src.clone(), dst));
                        job.emit(ProgressEvent::ItemDone(src.clone()));
                        continue;
                    }
                    Err(Error::Io { source, .. })
                        if source.kind() == std::io::ErrorKind::CrossesDevices => {}
                    Err(Error::Exists(_)) => {
                        skip(&mut report, "targetChanged");
                        continue;
                    }
                    Err(error) => {
                        failed(&mut report, src, error, &job);
                        continue;
                    }
                }
            }
            if row.size.is_some_and(|size| {
                free_space(dv, &self.destination).is_some_and(|free| size > free)
            }) {
                skip(&mut report, "noSpace");
                continue;
            }
            let mut part = OpReport::default();
            let mut checked = job.with_checked_names(scan);
            checked.replacing = row
                .target
                .clone()
                .filter(|_| row.replace)
                .map(|seen| (dst.clone(), seen));
            let resolver: Option<&dyn ConflictResolver> =
                row.replace.then_some(&Replace as &dyn ConflictResolver);
            copy_one(sv, src, dv, &dst, resolver, &checked, &mut part);
            // Undo must know: the old file is gone.
            report.replaced |= part.replaced;
            let mut removing = false;
            if self.moving
                && !part.cancelled
                && part.failed.is_empty()
                && part.skipped.is_empty()
                && part.done.contains(src)
            {
                if !self.parent_matches(dv) {
                    let kept = super::kept_copies(&part.created, &part.created_dirs, &[]);
                    report.kept_copies.extend(kept);
                    report.created_dirs.append(&mut part.created_dirs);
                    skip(&mut report, "sourceRetained");
                    continue;
                }
                let copied = std::mem::take(&mut part.done);
                let proofs = std::mem::take(&mut part.proofs);
                let unsure = std::mem::take(&mut part.unsure_dirs);
                let parts = MovedParts {
                    root: src,
                    done: &copied,
                    bad_paths: &[],
                    unsure: &unsure,
                    proofs: &proofs,
                };
                remove_successful_parts(sv, dv, &parts, &checked, &mut part);
                for path in &part.done {
                    if let Some(Seen::Local(id)) = proofs.get(path).map(|p| &p.source) {
                        touched.insert(id.inode());
                    }
                }
                removing = true;
            }
            if self.moving {
                // Before the removal `done` names what was copied, afterwards what is gone.
                let removed: &[VPath] = if removing { &part.done } else { &[] };
                let kept = super::kept_copies(&part.created, &part.created_dirs, removed);
                if !removing && !kept.is_empty() {
                    // The copy stopped short, so nothing was removed: what it had copied lies
                    // in both places. The folders it made let undo say so.
                    report.warnings.push((src.clone(), "partlyMoved".into()));
                    report.created_dirs.append(&mut part.created_dirs);
                }
                report.kept_copies.extend(kept);
            }
            let partly = removing && !part.done.is_empty() && !part.done.contains(src);
            if partly {
                // These exist only at the destination now, so they belong into report and undo.
                part.created
                    .retain(|(source, _)| part.done.contains(source));
                report.done.append(&mut part.done);
                report.created.append(&mut part.created);
                report.created_dirs.append(&mut part.created_dirs);
                report
                    .removed_source_dirs
                    .append(&mut part.removed_source_dirs);
            }
            report.cancelled |= part.cancelled;
            if let Some((_, err)) = part.failed.into_iter().next() {
                if partly && matches!(err, Error::SourceRetained(_)) {
                    skip(&mut report, "partlyMoved")
                } else if partly {
                    report.warnings.push((src.clone(), "partlyMoved".into()));
                    report.failed.push((src.clone(), err))
                } else if matches!(err, Error::Exists(_)) {
                    skip(&mut report, "targetChanged")
                } else if matches!(err, Error::SourceRetained(_)) {
                    skip(&mut report, "sourceRetained")
                } else {
                    report.failed.push((src.clone(), err))
                }
            } else if !part.skipped.is_empty() {
                skip(&mut report, "targetChanged")
            } else if part.done.contains(src) {
                report.done.push(src.clone());
                report.created.extend(part.created);
                report.written.extend(part.written);
                report.remote_created.extend(part.remote_created);
                report.created_dirs.extend(part.created_dirs);
                report.removed_source_dirs.extend(part.removed_source_dirs)
            } else if partly {
                skip(&mut report, "partlyMoved")
            } else if !part.cancelled {
                skip(&mut report, "sourceChanged")
            }
            report.warnings.extend(part.warnings);
        }
        report.cancelled |= job.is_cancelled();
        report.verified = verify == VerifyMode::Sha256
            && !report.done.is_empty()
            && report.failed.is_empty()
            && report.skipped.is_empty()
            && !report.cancelled;
        report
    }

    // Inspect the exact manifest consumed by copy_one. An excluded descendant blocks
    // the whole top-level row, so a move never deletes a partially included tree.
    fn excluded(
        &self,
        row: &Row,
        scan: &NameScan,
        set: &ExclusionSet,
        settings: &ExclusionSettings,
        job: &JobHandle,
        cache: &mut Ancestors,
    ) -> bool {
        let Some(parent) = row.source.parent() else {
            return true;
        };
        let mut ignores = Vec::new();
        let ignored = |files: &[Arc<IgnoreFile>], path: &Path, dir| {
            IgnoreFile::matching(files.iter().map(AsRef::as_ref), path, dir).is_some()
        };
        let mut source_len = 0;
        if settings.use_gitignore {
            if parent.scheme() == Scheme::Local {
                let root = self.search_root.as_ref().unwrap_or(&parent);
                let ancestors = parent
                    .path()
                    .ancestors()
                    .take_while(|p| p.starts_with(root.path()))
                    .collect::<Vec<_>>();
                for ancestor in ancestors.into_iter().rev() {
                    if !cache.append_ignore(ancestor, &mut ignores) {
                        return true;
                    }
                }
            }
            source_len = ignores.len();
            if self.destination.scheme() == Scheme::Local
                && !cache.append_ignore(self.destination.path(), &mut ignores)
            {
                return true;
            }
            // One side can lie inside the other, so both rule sets apply to both paths.
            if ignored(&ignores, row.source.path(), row.kind == "dir")
                || ignored(
                    &ignores,
                    &self.destination.path().join(&row.name),
                    row.kind == "dir",
                )
            {
                return true;
            }
        }
        let base_len = ignores.len();
        for (dir, children) in &scan.dirs {
            let Ok(rel) = dir.path().strip_prefix(row.source.path()) else {
                return true;
            };
            let Ok(from) = dir
                .path()
                .strip_prefix(self.search_root.as_ref().unwrap_or(&parent).path())
            else {
                return true;
            };
            let to = Path::new(&row.name).join(rel);
            for (root, base) in self.roots.iter().zip([from, to.as_path()]) {
                if set
                    .marker(&root.join(base), children.iter().map(|c| c.name.as_str()))
                    .is_some()
                    || children.iter().any(|c| {
                        set.entry(root, &base.join(&c.name), c.kind == Some(EntryKind::Dir))
                            .is_some()
                    })
                {
                    return true;
                }
            }
            if job.checkpoint() {
                return true;
            }
            if settings.use_gitignore {
                ignores.truncate(base_len);
                if parent.scheme() == Scheme::Local {
                    let ancestors = dir
                        .path()
                        .ancestors()
                        .take_while(|a| *a != parent.path())
                        .collect::<Vec<_>>();
                    for ancestor in ancestors.into_iter().rev() {
                        if !cache.append_ignore(ancestor, &mut ignores) {
                            return true;
                        }
                    }
                }
                if children.iter().any(|c| {
                    let folder = c.kind == Some(EntryKind::Dir);
                    let source = dir.path().join(&c.name);
                    ignored(&ignores, &source, folder)
                        // A negation at the destination must not lift a rule below the search root.
                        || (self.search_root.is_some()
                            && IgnoreFile::matching(
                                ignores[..source_len]
                                    .iter()
                                    .chain(&ignores[base_len..])
                                    .map(AsRef::as_ref),
                                &source,
                                folder,
                            )
                            .is_some())
                        || ignored(
                            &ignores[..base_len],
                            &self.destination.path().join(&to).join(&c.name),
                            folder,
                        )
                }) {
                    return true;
                }
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vfs::LocalVfs;
    use std::fs;

    fn plan(root: &Path, names: &[&str], target: &str, moving: bool) -> Plan {
        let sources = names
            .iter()
            .map(|n| VPath::local(root.join(n)).unwrap())
            .collect::<Vec<_>>();
        let dst = VPath::local(root.join(target)).unwrap();
        let roots = [ScanRoot::local(root), ScanRoot::local(dst.path())];
        Plan::new(
            &LocalVfs,
            &LocalVfs,
            &sources,
            dst,
            moving,
            VerifyMode::Off,
            NameProfile::Standard,
            (&Default::default(), roots),
        )
    }
    fn run(plan: &Plan) -> OpReport {
        plan.run(
            &LocalVfs,
            &LocalVfs,
            &Default::default(),
            &JobHandle::silent(),
        )
    }
    #[test]
    fn touched_links_still_require_the_original_metadata_and_inode() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("file");
        fs::write(&file, "data").unwrap();
        let path = VPath::local(&file).unwrap();
        let mut original = stamp(&LocalVfs, &path).unwrap();
        let touched = Touched::from([original.inode().unwrap()]);
        original.local.as_mut().unwrap().2 -= 1;
        assert!(!original.matches(&LocalVfs, &path, &Touched::new()));
        assert!(original.matches(&LocalVfs, &path, &touched));
        for change in [
            |s: &mut Stamp| s.size += 1,
            |s: &mut Stamp| s.modified = None,
            |s: &mut Stamp| s.kind = EntryKind::Dir,
            |s: &mut Stamp| s.local.as_mut().unwrap().1 += 1,
        ] {
            let mut other = original.clone();
            change(&mut other);
            assert!(!other.matches(&LocalVfs, &path, &touched));
        }
    }

    #[test]
    fn an_existing_file_is_replaced_only_when_asked() {
        for moving in [false, true] {
            let tmp = tempfile::tempdir().unwrap();
            let root = tmp.path();
            fs::create_dir(root.join("out")).unwrap();
            fs::write(root.join("a"), "new").unwrap();
            fs::write(root.join("out/a"), "old content").unwrap();
            let mut p = plan(root, &["a"], "out", moving);
            assert!(p.rows[0].replaceable && !p.select(&[0]));
            assert!(p.overwrite(&[0]) && p.select(&[0]));
            let report = run(&p);
            assert_eq!((report.done.len(), report.replaced), (1, true));
            assert!(
                report.created.is_empty(),
                "undo must not delete the replaced name"
            );
            assert_eq!(fs::read_to_string(root.join("out/a")).unwrap(), "new");
            assert_eq!(root.join("a").exists(), !moving);
        }
    }

    #[test]
    fn a_target_changed_after_the_plan_is_not_replaced() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        fs::create_dir(root.join("out")).unwrap();
        fs::write(root.join("a"), "new").unwrap();
        fs::write(root.join("out/a"), "old").unwrap();
        let mut p = plan(root, &["a"], "out", false);
        assert!(p.overwrite(&[0]) && p.select(&[0]));
        fs::write(root.join("out/a"), "edited meanwhile").unwrap();
        let report = run(&p);
        assert_eq!(report.warnings[0].1, "targetChanged");
        assert_eq!(
            fs::read_to_string(root.join("out/a")).unwrap(),
            "edited meanwhile"
        );
    }

    #[test]
    fn a_target_changed_during_the_copy_is_not_replaced() {
        struct Edit(std::path::PathBuf);
        impl ProgressSink for Edit {
            fn event(&self, _: ProgressEvent) {
                if self.0.exists() {
                    fs::write(&self.0, "edited during copy").unwrap();
                }
            }
        }
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        fs::create_dir(root.join("out")).unwrap();
        fs::write(root.join("a"), "new").unwrap();
        fs::write(root.join("out/a"), "old").unwrap();
        let mut p = plan(root, &["a"], "out", false);
        assert!(p.overwrite(&[0]) && p.select(&[0]));
        let job = JobHandle::new(std::sync::Arc::new(Edit(root.join("out/a"))));
        let report = p.run(&LocalVfs, &LocalVfs, &Default::default(), &job);
        assert_eq!(report.warnings[0].1, "targetChanged");
        assert_eq!(
            fs::read_to_string(root.join("out/a")).unwrap(),
            "edited during copy"
        );
    }

    #[test]
    fn a_target_changed_while_the_copy_is_written_out_is_not_replaced() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        fs::create_dir(root.join("out")).unwrap();
        fs::write(root.join("a"), "new").unwrap();
        fs::write(root.join("out/a"), "old").unwrap();
        let mut p = plan(root, &["a"], "out", false);
        assert!(p.overwrite(&[0]) && p.select(&[0]));
        crate::vfs::AFTER_SYNC.set(Some(|target| {
            fs::write(target, "edited during sync").unwrap()
        }));
        let report = run(&p);
        crate::vfs::AFTER_SYNC.set(None);
        assert_eq!(report.warnings[0].1, "targetChanged");
        assert_eq!(
            fs::read_to_string(root.join("out/a")).unwrap(),
            "edited during sync"
        );
        assert_eq!(fs::read_dir(root.join("out")).unwrap().count(), 1);
    }

    #[test]
    fn pipes_and_sockets_are_never_replaced() {
        use rustix::fs::{mknodat, FileType, Mode, CWD};
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        fs::create_dir(root.join("out")).unwrap();
        for name in ["pipe", "socket"] {
            fs::write(root.join(name), "new").unwrap();
        }
        let mode = Mode::from_raw_mode(0o600);
        mknodat(CWD, root.join("out/pipe"), FileType::Fifo, mode, 0).unwrap();
        let _socket = std::os::unix::net::UnixListener::bind(root.join("out/socket")).unwrap();
        let mut p = plan(root, &["pipe", "socket"], "out", false);
        for (i, row) in p.rows.iter().enumerate() {
            assert_eq!(row.conflict, Some("targetExists"), "{i}");
            assert!(!row.replaceable, "{i}");
        }
        assert!(!p.overwrite(&[0]) && !p.overwrite(&[1]));
    }

    #[test]
    fn two_rows_for_one_name_or_the_own_folder_cannot_replace() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        for dir in ["x", "y", "out"] {
            fs::create_dir(root.join(dir)).unwrap();
            fs::write(root.join(dir).join("a"), dir).unwrap();
        }
        let p = plan(root, &["x/a", "y/a"], "out", false);
        assert!(!p.rows[0].replaceable && !p.rows[1].replaceable);
        fs::write(root.join("x/b"), "b").unwrap();
        let mut p = plan(root, &["x/a"], "x", false);
        assert!(p.edit(0, "b".into(), &LocalVfs, &Default::default()));
        assert!(!p.rows[0].replaceable);
    }

    #[test]
    fn folders_are_never_replaced() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        fs::create_dir_all(root.join("out/d")).unwrap();
        fs::create_dir(root.join("d")).unwrap();
        fs::write(root.join("f"), "x").unwrap();
        fs::create_dir(root.join("out/f")).unwrap();
        let mut p = plan(root, &["d", "f"], "out", false);
        assert!(!p.rows[0].replaceable && !p.rows[1].replaceable);
        assert!(!p.overwrite(&[0]) && !p.overwrite(&[1]) && !p.overwrite(&[9]));
    }

    #[test]
    fn verified_move_removes_both_hard_links() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        fs::create_dir(root.join("out")).unwrap();
        fs::write(root.join("a"), "data").unwrap();
        fs::hard_link(root.join("a"), root.join("b")).unwrap();
        let mut p = plan(root, &["a", "b"], "out", true);
        p.verify = VerifyMode::Sha256;
        assert_eq!(run(&p).done.len(), 2);
    }

    #[test]
    fn search_checks_ancestors_again_at_execution() {
        use crate::exclude::{ExclusionRule, ExclusionScope, RuleKind, Target};
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path();
        fs::create_dir_all(base.join("a/b/c")).unwrap();
        fs::create_dir(base.join("out")).unwrap();
        fs::write(base.join("a/b/c/hit"), "data").unwrap();
        let make = |settings: &ExclusionSettings| {
            let mut p = plan(base, &["a/b/c/hit"], "out", false);
            let path = &p.rows[0].source;
            let ids = [search_identity(path, &LocalVfs.stat(path).unwrap())];
            assert!(p.bind_search(
                VPath::local(base).unwrap(),
                &ids,
                &LocalVfs,
                &LocalVfs,
                settings
            ));
            p
        };
        let mut settings = ExclusionSettings {
            use_gitignore: true,
            ..Default::default()
        };
        let clean = make(&settings);
        assert_eq!(clean.rows[0].conflict, None);
        let blocked = |settings: &ExclusionSettings| {
            assert_eq!(make(settings).rows[0].conflict, Some("excluded"));
            let report = clean.run(&LocalVfs, &LocalVfs, settings, &JobHandle::silent());
            assert_eq!(report.warnings[0].1, "excluded");
            assert!(!base.join("out/hit").exists());
        };
        for (marker, content) in [("a/.git", ""), ("a/.gitignore", "b/c/hit")] {
            fs::write(base.join(marker), content).unwrap();
            blocked(&settings);
            fs::remove_file(base.join(marker)).unwrap();
        }
        for pattern in ["a", "a/b", "a/b/c/hit"] {
            settings.rules = vec![ExclusionRule {
                id: "test".into(),
                enabled: true,
                scope: ExclusionScope::Everywhere,
                kind: RuleKind::Glob {
                    pattern: pattern.into(),
                    target: Target::Both,
                    ignore_case: false,
                },
                note: String::new(),
            }];
            blocked(&settings);
        }
        settings.rules.clear();
        let report = clean.run(&LocalVfs, &LocalVfs, &settings, &JobHandle::silent());
        assert_eq!(report.done.len(), 1);
        assert_eq!(fs::read_to_string(base.join("out/hit")).unwrap(), "data");
    }

    #[test]
    fn ignore_rules_of_both_folders_cover_both_paths() {
        let settings = ExclusionSettings {
            use_gitignore: true,
            ..Default::default()
        };
        for (source, target, rule) in [("hit", "out", "out/hit"), ("sub/hit", "", "sub/hit")] {
            let tmp = tempfile::tempdir().unwrap();
            let base = tmp.path();
            fs::create_dir(base.join("out")).unwrap();
            fs::create_dir(base.join("sub")).unwrap();
            fs::write(base.join(source), "data").unwrap();
            fs::write(base.join(".gitignore"), rule).unwrap();
            let report = plan(base, &[source], target, false).run(
                &LocalVfs,
                &LocalVfs,
                &settings,
                &JobHandle::silent(),
            );
            assert_eq!(report.warnings[0].1, "excluded", "{rule}");
        }
    }

    #[test]
    fn one_oversized_ignore_file_blocks_only_its_own_row() {
        let settings = ExclusionSettings {
            use_gitignore: true,
            ..Default::default()
        };
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path();
        for dir in ["a", "b", "out"] {
            fs::create_dir(base.join(dir)).unwrap();
        }
        fs::write(base.join("a/.gitignore"), "x\n".repeat(3000)).unwrap();
        let report = plan(base, &["a", "b"], "out", false).run(
            &LocalVfs,
            &LocalVfs,
            &settings,
            &JobHandle::silent(),
        );
        assert_eq!(report.skipped.len(), 1);
        assert!(base.join("out/b").is_dir());
    }

    #[test]
    fn exclusions_are_rechecked_before_writes() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::create_dir(root.join("out")).unwrap();
        fs::write(root.join("a"), "secret").unwrap();
        let p = plan(root, &["a"], "out", true);
        fs::write(root.join("out/.git"), "marker").unwrap();
        assert_eq!(run(&p).warnings[0].1, "excluded");
        assert_eq!(
            plan(root, &["a"], "out", true).rows[0].conflict,
            Some("excluded")
        );
        fs::remove_file(root.join("out/.git")).unwrap();
        fs::write(root.join(".gitignore"), "a").unwrap();
        let settings = ExclusionSettings {
            use_gitignore: true,
            ..Default::default()
        };
        let r = p.run(&LocalVfs, &LocalVfs, &settings, &JobHandle::silent());
        assert_eq!(r.warnings[0].1, "excluded");
        assert!(root.join("a").exists());
        assert!(!root.join("out/a").exists());
    }
    #[test]
    fn server_metadata_is_rechecked_in_both_directions() {
        use crate::remote_tests::MemServer;
        let server = MemServer::new(Scheme::Sftp, "test");
        server.put("/remote", b"old", 1);
        let temp = tempfile::tempdir().unwrap();
        let root = VPath::local(temp.path()).unwrap();
        let roots = [ScanRoot::Other, ScanRoot::local(temp.path())];
        let source = server.vp("/remote");
        let ids = [search_identity(&source, &server.stat(&source).unwrap())];
        let mut p = Plan::new(
            &*server,
            &LocalVfs,
            &[source],
            root.clone(),
            false,
            VerifyMode::Off,
            NameProfile::Standard,
            (&Default::default(), roots.clone()),
        );
        let bind = |p: &mut Plan, dir, ids: &[String]| {
            p.bind_search(
                server.vp(dir),
                ids,
                &*server,
                &LocalVfs,
                &Default::default(),
            )
        };
        assert!(!bind(&mut p, "/other", &ids));
        assert!(!bind(&mut p, "/", &[String::new()]));
        assert!(bind(&mut p, "/", &ids));
        server.put("/remote", b"new", 2);
        let r = p.run(
            &*server,
            &LocalVfs,
            &Default::default(),
            &JobHandle::silent(),
        );
        assert_eq!(r.warnings[0].1, "sourceChanged");
        assert!(!temp.path().join("remote").exists());
        fs::write(temp.path().join("upload"), b"local").unwrap();
        let p = Plan::new(
            &LocalVfs,
            &*server,
            &[root.join("upload").unwrap()],
            server.vp("/"),
            true,
            VerifyMode::Off,
            NameProfile::Standard,
            (&Default::default(), [roots[1].clone(), ScanRoot::Other]),
        );
        server.put("/upload", b"other", 3);
        let r = p.run(
            &LocalVfs,
            &*server,
            &Default::default(),
            &JobHandle::silent(),
        );
        assert_eq!(r.warnings[0].1, "targetChanged");
        assert!(temp.path().join("upload").exists());
    }
    #[test]
    fn reviewed_upload_reports_remote_created_for_undo() {
        use crate::remote_tests::MemServer;
        let server = MemServer::new(Scheme::Sftp, "undo");
        let temp = tempfile::tempdir().unwrap();
        fs::write(temp.path().join("up"), b"data").unwrap();
        let p = Plan::new(
            &LocalVfs,
            &*server,
            &[VPath::local(temp.path().join("up")).unwrap()],
            server.vp("/"),
            false,
            VerifyMode::Off,
            NameProfile::Standard,
            (
                &Default::default(),
                [ScanRoot::local(temp.path()), ScanRoot::Other],
            ),
        );
        let r = p.run(
            &LocalVfs,
            &*server,
            &Default::default(),
            &JobHandle::silent(),
        );
        assert_eq!(r.done.len(), 1);
        assert_eq!(r.remote_created.len(), 1);
    }
    #[test]
    fn space_counts_only_the_selection() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::create_dir(root.join("out")).unwrap();
        fs::write(root.join("a"), "abc").unwrap();
        fs::write(root.join("b"), "abc").unwrap();
        SPACE.set(Some(4));
        let mut both = plan(root, &["a", "b"], "out", false);
        assert!(both.rows.iter().all(|row| row.conflict.is_none()));
        assert!(!both.fits(&LocalVfs));
        assert!(both.select(&[1]));
        assert!(both.fits(&LocalVfs));
        let report = run(&both);
        SPACE.set(None);
        assert_eq!(report.done.len(), 1);
        assert!(!root.join("out/a").exists());
    }
    #[test]
    fn renaming_on_one_drive_needs_no_space() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::create_dir(root.join("out")).unwrap();
        fs::write(root.join("a"), "abc").unwrap();
        SPACE.set(Some(0));
        let p = plan(root, &["a"], "out", true);
        assert!(!p.rows[0].needs_space);
        assert_eq!(p.rows[0].conflict, None);
        assert!(p.fits(&LocalVfs));
        // A checksum move copies, even on the same drive.
        let dst = VPath::local(root.join("out")).unwrap();
        let roots = [ScanRoot::local(root), ScanRoot::local(dst.path())];
        let checked = Plan::new(
            &LocalVfs,
            &LocalVfs,
            &[VPath::local(root.join("a")).unwrap()],
            dst,
            true,
            VerifyMode::Sha256,
            NameProfile::Standard,
            (&Default::default(), roots),
        );
        assert_eq!(checked.rows[0].conflict, Some("noSpace"));
        let report = run(&p);
        SPACE.set(None);
        assert!(report.renamed_in_place, "{:?}", report.warnings);
    }
    #[test]
    fn metadata_conflicts_and_edits() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::create_dir_all(root.join("folder/sub")).unwrap();
        fs::create_dir(root.join("node_modules")).unwrap();
        fs::write(root.join("a"), b"abc").unwrap();
        fs::write(root.join("folder/a"), b"old").unwrap();
        let mut p = plan(root, &["a", "missing", "node_modules"], "folder", false);
        assert_eq!(p.rows[0].conflict, Some("targetExists"));
        assert_eq!(p.rows[1].conflict, Some("sourceGone"));
        assert_eq!(p.rows[2].conflict, Some("excluded"));
        assert!(!p.select(&[0]));
        assert_eq!(
            plan(root, &["a"], "", false).rows[0].conflict,
            Some("samePath")
        );
        assert_eq!(
            plan(root, &["folder"], "folder/sub", true).rows[0].conflict,
            Some("insideSource")
        );
        p.edit(0, "../escape".into(), &LocalVfs, &Default::default());
        assert_eq!(p.rows[0].conflict, Some("nameInvalid"));
        p.available = Some(2);
        p.edit(0, "free".into(), &LocalVfs, &Default::default());
        assert_eq!(p.rows[0].conflict, Some("noSpace"));
        assert!(!root.join("folder/free").exists());
    }
    #[test]
    fn only_selected_unchanged_sources_and_absent_targets_are_moved() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::create_dir(root.join("out")).unwrap();
        let names = ["one", "two", "three", "four"];
        for n in names {
            fs::write(root.join(n), n).unwrap();
        }
        let mut p = plan(root, &names, "out", true);
        fs::write(root.join("out/one"), "other").unwrap();
        fs::write(root.join("two"), "modified").unwrap();
        p.edit(2, "edited".into(), &LocalVfs, &Default::default());
        assert!(p.select(&[0, 1, 2]));
        let r = run(&p);
        assert_eq!(r.skipped.len(), 2);
        assert_eq!(r.done.len(), 1, "{:?}", r.failed);
        assert_eq!(fs::read_to_string(root.join("out/one")).unwrap(), "other");
        assert_eq!(
            fs::read_to_string(root.join("out/edited")).unwrap(),
            "three"
        );
        for n in ["one", "two", "four"] {
            assert!(root.join(n).exists());
        }
        assert!(!root.join("three").exists());
        assert!(!root.join("out/four").exists());
    }
    #[test]
    fn folder_manifest_respects_exclusions_and_never_merges() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::create_dir_all(root.join("folder/node_modules")).unwrap();
        fs::create_dir(root.join("out")).unwrap();
        let p = plan(root, &["folder"], "out", true);
        assert_eq!(p.rows[0].size, None);
        assert_eq!(run(&p).warnings[0].1, "excluded");
        assert!(root.join("folder/node_modules").exists());
        assert!(!root.join("out/folder").exists());
        fs::remove_dir(root.join("folder/node_modules")).unwrap();
        fs::write(root.join("folder/file"), "ok").unwrap();
        let p = plan(root, &["folder"], "out", false);
        fs::create_dir(root.join("out/folder")).unwrap();
        assert_eq!(run(&p).skipped.len(), 1);
        assert!(!root.join("out/folder/file").exists());
    }
}
