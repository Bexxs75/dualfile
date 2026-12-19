//! Shared read-only exclusion rules for analysis walks.
use crate::{connections::parse_profile_path, scan_fs};
use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    io::Read,
    path::{Component, Path, PathBuf},
};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExclusionSettings {
    pub rules: Vec<ExclusionRule>,
    pub builtin: Vec<BuiltinOverride>,
    pub use_gitignore: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExclusionRule {
    pub id: String,
    pub enabled: bool,
    pub scope: ExclusionScope,
    pub kind: RuleKind,
    pub note: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BuiltinOverride {
    pub id: String,
    pub enabled: bool,
    pub scope: ExclusionScope,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExclusionScope {
    Everywhere,
    Place(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum RuleKind {
    Glob {
        pattern: String,
        target: Target,
        ignore_case: bool,
    },
    Marker {
        names: Vec<String>,
        strength: Strength,
        label: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    Files,
    Folders,
    Both,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Strength {
    Strong,
    Weak,
}

pub const MAX_RULES: usize = 150;
pub const MAX_BUILTIN: usize = 40;
pub const MAX_PROJECTS: usize = 200;

pub fn builtin_rules() -> Vec<ExclusionRule> {
    let glob = |id: &str, pattern: &str, target, ignore_case| ExclusionRule {
        id: format!("builtin.{id}"),
        enabled: true,
        scope: ExclusionScope::Everywhere,
        kind: RuleKind::Glob {
            pattern: pattern.into(),
            target,
            ignore_case,
        },
        note: format!("exclude.builtin.{id}.reason"),
    };
    let marker = |id: &str, name: &str, strength| ExclusionRule {
        id: format!("builtin.{id}"),
        enabled: strength == Strength::Strong,
        scope: ExclusionScope::Everywhere,
        kind: RuleKind::Marker {
            names: vec![name.into()],
            strength,
            label: format!("exclude.builtin.{id}.label"),
        },
        note: format!("exclude.builtin.{id}.reason"),
    };
    use Strength::{Strong, Weak};
    use Target::{Files, Folders};
    vec![
        glob("trash", ".Trash", Folders, false),
        glob("trash-user", ".Trash-*", Folders, false),
        glob("trashes", ".Trashes", Folders, false),
        glob("recycle-bin", "$RECYCLE.BIN", Folders, true),
        glob("system-volume", "System Volume Information", Folders, true),
        glob("lost-found", "lost+found", Folders, false),
        glob("spotlight", ".Spotlight-V100", Folders, false),
        glob("fsevents", ".fseventsd", Folders, false),
        glob("temporary-items", ".TemporaryItems", Folders, false),
        glob("thumbs", "Thumbs.db", Files, true),
        glob("desktop", "desktop.ini", Files, true),
        glob("ds-store", ".DS_Store", Files, false),
        glob("node-modules", "node_modules", Folders, false),
        glob("pycache", "__pycache__", Folders, false),
        glob("venv", ".venv", Folders, false),
        marker("git", ".git", Strong),
        marker("hg", ".hg", Strong),
        marker("svn", ".svn", Strong),
        marker("unity", "ProjectSettings", Strong),
        marker("godot", "project.godot", Strong),
        marker("unreal", "*.uproject", Strong),
        marker("blender", "*.blend", Weak),
        marker("xcode", "*.xcodeproj", Weak),
        marker("visual-studio", "*.sln", Weak),
    ]
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScanRoot {
    Local(PathBuf),
    Server { profile: String, path: PathBuf },
    Windows { drive: String, path: PathBuf },
    Other,
}

fn place(text: &str) -> Option<ScanRoot> {
    if text.len() > 512 || text.contains('\0') {
        return None;
    }
    if text.starts_with("conn:") {
        let (prefix, path) = text.split_once('!')?;
        if !path.starts_with('/') {
            return None;
        }
        let normalized = path
            .split('/')
            .filter(|part| *part != ".")
            .collect::<Vec<_>>()
            .join("/");
        let (profile, path) = parse_profile_path(&format!(
            "{prefix}!{}",
            if normalized.is_empty() {
                "/"
            } else {
                &normalized
            }
        ))
        .ok()?;
        return Some(ScanRoot::Server {
            profile,
            path: path.into(),
        });
    }
    let path = Path::new(text);
    (path.is_absolute() || windows_drive(text).is_some()).then(|| ScanRoot::local(path))
}

fn windows_drive(text: &str) -> Option<(&str, &str)> {
    match text.as_bytes() {
        [letter, b':', b'/' | b'\\', ..] if letter.is_ascii_alphabetic() => {
            Some((&text[..1], &text[3..]))
        }
        _ => None,
    }
}

fn slash_relative(path: &Path) -> Option<String> {
    path.iter()
        .map(|part| part.to_str())
        .collect::<Option<Vec<_>>>()
        .map(|parts| parts.join("/"))
}

fn normalize(path: &Path) -> PathBuf {
    let mut result = PathBuf::new();
    for component in path.components() {
        match component {
            Component::ParentDir if result.has_root() => {
                result.pop();
            }
            Component::CurDir => {}
            _ => result.push(component),
        }
    }
    result
}

impl ScanRoot {
    pub fn local(path: &Path) -> Self {
        if let Some((drive, tail)) = path.to_str().and_then(windows_drive) {
            let path = format!("/{}", tail.replace('\\', "/"));
            return Self::Windows {
                drive: drive.to_ascii_lowercase(),
                path: normalize(Path::new(&path)),
            };
        }
        Self::Local(normalize(path))
    }

    pub fn join(&self, rel: &Path) -> Self {
        match self {
            Self::Local(path) => Self::Local(path.join(rel)),
            Self::Server { profile, path } => Self::Server {
                profile: profile.clone(),
                path: path.join(rel),
            },
            Self::Windows { drive, path } => Self::Windows {
                drive: drive.clone(),
                path: path.join(rel),
            },
            Self::Other => Self::Other,
        }
    }

    fn under(&self, place: &Self) -> bool {
        match (self, place) {
            (Self::Local(path), Self::Local(base)) => path.starts_with(base),
            (
                Self::Server { profile, path },
                Self::Server {
                    profile: base_profile,
                    path: base,
                },
            ) => profile == base_profile && path.starts_with(base),
            (
                Self::Windows { drive, path },
                Self::Windows {
                    drive: other,
                    path: base,
                },
            ) => drive == other && path.starts_with(base),
            _ => false,
        }
    }

    fn is_local(&self) -> bool {
        matches!(self, Self::Local(_) | Self::Windows { .. })
    }
}

fn valid_scope(scope: &ExclusionScope) -> bool {
    match scope {
        ExclusionScope::Everywhere => true,
        ExclusionScope::Place(text) => place(text).is_some(),
    }
}

fn text_limit(value: &str, limit: usize) -> bool {
    value.chars().count() <= limit && !value.contains('\0')
}

fn valid_rule(rule: &ExclusionRule) -> bool {
    !rule.id.trim().is_empty()
        && !rule.id.starts_with("builtin.")
        && rule.id != "gitignore"
        && rule.id.len() <= 128
        && !rule.id.contains('\0')
        && valid_scope(&rule.scope)
        && text_limit(&rule.note, 120)
        && match &rule.kind {
            RuleKind::Glob { pattern, .. } => pattern.len() <= 256 && !pattern.contains('\0'),
            RuleKind::Marker { names, label, .. } => {
                names.len() <= 8
                    && names.iter().all(|n| n.len() <= 128 && !n.contains('\0'))
                    && text_limit(label, 60)
            }
        }
}

impl ExclusionSettings {
    pub fn valid(&self) -> bool {
        let builtin = builtin_rules();
        let mut ids = HashSet::new();
        self.rules.len() <= MAX_RULES
            && self.builtin.len() <= MAX_BUILTIN
            && self
                .rules
                .iter()
                .all(|rule| valid_rule(rule) && ids.insert(rule.id.as_str()))
            && self.builtin.iter().all(|rule| {
                valid_scope(&rule.scope)
                    && builtin.iter().any(|b| b.id == rule.id)
                    && ids.insert(rule.id.as_str())
            })
    }

    /// Repair each list independently so one broken item cannot discard its neighbors.
    pub(crate) fn repair(value: serde_json::Value) -> (Self, bool) {
        use serde_json::Value;
        fn list<T: serde::de::DeserializeOwned>(
            value: Option<Value>,
            limit: usize,
            repaired: &mut bool,
            mut valid: impl FnMut(&T) -> bool,
        ) -> Vec<T> {
            match value {
                None => Vec::new(),
                Some(Value::Array(items)) => {
                    let mut good = Vec::new();
                    for item in items {
                        match serde_json::from_value(item) {
                            Ok(rule) if good.len() < limit && valid(&rule) => good.push(rule),
                            _ => *repaired = true,
                        }
                    }
                    good
                }
                Some(_) => {
                    *repaired = true;
                    Vec::new()
                }
            }
        }
        let Value::Object(mut object) = value else {
            return (Self::default(), true);
        };
        let mut repaired = false;
        let mut ids = HashSet::new();
        let available = builtin_rules();
        let rules = list(
            object.remove("rules"),
            MAX_RULES,
            &mut repaired,
            |r: &ExclusionRule| valid_rule(r) && ids.insert(r.id.clone()),
        );
        let builtin = list(
            object.remove("builtin"),
            MAX_BUILTIN,
            &mut repaired,
            |r: &BuiltinOverride| {
                valid_scope(&r.scope)
                    && available.iter().any(|b| b.id == r.id)
                    && ids.insert(r.id.clone())
            },
        );
        let use_gitignore = match object.remove("use_gitignore") {
            Some(Value::Bool(value)) => value,
            None => false,
            Some(_) => {
                repaired = true;
                false
            }
        };
        (
            Self {
                rules,
                builtin,
                use_gitignore,
            },
            repaired,
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum GlobIssue {
    Empty,
    TooLong,
    Nul,
    BadClass,
    BadEscape,
    TooComplex,
    Slash,
    TooMany,
}

#[derive(Clone, Debug)]
struct Glob {
    path: bool,
    regex: Option<Regex>,
    ignore_regex: Option<regex::bytes::Regex>,
}

impl Glob {
    fn new(pattern: &str, ignore_case: bool, limit: usize) -> Result<Self, GlobIssue> {
        Self::compile(pattern, ignore_case, limit, false)
    }

    fn compile(
        pattern: &str,
        ignore_case: bool,
        limit: usize,
        gitignore: bool,
    ) -> Result<Self, GlobIssue> {
        use GlobIssue::*;
        if pattern.is_empty() {
            return Err(Empty);
        }
        if pattern.len() > limit {
            return Err(TooLong);
        }
        if pattern.contains('\0') {
            return Err(Nul);
        }
        let path = pattern.contains('/');
        let mut body = String::from(r"\A");
        let mut chars = pattern
            .strip_prefix('/')
            .unwrap_or(pattern)
            .chars()
            .peekable();
        let mut at_start = true;
        let mut globstars = 0;
        while let Some(c) = chars.next() {
            match c {
                '*' if at_start && chars.peek() == Some(&'*') => {
                    chars.next();
                    match chars.peek() {
                        Some('/') => {
                            chars.next();
                            body.push_str("(?:[^/]+/)*");
                            at_start = true;
                            globstars += 1;
                            continue;
                        }
                        None => body.push_str(".*"),
                        _ => body.push_str("[^/]*"),
                    }
                }
                '*' => body.push_str("[^/]*"),
                '?' => body.push_str("[^/]"),
                '[' => {
                    let negated = chars.peek() == Some(&'!');
                    if negated {
                        chars.next();
                    }
                    let mut class = String::new();
                    loop {
                        match chars.next() {
                            Some(']') if !class.is_empty() => break,
                            Some(']') | None => return Err(BadClass),
                            Some('\\') => {
                                let escaped = chars.next().ok_or(BadEscape)?;
                                class.push_str(&format!(r"\x{{{:x}}}", u32::from(escaped)));
                            }
                            Some('-') => class.push('-'),
                            Some(value) => {
                                class.push_str(&format!(r"\x{{{:x}}}", u32::from(value)))
                            }
                        }
                    }
                    body.push_str(&format!(
                        "[[{}{}]&&[^/]]",
                        if negated { "^" } else { "" },
                        class
                    ));
                }
                '\\' => body.push_str(&regex::escape(&chars.next().ok_or(BadEscape)?.to_string())),
                _ => body.push_str(&regex::escape(&c.to_string())),
            }
            at_start = c == '/';
        }
        if globstars > 32 {
            return Err(TooComplex);
        }
        body.push_str(r"\z");
        let error = |error| match error {
            regex::Error::Syntax(_) => BadClass,
            _ => TooComplex,
        };
        if gitignore {
            let regex = regex::bytes::RegexBuilder::new(&body)
                .unicode(false)
                .dot_matches_new_line(true)
                .size_limit(IGNORE_REGEX_LIMIT)
                .dfa_size_limit(0)
                .nest_limit(64)
                .build()
                .map_err(error)?;
            return Ok(Self {
                path,
                regex: None,
                ignore_regex: Some(regex),
            });
        }
        let regex = RegexBuilder::new(&body)
            .case_insensitive(ignore_case)
            .dot_matches_new_line(true)
            .size_limit(256 * 1024)
            .nest_limit(64)
            .build()
            .map_err(error)?;
        Ok(Self {
            path,
            regex: Some(regex),
            ignore_regex: None,
        })
    }

    fn matches(&self, rel: &str, name: &str) -> bool {
        let target = if self.path { rel } else { name };
        self.regex
            .as_ref()
            .is_some_and(|regex| regex.is_match(target))
            || self
                .ignore_regex
                .as_ref()
                .is_some_and(|regex| regex.is_match(target.as_bytes()))
    }
}

pub(crate) struct NameGlob(Glob);

impl NameGlob {
    pub(crate) fn new(pattern: &str, ignore_case: bool) -> Result<Self, GlobIssue> {
        if let Some(issue) = check_pattern(pattern, true) {
            return Err(issue);
        }
        Glob::new(pattern, ignore_case, 128).map(Self)
    }

    pub(crate) fn matches(&self, name: &str) -> bool {
        self.0.matches(name, name)
    }
}

pub fn check_pattern(pattern: &str, marker: bool) -> Option<GlobIssue> {
    if marker && pattern.len() > 128 {
        return Some(GlobIssue::TooLong);
    }
    if marker && matches!(pattern, "." | "..") {
        return Some(GlobIssue::BadClass);
    }
    if marker && pattern.contains('/') {
        return Some(GlobIssue::Slash);
    }
    Glob::new(pattern, false, 256).err()
}

#[derive(Clone, Debug)]
struct Marker {
    literal: Option<String>,
    glob: Glob,
}

#[derive(Clone, Debug)]
enum Matcher {
    Glob(Glob, Target),
    Marker(Vec<Marker>, Strength, String),
}

#[derive(Clone, Debug)]
struct Rule {
    id: String,
    scope: Option<ScanRoot>,
    matcher: Matcher,
}

#[derive(Clone, Debug, Default)]
pub struct CompileReport {
    pub active: u32,
    pub invalid: Vec<(String, GlobIssue)>,
}

#[derive(Clone, Debug, Default)]
pub struct ExclusionSet {
    rules: Vec<Rule>,
    report: CompileReport,
    pub gitignore_requested: bool,
    pub gitignore: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HitKind {
    Glob,
    Marker,
    Gitignore,
}

#[derive(Clone, Debug)]
pub struct Hit<'a> {
    pub rule_id: &'a str,
    pub kind: HitKind,
    pub strength: Option<Strength>,
    pub label: &'a str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkippedProject {
    pub path: String,
    pub rule_id: String,
    pub strength: Strength,
    pub relative: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExclusionTally {
    pub rules_active: u32,
    pub rules_invalid: u32,
    pub skipped: u64,
    pub gitignore: bool,
    pub gitignore_local_only: bool,
    pub gitignore_truncated: bool,
    pub by_rule: BTreeMap<String, u64>,
    pub projects: Vec<SkippedProject>,
    pub projects_more: u64,
    recorded_paths: HashSet<PathBuf>,
    ignore_budget: usize,
}

impl ExclusionTally {
    pub fn record(&mut self, hit: Hit<'_>, path: String) {
        self.record_at(hit, path.into(), None);
    }

    pub(crate) fn finish(mut self) -> Self {
        self.recorded_paths = HashSet::new();
        self.ignore_budget = 0;
        self
    }

    pub(crate) fn record_at(&mut self, hit: Hit<'_>, path: PathBuf, relative: Option<String>) {
        if !self.recorded_paths.insert(
            relative
                .as_deref()
                .map_or_else(|| path.clone(), PathBuf::from),
        ) {
            return;
        }
        self.skipped += 1;
        *self.by_rule.entry(hit.rule_id.into()).or_default() += 1;
        if let Some(strength) = hit.strength {
            if self.projects.len() == MAX_PROJECTS {
                self.projects_more += 1;
            } else {
                self.projects.push(SkippedProject {
                    path: path.to_string_lossy().into_owned(),
                    rule_id: hit.rule_id.into(),
                    strength,
                    relative,
                });
            }
        }
    }
}

impl ExclusionSet {
    pub fn compile(settings: &ExclusionSettings, roots: &[ScanRoot]) -> (Self, CompileReport) {
        let mut set = Self {
            gitignore_requested: settings.use_gitignore,
            gitignore: settings.use_gitignore && roots.iter().all(|root| root.is_local()),
            ..Self::default()
        };
        let mut builtin = builtin_rules();
        for change in &settings.builtin {
            if let Some(rule) = builtin.iter_mut().find(|r| r.id == change.id) {
                rule.enabled = change.enabled;
                rule.scope = change.scope.clone();
            }
        }
        for rule in settings.rules.iter().chain(&builtin).filter(|r| r.enabled) {
            let scope = match &rule.scope {
                ExclusionScope::Everywhere => None,
                ExclusionScope::Place(text) => {
                    let Some(place) = place(text) else {
                        continue;
                    };
                    if !roots
                        .iter()
                        .any(|root| root.under(&place) || place.under(root))
                    {
                        continue;
                    }
                    Some(place)
                }
            };
            let matcher = match &rule.kind {
                RuleKind::Glob {
                    pattern,
                    target,
                    ignore_case,
                } => Glob::new(pattern, *ignore_case, 256).map(|glob| Matcher::Glob(glob, *target)),
                RuleKind::Marker {
                    names,
                    strength,
                    label,
                } => compile_markers(names)
                    .map(|markers| Matcher::Marker(markers, *strength, label.clone())),
            };
            match matcher {
                Ok(matcher) => set.rules.push(Rule {
                    id: rule.id.clone(),
                    scope,
                    matcher,
                }),
                Err(issue) => set.report.invalid.push((rule.id.clone(), issue)),
            }
        }
        let local_ignore =
            set.gitignore || settings.use_gitignore && roots.iter().any(|root| root.is_local());
        set.report.active = set.rules.len() as u32 + u32::from(local_ignore);
        let report = set.report.clone();
        (set, report)
    }

    pub fn tally(&self) -> ExclusionTally {
        ExclusionTally {
            rules_active: self.report.active,
            rules_invalid: self.report.invalid.len() as u32,
            gitignore: self.gitignore,
            gitignore_local_only: self.gitignore_requested && !self.gitignore,
            ..ExclusionTally::default()
        }
    }

    pub fn entry(&self, root: &ScanRoot, rel: &Path, is_dir: bool) -> Option<Hit<'_>> {
        // Support Windows strings in lexical comparisons even when running on Unix.
        let windows_rel = if matches!(root, ScanRoot::Windows { .. }) && !cfg!(windows) {
            Some(rel.to_str()?.replace('\\', "/"))
        } else {
            None
        };
        let rel = windows_rel.as_deref().map_or(rel, Path::new);
        let name = rel.file_name()?.to_str()?;
        let path = root.join(rel);
        let relative = slash_relative(rel)?;
        self.rules.iter().find_map(|rule| {
            let Matcher::Glob(glob, target) = &rule.matcher else {
                return None;
            };
            (rule.applies(&path)
                && (*target == Target::Both || (*target == Target::Folders) == is_dir)
                && glob.matches(&relative, name))
            .then_some(Hit {
                rule_id: &rule.id,
                kind: HitKind::Glob,
                strength: None,
                label: "",
            })
        })
    }

    pub fn marker<'a, 'n>(
        &'a self,
        path: &ScanRoot,
        names: impl Clone + Iterator<Item = &'n str>,
    ) -> Option<Hit<'a>> {
        for literal in [true, false] {
            for (hit, patterns) in self.markers(path) {
                if names.clone().any(|name| {
                    patterns.iter().any(|marker| {
                        marker.literal.is_some() == literal && marker.glob.matches(name, name)
                    })
                }) {
                    return Some(hit);
                }
            }
        }
        None
    }

    /// Literal project markers can be checked without listing the directory during preview.
    pub(crate) fn literal_marker(
        &self,
        path: &ScanRoot,
        mut exists: impl FnMut(&str) -> bool,
    ) -> bool {
        self.markers(path).any(|(_, patterns)| {
            patterns
                .iter()
                .filter_map(|marker| marker.literal.as_deref())
                .any(&mut exists)
        })
    }

    fn markers<'a, 'p>(
        &'a self,
        path: &'p ScanRoot,
    ) -> impl Iterator<Item = (Hit<'a>, &'a [Marker])> + use<'a, 'p> {
        self.rules.iter().filter_map(move |rule| {
            let Matcher::Marker(markers, strength, label) = &rule.matcher else {
                return None;
            };
            rule.applies(path).then_some((
                Hit {
                    rule_id: &rule.id,
                    kind: HitKind::Marker,
                    strength: Some(*strength),
                    label,
                },
                markers.as_slice(),
            ))
        })
    }

    fn local_marker(
        &self,
        path: &ScanRoot,
        access: &Path,
        cancelled: impl Fn() -> bool,
    ) -> Option<Hit<'_>> {
        for (hit, markers) in self.markers(path) {
            if markers
                .iter()
                .filter_map(|m| m.literal.as_deref())
                .any(|name| scan_fs::metadata(&access.join(name)).is_ok())
            {
                return Some(hit);
            }
        }
        let patterns: Vec<_> = self
            .markers(path)
            .filter(|(_, markers)| markers.iter().any(|marker| marker.literal.is_none()))
            .collect();
        if patterns.is_empty() {
            return None;
        }
        let mut matched = patterns.len();
        for (index, child) in scan_fs::children(access).ok()?.enumerate() {
            if index >= 50_000 || cancelled() {
                return None;
            }
            let child = child.ok()?;
            if let Some(name) = child.file_name().and_then(|name| name.to_str()) {
                if let Some(index) = patterns[..matched].iter().position(|(_, markers)| {
                    markers
                        .iter()
                        .any(|marker| marker.literal.is_none() && marker.glob.matches(name, name))
                }) {
                    matched = index;
                }
            }
        }
        patterns.into_iter().nth(matched).map(|(hit, _)| hit)
    }
}

impl Rule {
    fn applies(&self, path: &ScanRoot) -> bool {
        self.scope.as_ref().is_none_or(|place| path.under(place))
    }
}

fn compile_markers(names: &[String]) -> Result<Vec<Marker>, GlobIssue> {
    if names.is_empty() {
        return Err(GlobIssue::Empty);
    }
    if names.len() > 8 {
        return Err(GlobIssue::TooMany);
    }
    names
        .iter()
        .map(|name| {
            if name.contains('/') {
                return Err(GlobIssue::Slash);
            }
            if name == "." || name == ".." {
                return Err(GlobIssue::BadClass);
            }
            let glob = Glob::new(name, false, 128)?;
            let literal = (!name.contains(['*', '?', '[', '\\'])).then(|| name.clone());
            Ok(Marker { literal, glob })
        })
        .collect()
}

const IGNORE_REGEX_LIMIT: usize = 16 * 1024;
const IGNORE_FILE_LIMIT: usize = 4 * 1024 * 1024;
const IGNORE_RUN_LIMIT: usize = 32 * 1024 * 1024;

#[derive(Debug)]
pub(crate) struct IgnoreFile {
    base: PathBuf,
    lines: Vec<(Glob, bool, bool)>,
}

impl IgnoreFile {
    pub(crate) fn read_as(
        access: &Path,
        logical: &Path,
        tally: &mut ExclusionTally,
    ) -> Option<Self> {
        let mut file = Self::read(access, tally)?;
        file.base = logical.into();
        Some(file)
    }

    pub(crate) fn read(dir: &Path, tally: &mut ExclusionTally) -> Option<Self> {
        const BYTES: usize = 256 * 1024;
        const LINES: usize = 2000;
        let file = scan_fs::open_file(&dir.join(".gitignore")).ok()?;
        if tally.ignore_budget >= IGNORE_RUN_LIMIT {
            tally.gitignore_truncated = true;
            return None;
        }
        let mut bytes = Vec::new();
        file.take(BYTES as u64 + 1).read_to_end(&mut bytes).ok()?;
        if bytes.len() > BYTES {
            tally.gitignore_truncated = true;
            bytes.truncate(
                bytes[..BYTES]
                    .iter()
                    .rposition(|b| *b == b'\n')
                    .map_or(0, |i| i + 1),
            );
        }
        let text = String::from_utf8_lossy(&bytes);
        let mut lines = Vec::new();
        let mut budget = 0;
        for (index, line) in text.lines().enumerate() {
            if index >= LINES {
                tally.gitignore_truncated = true;
                break;
            }
            let line = line.trim_end_matches(' ');
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (line, negated) = line
                .strip_prefix('!')
                .map_or((line, false), |line| (line, true));
            let (line, dir_only) = line
                .strip_suffix('/')
                .map_or((line, false), |line| (line, true));
            // The regex API exposes a size limit rather than compiled size.
            // Charge the full limit for each attempted expression.
            if budget >= IGNORE_FILE_LIMIT || tally.ignore_budget >= IGNORE_RUN_LIMIT {
                tally.gitignore_truncated = true;
                break;
            }
            budget += IGNORE_REGEX_LIMIT;
            tally.ignore_budget += IGNORE_REGEX_LIMIT;
            match Glob::compile(line, false, 256, true) {
                Ok(glob) => lines.push((glob, negated, dir_only)),
                Err(GlobIssue::TooComplex) => tally.gitignore_truncated = true,
                Err(_) => {}
            }
        }
        Some(Self {
            base: dir.into(),
            lines,
        })
    }

    pub(crate) fn hit(files: &[Self], path: &Path, dir: bool) -> Option<Hit<'static>> {
        Self::matching(files.iter(), path, dir)
    }

    pub(crate) fn matching<'a>(
        files: impl DoubleEndedIterator<Item = &'a Self>,
        path: &Path,
        dir: bool,
    ) -> Option<Hit<'static>> {
        let name = path.file_name()?.to_str()?;
        for file in files.rev() {
            let Ok(rel) = path.strip_prefix(&file.base) else {
                continue;
            };
            let Some(relative) = slash_relative(rel) else {
                continue;
            };
            for (glob, negated, dir_only) in file.lines.iter().rev() {
                if (!dir_only || dir) && glob.matches(&relative, name) {
                    return (!negated).then_some(Hit {
                        rule_id: "gitignore",
                        kind: HitKind::Gitignore,
                        strength: None,
                        label: ".gitignore",
                    });
                }
            }
        }
        None
    }
}

pub(crate) struct LocalWalk<'a> {
    pub set: Option<&'a ExclusionSet>,
    pub included: &'a [PathBuf],
    pub tally: ExclusionTally,
    roots: Option<(ScanRoot, PathBuf, PathBuf)>,
    ignores: Vec<IgnoreFile>,
}

impl<'a> LocalWalk<'a> {
    pub fn new(set: Option<&'a ExclusionSet>, included: &'a [PathBuf]) -> Self {
        Self {
            set,
            included,
            tally: set.map_or_else(ExclusionTally::default, ExclusionSet::tally),
            roots: None,
            ignores: Vec::new(),
        }
    }

    pub fn root(&mut self, logical: &Path, access: &Path) {
        self.roots = Some((ScanRoot::local(logical), normalize(logical), access.into()));
        self.ignores.clear();
    }

    pub fn skip(&mut self, path: &Path, dir: bool, cancelled: impl Fn() -> bool) -> bool {
        let (Some(set), Some((logical, logical_root, access))) = (self.set, &self.roots) else {
            return false;
        };
        let Ok(rel) = path.strip_prefix(access) else {
            return false;
        };
        if rel.as_os_str().is_empty() {
            return false;
        }
        let logical_path = logical.join(rel);
        let logical_path_text = logical_root.join(rel);
        let hit = set
            .entry(logical, rel, dir)
            .or_else(|| IgnoreFile::hit(&self.ignores, path, dir))
            .or_else(|| {
                (dir && !self.included.iter().any(|p| {
                    let p = normalize(p);
                    p != *logical_root
                        && p.starts_with(logical_root)
                        && logical_path_text.starts_with(p)
                }))
                .then(|| set.local_marker(&logical_path, path, cancelled))
                .flatten()
            });
        if let Some(hit) = hit {
            self.tally.record_at(hit, logical_path_text, None);
            return true;
        }
        false
    }

    pub fn enter(&mut self, dir: &Path) -> usize {
        let previous = self.ignores.len();
        if self.set.is_some_and(|s| s.gitignore) {
            self.ignores.extend(IgnoreFile::read(dir, &mut self.tally));
        }
        previous
    }

    pub fn leave(&mut self, previous: usize) {
        self.ignores.truncate(previous);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Case {
        pattern: String,
        path: PathBuf,
        target: Target,
        is_dir: bool,
        ignore_case: bool,
        expected: bool,
        issue: Option<String>,
        root: Option<PathBuf>,
        place: Option<String>,
    }

    fn glob(id: &str, pattern: &str, target: Target, ignore_case: bool) -> ExclusionRule {
        ExclusionRule {
            id: id.into(),
            enabled: true,
            scope: ExclusionScope::Everywhere,
            kind: RuleKind::Glob {
                pattern: pattern.into(),
                target,
                ignore_case,
            },
            note: String::new(),
        }
    }

    #[test]
    fn glob_cases_from_fixture() {
        let cases: Vec<Case> =
            serde_json::from_str(include_str!("../../../tests/fixtures/exclusion-globs.json"))
                .unwrap();
        for case in cases {
            let root = ScanRoot::local(case.root.as_deref().unwrap_or(Path::new("/scan")));
            let mut rule = glob("case", &case.pattern, case.target, case.ignore_case);
            if let Some(place) = case.place {
                assert!(valid_scope(&ExclusionScope::Place(place.clone())));
                rule.scope = ExclusionScope::Place(place);
            }
            let settings = ExclusionSettings {
                rules: vec![rule],
                ..Default::default()
            };
            let (set, report) = ExclusionSet::compile(&settings, std::slice::from_ref(&root));
            let hit = set.entry(&root, &case.path, case.is_dir);
            assert_eq!(
                hit.is_some_and(|hit| hit.rule_id == "case"),
                case.expected,
                "{:?}",
                case.pattern
            );
            assert_eq!(
                report
                    .invalid
                    .first()
                    .map(|(_, code)| serde_json::to_value(code)
                        .unwrap()
                        .as_str()
                        .unwrap()
                        .to_owned()),
                case.issue,
                "{:?}",
                case.pattern
            );
        }
    }

    #[test]
    fn invalid_glob_is_inactive_and_reported() {
        let root = ScanRoot::local(Path::new("/scan"));
        let mut settings = ExclusionSettings {
            rules: vec![
                glob("bad", "[broken", Target::Both, false),
                glob("good", "*.tmp", Target::Both, false),
            ],
            ..Default::default()
        };
        let run = |settings: &ExclusionSettings| {
            let (set, report) = ExclusionSet::compile(settings, std::slice::from_ref(&root));
            let mut tally = set.tally();
            for name in ["skip.tmp", "keep.txt"] {
                if let Some(hit) = set.entry(&root, Path::new(name), false) {
                    tally.record(hit, name.into());
                }
            }
            (report, tally)
        };
        let (report, tally) = run(&settings);
        assert_eq!(report.invalid, [("bad".into(), GlobIssue::BadClass)]);
        assert_eq!(tally.rules_invalid, 1);
        assert_eq!(tally.by_rule, BTreeMap::from([("good".into(), 1)]));
        settings.rules.remove(0);
        let (_, clean) = run(&settings);
        assert_eq!(clean.skipped, tally.skipped);
        assert_eq!(clean.rules_invalid, 0);
    }

    #[test]
    fn scope_is_componentwise() {
        let mut rule = glob("one", "a", Target::Both, false);
        rule.scope = ExclusionScope::Place("/mnt/usb".into());
        let local = |p| ScanRoot::local(Path::new(p));
        let settings = ExclusionSettings {
            rules: vec![rule.clone()],
            ..Default::default()
        };
        let (set, report) = ExclusionSet::compile(&settings, &[local("/mnt")]);
        assert_eq!(report.active, 22);
        for (root, expected) in [
            ("/mnt/usb", true),
            ("/mnt/usb2", false),
            ("/mnt/./usb//", true),
        ] {
            assert_eq!(
                set.entry(&local(root), Path::new("a"), false).is_some(),
                expected
            );
        }
        let mut settings = settings;
        settings.rules[0].scope = ExclusionScope::Place("conn:p1!/usb".into());
        let server = ScanRoot::Server {
            profile: "p1".into(),
            path: "/usb".into(),
        };
        let (set, _) = ExclusionSet::compile(&settings, &[local("/usb"), server.clone()]);
        assert!(set.entry(&server, Path::new("a"), false).is_some());
        assert!(set.entry(&local("/usb"), Path::new("a"), false).is_none());
        for path in [
            "relative",
            "archive:/x.zip!/data",
            "sftp:id!/data",
            "conn:invalid_id!/data",
        ] {
            settings.rules[0].scope = ExclusionScope::Place(path.into());
            assert!(!settings.valid(), "{path}");
        }
    }

    #[test]
    fn rule_ids_are_stable_for_later_overrides() {
        let settings = ExclusionSettings {
            rules: vec![glob("stable", "one", Target::Both, false)],
            builtin: vec![BuiltinOverride {
                id: "builtin.git".into(),
                enabled: false,
                scope: ExclusionScope::Everywhere,
            }],
            use_gitignore: false,
        };
        let mut json = serde_json::to_value(&settings).unwrap();
        json["overrides"] =
            serde_json::json!([{"rule_id":"builtin.git","place":"/elsewhere","enabled":true}]);
        let (restored, repaired) = ExclusionSettings::repair(json);
        assert!(!repaired);
        assert_eq!(restored, settings);
        assert!(builtin_rules()
            .iter()
            .any(|rule| rule.id == restored.builtin[0].id));
        assert_eq!(restored.rules[0].id, "stable");
    }

    #[test]
    fn project_markers_per_kind() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("project");
        fs::create_dir(&path).unwrap();
        let mut settings = ExclusionSettings::default();
        for (marker, id, strength) in [
            (".git", "git", Strength::Strong),
            (".hg", "hg", Strength::Strong),
            (".svn", "svn", Strength::Strong),
            ("ProjectSettings", "unity", Strength::Strong),
            ("project.godot", "godot", Strength::Strong),
            ("x.uproject", "unreal", Strength::Strong),
            ("x.blend", "blender", Strength::Weak),
            ("x.xcodeproj", "xcode", Strength::Weak),
            ("x.sln", "visual-studio", Strength::Weak),
        ] {
            let file = path.join(marker);
            fs::write(&file, "").unwrap();
            let id = format!("builtin.{id}");
            if strength == Strength::Weak {
                let (set, _) = ExclusionSet::compile(&settings, &[ScanRoot::local(root.path())]);
                assert!(set
                    .local_marker(&ScanRoot::local(&path), &path, || false)
                    .is_none());
                settings.builtin.push(BuiltinOverride {
                    id: id.clone(),
                    enabled: true,
                    scope: ExclusionScope::Everywhere,
                });
            }
            let (set, _) = ExclusionSet::compile(&settings, &[ScanRoot::local(root.path())]);
            let hit = set
                .local_marker(&ScanRoot::local(&path), &path, || false)
                .unwrap();
            assert_eq!(hit.rule_id, id);
            assert_eq!(hit.strength, Some(strength));
            fs::remove_file(file).unwrap();
            assert!(set
                .local_marker(&ScanRoot::local(&path), &path, || false)
                .is_none());
        }
    }

    #[test]
    fn gitignore_compilation_is_bounded_per_file_and_walk() {
        use crate::{
            dupes::{find_duplicates, DupeOptions},
            ops::JobHandle,
        };
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        // This fits both input limits while offering more expressions than the compile budget.
        let expensive = format!("{}missing\n", "**/".repeat(32)).repeat(2000);
        let mut nested = root.to_path_buf();
        let mut tally = ExclusionTally::default();
        for index in 0..9 {
            fs::create_dir_all(&nested).unwrap();
            fs::write(nested.join(".gitignore"), &expensive).unwrap();
            let before = tally.ignore_budget;
            let ignored = IgnoreFile::read(&nested, &mut tally);
            assert!(tally.ignore_budget - before <= IGNORE_FILE_LIMIT);
            assert!(tally.ignore_budget <= IGNORE_RUN_LIMIT);
            if index < 8 {
                assert!(ignored.unwrap().lines.len() <= IGNORE_FILE_LIMIT / IGNORE_REGEX_LIMIT);
            } else {
                assert!(ignored.is_none());
            }
            nested.push("nested");
        }
        assert_eq!(tally.ignore_budget, IGNORE_RUN_LIMIT);
        assert!(tally.gitignore_truncated);
        let (set, _) = ExclusionSet::compile(
            &ExclusionSettings {
                use_gitignore: true,
                ..Default::default()
            },
            &[ScanRoot::local(root)],
        );
        let result = find_duplicates(
            &[root.to_path_buf()],
            &DupeOptions {
                exclusions: Some(set.into()),
                ..Default::default()
            },
            &JobHandle::silent(),
            &mut |_| {},
        )
        .unwrap();
        assert!(!result.incomplete);
        assert!(result.exclusions.gitignore_truncated);
    }

    #[test]
    fn gitignore_subset() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::write(
            root.join(".gitignore"),
            "# heading\n\n*.tmp\n!keep.tmp\n/cache/\n!cache/keep\nwork/**/trace\n",
        )
        .unwrap();
        fs::create_dir(root.join("sub")).unwrap();
        fs::write(
            root.join("sub/.gitignore"),
            "!show.tmp\nother\n!other\nother\n",
        )
        .unwrap();
        let (off, _) =
            ExclusionSet::compile(&ExclusionSettings::default(), &[ScanRoot::local(root)]);
        let mut walk = LocalWalk::new(Some(&off), &[]);
        walk.root(root, root);
        walk.enter(root);
        assert!(!walk.skip(&root.join("drop.tmp"), false, || false));
        let (on, _) = ExclusionSet::compile(
            &ExclusionSettings {
                use_gitignore: true,
                ..Default::default()
            },
            &[ScanRoot::local(root)],
        );
        let mut walk = LocalWalk::new(Some(&on), &[]);
        walk.root(root, root);
        walk.enter(root);
        for (path, dir, skip) in [
            ("drop.tmp", false, true),
            ("keep.tmp", false, false),
            ("cache", true, true),
            ("cache", false, false),
            ("sub/cache", true, false),
            ("work/trace", false, true),
            ("work/a/b/trace", false, true),
        ] {
            assert_eq!(walk.skip(&root.join(path), dir, || false), skip, "{path}");
        }
        let before = walk.enter(&root.join("sub"));
        assert!(!walk.skip(&root.join("sub/show.tmp"), false, || false));
        assert!(walk.skip(&root.join("sub/other"), false, || false));
        walk.leave(before);
        assert!(walk.skip(&root.join("sub/show.tmp"), false, || false));
        let mut tally = on.tally();
        for content in [
            format!("{}\noverflow", "#x\n".repeat(2000)),
            format!("#{}\noverflow", "x".repeat(256 * 1024)),
        ] {
            fs::write(root.join(".gitignore"), content).unwrap();
            tally.gitignore_truncated = false;
            let file = IgnoreFile::read(root, &mut tally).unwrap();
            assert!(tally.gitignore_truncated);
            assert!(IgnoreFile::hit(&[file], &root.join("overflow"), false).is_none());
        }
        #[cfg(unix)]
        {
            fs::rename(root.join(".gitignore"), root.join("elsewhere")).unwrap();
            std::os::unix::fs::symlink("elsewhere", root.join(".gitignore")).unwrap();
            assert!(IgnoreFile::read(root, &mut tally).is_none());
        }
    }
}
