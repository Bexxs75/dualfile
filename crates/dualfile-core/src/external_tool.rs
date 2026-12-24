//! User-defined external programs: definition, placeholder expansion and the start itself.
//! No shell is involved; every inserted path stays one argument.
use crate::appenv::{clean_env, EnvPlan};
use crate::helpers::{find_in_dirs, is_executable_file};
use serde::{Deserialize, Serialize};
use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::mpsc::{channel, Receiver};

pub const MAX_TOOLS: usize = 50;
pub const MAX_TOOLS_JSON: usize = 64 * 1024;
const MAX_ARGS: usize = 64;
const MAX_PROGRAM: usize = 4096;
/// Limits of one start: all arguments together, and one argument (Linux `MAX_ARG_STRLEN`).
const MAX_ARGV_BYTES: usize = 2 * 1024 * 1024;
const MAX_ARG_BYTES: usize = 128 * 1024;
const FALLBACK_PATH: &str = "/usr/local/bin:/usr/bin:/bin";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ExternalTool {
    pub id: String,
    pub name: String,
    pub program: String,
    pub args: Vec<String>,
    pub shortcut: String,
}

fn plain(text: &str) -> bool {
    !text.chars().any(char::is_control)
}

impl ExternalTool {
    pub fn is_valid(&self) -> bool {
        let program = &self.program;
        (1..=64).contains(&self.id.len())
            && self
                .id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
            && !self.name.is_empty()
            && self.name == self.name.trim()
            && self.name.chars().count() <= 60
            && plain(&self.name)
            && !program.is_empty()
            && program == program.trim()
            && program.len() <= MAX_PROGRAM
            && plain(program)
            && !program.starts_with('-')
            && (!program.contains('/') || program.starts_with('/') || program.starts_with("~/"))
            && self.args.len() <= MAX_ARGS
            && self.args.iter().all(|arg| plain(arg) && one_list(arg))
            && self.shortcut.len() <= 64
            && plain(&self.shortcut)
    }
}

pub fn valid_tools(tools: &[ExternalTool]) -> bool {
    let mut ids = std::collections::HashSet::new();
    tools.len() <= MAX_TOOLS
        && tools.iter().all(|t| t.is_valid() && ids.insert(&t.id))
        && serde_json::to_vec(tools).is_ok_and(|json| json.len() <= MAX_TOOLS_JSON)
}

/// Loads the list entry by entry; `true` means something was dropped.
pub fn repair_tools(value: serde_json::Value) -> (Vec<ExternalTool>, bool) {
    let serde_json::Value::Array(items) = value else {
        return (Vec::new(), true);
    };
    let mut result = Vec::new();
    let mut repaired = false;
    // Two bytes for the brackets, one more for the comma before every further entry.
    let mut size = 2;
    for item in items {
        let tool = serde_json::from_value::<ExternalTool>(item)
            .ok()
            .filter(|t| t.is_valid() && !result.iter().any(|r: &ExternalTool| r.id == t.id));
        let Some(tool) = tool else {
            repaired = true;
            continue;
        };
        let bytes = serde_json::to_vec(&tool).map_or(usize::MAX, |json| {
            json.len() + usize::from(!result.is_empty())
        });
        if result.len() >= MAX_TOOLS || bytes > MAX_TOOLS_JSON - size {
            repaired = true;
            continue;
        }
        size += bytes;
        result.push(tool);
    }
    (result, repaired)
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub enum Side {
    #[default]
    #[serde(rename = "l")]
    Left,
    #[serde(rename = "r")]
    Right,
    /// The active pane.
    #[serde(rename = "c")]
    Current,
}
impl Side {
    pub fn as_str(self) -> &'static str {
        match self {
            Side::Left => "l",
            Side::Right => "r",
            Side::Current => "c",
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PaneContext {
    pub dir: String,
    pub files: Vec<String>,
    pub dirs: Vec<String>,
}
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolContext {
    pub active: Side,
    pub left: PaneContext,
    pub right: PaneContext,
}
impl ToolContext {
    fn pane(&self, side: Side) -> &PaneContext {
        match (side, self.active) {
            (Side::Right, _) | (Side::Current, Side::Right) => &self.right,
            _ => &self.left,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToolError {
    NoFiles(Side),
    NoDirs(Side),
    NothingSelected(Side),
    NotLocal(Side),
    /// The listing replaced invalid bytes with U+FFFD, so the path may name another file.
    NameUnreadable(Side),
    Missing(Side),
    TooMany,
    NotFound,
    NotExecutable,
    /// A menu entry for a general opener, which may run its command without a question.
    Launcher,
    Start(String),
}
impl ToolError {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::NoFiles(_) => "toolNoFiles",
            Self::NoDirs(_) => "toolNoDirs",
            Self::NothingSelected(_) => "toolNothingSelected",
            Self::NotLocal(_) => "toolNotLocal",
            Self::NameUnreadable(_) => "toolNameUnreadable",
            Self::Missing(_) => "toolMissing",
            Self::TooMany => "toolTooMany",
            Self::NotFound => "toolNotFound",
            Self::NotExecutable => "toolNotExecutable",
            Self::Launcher => "toolLauncher",
            Self::Start(_) => "toolStart",
        }
    }
    pub fn side(&self) -> Option<Side> {
        match self {
            Self::NoFiles(s)
            | Self::NoDirs(s)
            | Self::NothingSelected(s)
            | Self::NotLocal(s)
            | Self::NameUnreadable(s)
            | Self::Missing(s) => Some(*s),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part<'a> {
    Text(&'a str),
    Files(Side),
    Dirs(Side),
    /// Everything selected: folders and files.
    Marked(Side),
    Folder(Side),
}
impl Part<'_> {
    fn is_list(self) -> bool {
        matches!(self, Part::Files(_) | Part::Dirs(_) | Part::Marked(_))
    }
}

/// The placeholder at the start of `text` (which begins with `%`) and its length.
fn placeholder(text: &str) -> Option<(Part<'static>, usize)> {
    let rest = &text[1..];
    if rest.starts_with('%') {
        return Some((Part::Text("%"), 2));
    }
    for (name, make) in [
        ("sd", Part::Dirs as fn(Side) -> Part<'static>),
        ("f", Part::Files),
        ("m", Part::Marked),
        ("d", Part::Folder),
    ] {
        if let Some(side) = rest.strip_prefix(name) {
            let side = match side.as_bytes().first()? {
                b'l' => Side::Left,
                b'r' => Side::Right,
                b'c' => Side::Current,
                _ => return None,
            };
            return Some((make(side), name.len() + 2));
        }
    }
    None
}

/// Splits one argument once; inserted text is never scanned again. Unknown `%x` stays text.
fn parts(arg: &str) -> Vec<Part<'_>> {
    let mut result = Vec::new();
    let (mut start, mut at) = (0, 0);
    while let Some(found) = arg[at..].find('%') {
        let percent = at + found;
        let Some((part, length)) = placeholder(&arg[percent..]) else {
            at = percent + 1;
            continue;
        };
        if start < percent {
            result.push(Part::Text(&arg[start..percent]));
        }
        result.push(part);
        at = percent + length;
        start = at;
    }
    if start < arg.len() {
        result.push(Part::Text(&arg[start..]));
    }
    result
}

/// At most one kind of selection placeholder per argument (it repeats the argument per item).
fn one_list(arg: &str) -> bool {
    let parts = parts(arg);
    let mut lists = parts.iter().filter(|p| p.is_list());
    lists
        .next()
        .is_none_or(|first| lists.all(|other| other == first))
}

/// The files and folders a selection placeholder stands for; both empty for any other part.
fn selected<'a>(part: Part, context: &'a ToolContext) -> (&'a [String], &'a [String]) {
    match part {
        Part::Files(side) => (&context.pane(side).files, &[]),
        Part::Dirs(side) => (&[], &context.pane(side).dirs),
        Part::Marked(side) => (&context.pane(side).files, &context.pane(side).dirs),
        Part::Folder(_) | Part::Text(_) => (&[], &[]),
    }
}

/// Replaces the placeholders. Only locations the arguments really use are checked.
pub fn expand(args: &[String], context: &ToolContext) -> Result<Vec<String>, ToolError> {
    let args: Vec<Vec<Part>> = args.iter().map(|arg| parts(arg)).collect();
    let used = |part: Part| args.iter().flatten().any(|p| *p == part);
    for side in [Side::Left, Side::Current, Side::Right] {
        let marked = used(Part::Marked(side));
        let files = marked || used(Part::Files(side));
        let dirs = marked || used(Part::Dirs(side));
        if !files && !dirs && !used(Part::Folder(side)) {
            continue;
        }
        let pane = context.pane(side);
        if !pane.dir.starts_with('/') {
            return Err(ToolError::NotLocal(side));
        }
        match (files, dirs) {
            (true, true) if pane.files.is_empty() && pane.dirs.is_empty() => {
                return Err(ToolError::NothingSelected(side))
            }
            (true, false) if pane.files.is_empty() => return Err(ToolError::NoFiles(side)),
            (false, true) if pane.dirs.is_empty() => return Err(ToolError::NoDirs(side)),
            _ => {}
        }
        let paths = std::iter::once(&pane.dir)
            .chain(pane.files.iter().filter(|_| files))
            .chain(pane.dirs.iter().filter(|_| dirs));
        for path in paths {
            if !path.starts_with('/') {
                return Err(ToolError::NotLocal(side));
            }
            if path.contains('\u{fffd}') {
                return Err(ToolError::NameUnreadable(side));
            }
            if path.contains('\0')
                || Path::new(path)
                    .components()
                    .any(|c| c == Component::ParentDir)
            {
                return Err(ToolError::Missing(side));
            }
        }
    }

    let mut result = Vec::new();
    let mut total = 0usize;
    let mut push = |parts: &[Part], item: &str| {
        let piece = |part: &Part| -> String {
            match part {
                Part::Text(text) => (*text).to_owned(),
                Part::Folder(side) => context.pane(*side).dir.clone(),
                Part::Files(_) | Part::Dirs(_) | Part::Marked(_) => item.to_owned(),
            }
        };
        let mut arg = String::new();
        for part in parts {
            arg.push_str(&piece(part));
            if arg.len() >= MAX_ARG_BYTES {
                return Err(ToolError::TooMany);
            }
        }
        // Terminating NUL and the pointer count towards the kernel's limit as well.
        total = total.saturating_add(arg.len() + 1 + size_of::<usize>());
        if total > MAX_ARGV_BYTES {
            return Err(ToolError::TooMany);
        }
        result.push(arg);
        Ok(())
    };
    for parts in &args {
        match parts.iter().find(|p| p.is_list()) {
            Some(list) => {
                let (files, dirs) = selected(*list, context);
                // Folders first, like in the list.
                for item in dirs.iter().chain(files) {
                    push(parts, item)?;
                }
            }
            None => push(parts, "")?,
        }
    }
    Ok(result)
}

/// Every inserted path must still exist and be what it was selected as. Links count as their
/// target, a dangling one as a file, like in the listing.
fn check_paths(args: &[String], context: &ToolContext) -> Result<(), ToolError> {
    for part in args.iter().flat_map(|arg| parts(arg)) {
        let (side, (files, dirs)) = match part {
            Part::Files(side) | Part::Dirs(side) | Part::Marked(side) => {
                (side, selected(part, context))
            }
            Part::Folder(side) => {
                let dir = std::slice::from_ref(&context.pane(side).dir);
                (side, (&[][..], dir))
            }
            Part::Text(_) => continue,
        };
        let changed = |path: &String, folder: bool| {
            let path = Path::new(path);
            path.symlink_metadata().is_err() || path.is_dir() != folder
        };
        if files.iter().any(|p| changed(p, false)) || dirs.iter().any(|p| changed(p, true)) {
            return Err(ToolError::Missing(side));
        }
    }
    Ok(())
}

/// `xdg-open` and what it calls on XFCE. Editors and programs meant to start menu entries are not
/// affected.
fn is_general_opener(program: &Path) -> bool {
    let named = |path: &Path| {
        path.file_name()
            .is_some_and(|name| name == "xdg-open" || name == "exo-open")
    };
    named(program) || std::fs::canonicalize(program).is_ok_and(|target| named(&target))
}

/// Whether the arguments pass on a menu entry.
fn passes_launcher(args: &[String], context: &ToolContext) -> bool {
    args.iter()
        .flat_map(|arg| parts(arg))
        .flat_map(|part| selected(part, context).0)
        .any(|file| crate::run_file::is_launcher(Path::new(file)))
}

/// Environment without the AppImage's own paths and without empty or relative search paths:
/// those would make the opened folder a place programs and libraries are loaded from.
fn tool_env(
    vars: impl IntoIterator<Item = (OsString, OsString)>,
    appdir: Option<&OsStr>,
) -> EnvPlan {
    let vars: Vec<_> = vars.into_iter().collect();
    let mut plan = clean_env(vars.iter().cloned(), appdir);
    for key in ["PATH", "LD_LIBRARY_PATH", "LD_PRELOAD", "LD_AUDIT"] {
        let key = OsString::from(key);
        let current = if plan.remove.contains(&key) {
            None
        } else {
            plan.replace
                .get(&key)
                .or_else(|| vars.iter().find(|(k, _)| *k == key).map(|(_, v)| v))
        };
        let kept = current.map(|value| {
            // Unlike PATH, the loader's lists have a second separator.
            let separator = |b: &u8| {
                *b == b':'
                    || *b == b';' && key == "LD_LIBRARY_PATH"
                    || *b == b' ' && key == "LD_PRELOAD"
            };
            // A library without a slash is looked up in the system's folders only.
            let library = key == "LD_PRELOAD" || key == "LD_AUDIT";
            let dirs: Vec<_> = value
                .as_bytes()
                .split(separator)
                .filter(|dir| {
                    dir.starts_with(b"/") || library && !dir.is_empty() && !dir.contains(&b'/')
                })
                .collect();
            OsString::from_vec(dirs.join(&b':'))
        });
        match kept {
            Some(value) if !value.is_empty() => {
                plan.remove.remove(&key);
                plan.replace.insert(key, value);
            }
            _ if key == "PATH" => {
                plan.remove.remove(&key);
                plan.replace.insert(key, FALLBACK_PATH.into());
            }
            _ => {
                plan.replace.remove(&key);
                plan.remove.insert(key);
            }
        }
    }
    plan
}

/// `tool_env` for the environment of this process.
pub(crate) fn tool_env_of_process() -> EnvPlan {
    tool_env(std::env::vars_os(), std::env::var_os("APPDIR").as_deref())
}

fn resolve_program(program: &str, home: &Path, search: &OsStr) -> Result<PathBuf, ToolError> {
    let direct = match program.strip_prefix("~/") {
        Some(rest) => Some(home.join(rest)),
        None => program.starts_with('/').then(|| PathBuf::from(program)),
    };
    let Some(path) = direct else {
        let dirs: Vec<_> = std::env::split_paths(search).collect();
        return find_in_dirs(program, &dirs).ok_or(ToolError::NotFound);
    };
    if is_executable_file(&path) {
        Ok(path)
    } else if path.exists() {
        Err(ToolError::NotExecutable)
    } else {
        Err(ToolError::NotFound)
    }
}

/// Starts the tool and returns at once.
pub fn start(tool: &ExternalTool, context: &ToolContext, home: &Path) -> Result<(), ToolError> {
    let args = expand(&tool.args, context)?;
    check_paths(&tool.args, context)?;
    let env = tool_env_of_process();
    let search = env.replace.get(OsStr::new("PATH")).cloned();
    let program = resolve_program(&tool.program, home, &search.unwrap_or_default())?;
    let folder = Path::new(&context.pane(Side::Current).dir);
    let cwd = if folder.is_absolute() && folder.is_dir() {
        folder
    } else {
        home
    };
    if is_general_opener(&program)
        && (passes_launcher(&tool.args, context)
            || args.iter().any(|arg| {
                let path = arg.strip_prefix("file://").unwrap_or(arg);
                crate::run_file::is_launcher(&cwd.join(path))
            }))
    {
        return Err(ToolError::Launcher);
    }
    let mut command = Command::new(program);
    env.apply(&mut command);
    command.args(args).current_dir(cwd);
    let failed = |error: std::io::Error| match error.kind() {
        std::io::ErrorKind::ArgumentListTooLong => ToolError::TooMany,
        std::io::ErrorKind::PermissionDenied => ToolError::NotExecutable,
        _ => ToolError::Start(error.to_string()),
    };
    // The exit status is ignored: comparison programs regularly end with 1.
    spawn_detached(command).map(drop).map_err(failed)
}

/// Starts `command` in its own process group and without our streams, so it outlives Dualfile.
/// Its own thread starts it and waits for the end, so there is never a process without someone
/// to reap it; the exit status arrives on the returned channel.
/// No `pre_exec` here: std would then use `execvp`, which hands an unknown format to `/bin/sh`.
pub(crate) fn spawn_detached(mut command: Command) -> std::io::Result<Receiver<ExitStatus>> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let (started, result) = channel();
    let (ended, status) = channel();
    std::thread::Builder::new()
        .name("external-tool".into())
        .spawn(move || match command.spawn() {
            Ok(mut child) => {
                let _ = started.send(Ok(()));
                if let Ok(status) = child.wait() {
                    let _ = ended.send(status);
                }
            }
            Err(error) => {
                let _ = started.send(Err(error));
            }
        })?;
    result.recv().map_err(std::io::Error::other)??;
    Ok(status)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::time::{Duration, Instant};

    fn tool(program: &str, args: &[&str]) -> ExternalTool {
        ExternalTool {
            id: "t1".into(),
            name: "Tool".into(),
            program: program.into(),
            args: args.iter().map(|a| (*a).into()).collect(),
            shortcut: String::new(),
        }
    }
    fn pane(dir: &str, files: &[&str], dirs: &[&str]) -> PaneContext {
        let full = |names: &[&str]| names.iter().map(|n| format!("{dir}/{n}")).collect();
        PaneContext {
            dir: dir.into(),
            files: full(files),
            dirs: full(dirs),
        }
    }
    fn context() -> ToolContext {
        ToolContext {
            active: Side::Right,
            left: pane("/l", &["a 1", "%fr"], &["sub"]),
            right: pane("/r", &["b"], &["x", "y"]),
        }
    }
    fn run(args: &[&str], context: &ToolContext) -> Result<Vec<String>, ToolError> {
        let args: Vec<String> = args.iter().map(|a| (*a).into()).collect();
        expand(&args, context)
    }

    #[test]
    fn every_placeholder_inserts_whole_arguments_in_one_pass() {
        let c = context();
        for (arg, expected) in [
            ("%fl", vec!["/l/a 1", "/l/%fr"]),
            ("%fr", vec!["/r/b"]),
            ("%fc", vec!["/r/b"]),
            ("%sdl", vec!["/l/sub"]),
            ("%sdr", vec!["/r/x", "/r/y"]),
            ("%sdc", vec!["/r/x", "/r/y"]),
            ("%ml", vec!["/l/sub", "/l/a 1", "/l/%fr"]),
            ("%mr", vec!["/r/x", "/r/y", "/r/b"]),
            ("%mc", vec!["/r/x", "/r/y", "/r/b"]),
            ("--in=%mr", vec!["--in=/r/x", "--in=/r/y", "--in=/r/b"]),
            ("%%ml %m %mx", vec!["%ml %m %mx"]),
            ("%dl", vec!["/l"]),
            ("%dr", vec!["/r"]),
            ("%dc", vec!["/r"]),
            ("--file=%fl", vec!["--file=/l/a 1", "--file=/l/%fr"]),
            ("%dl:%fr", vec!["/l:/r/b"]),
            ("100%% %x %sq %f %d %", vec!["100% %x %sq %f %d %"]),
            ("%%fl", vec!["%fl"]),
            ("ä%dlö", vec!["ä/lö"]),
            ("", vec![""]),
        ] {
            assert_eq!(run(&[arg], &c).unwrap(), expected, "{arg}");
        }
        let left_active = ToolContext {
            active: Side::Left,
            ..context()
        };
        assert_eq!(run(&["%dc"], &left_active).unwrap(), ["/l"]);
    }

    #[test]
    fn special_names_stay_single_arguments() {
        let names = ["-rf", "a'b\"c", "new\nline", "$(id)", "%dl%%"];
        let c = ToolContext {
            left: pane("/l", &names, &[]),
            ..context()
        };
        let expected: Vec<_> = names.iter().map(|n| format!("/l/{n}")).collect();
        assert_eq!(run(&["%fl"], &c).unwrap(), expected);
    }

    #[test]
    fn empty_selection_and_foreign_places_are_named_only_when_used() {
        let mut c = context();
        c.left = pane("/l", &[], &[]);
        c.right.dir = "sftp:3!/srv".into();
        assert_eq!(run(&["%fl"], &c), Err(ToolError::NoFiles(Side::Left)));
        assert_eq!(run(&["%sdl"], &c), Err(ToolError::NoDirs(Side::Left)));
        assert_eq!(
            run(&["%fl", "%sdl"], &c),
            Err(ToolError::NothingSelected(Side::Left))
        );
        assert_eq!(run(&["%dl"], &c).unwrap(), ["/l"]);
        for dir in [
            "sftp:3!/srv",
            "archive:/a.zip!/",
            "plugin:x!/",
            "trash:",
            "",
        ] {
            c.right.dir = dir.into();
            assert_eq!(run(&["%dc"], &c), Err(ToolError::NotLocal(Side::Current)));
        }
        // One of the two kinds is enough when a tool takes both.
        c.left = pane("/l", &["a"], &[]);
        assert_eq!(run(&["%fl", "%sdl"], &c).unwrap(), ["/l/a"]);
    }

    #[test]
    fn everything_selected_needs_one_local_item_of_either_kind() {
        let mut c = context();
        c.left = pane("/l", &[], &["sub"]);
        assert_eq!(run(&["%ml"], &c).unwrap(), ["/l/sub"]);
        c.left = pane("/l", &["a"], &[]);
        assert_eq!(run(&["%ml", "%mr"], &c).unwrap().len(), 4);
        c.left = pane("/l", &[], &[]);
        let nothing = Err(ToolError::NothingSelected(Side::Left));
        assert_eq!(run(&["%ml"], &c), nothing);
        c.left = pane("/l", &["a"], &["Gr\u{fffd}"]);
        let unreadable = Err(ToolError::NameUnreadable(Side::Left));
        assert_eq!(run(&["%ml"], &c), unreadable);
        c.left = pane("/l", &["a"], &["../etc"]);
        assert_eq!(run(&["%ml"], &c), Err(ToolError::Missing(Side::Left)));
        c.left = pane("sftp:3!/srv", &["a"], &[]);
        assert_eq!(run(&["%ml"], &c), Err(ToolError::NotLocal(Side::Left)));
        assert!(!tool("x", &["%ml%fl"]).is_valid());
        assert!(tool("x", &["%ml", "%mr"]).is_valid());
    }

    #[test]
    fn everything_selected_must_still_be_what_it_was_selected_as() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_str().unwrap();
        std::fs::write(dir.path().join("file"), "").unwrap();
        std::fs::create_dir(dir.path().join("folder")).unwrap();
        let check = |files: &[&str], dirs: &[&str]| {
            let c = ToolContext {
                active: Side::Left,
                left: pane(root, files, dirs),
                ..Default::default()
            };
            check_paths(&["%mc".into()], &c)
        };
        let missing = Err(ToolError::Missing(Side::Current));
        assert_eq!(check(&["file"], &["folder"]), Ok(()));
        assert_eq!(check(&["folder"], &[]), missing);
        assert_eq!(check(&[], &["file"]), missing);
        assert_eq!(check(&["file"], &["gone"]), missing);
    }

    #[test]
    fn ambiguous_or_forged_paths_are_refused() {
        let mut c = context();
        c.left = pane("/l", &["Gr\u{fffd}.jpg"], &[]);
        assert_eq!(
            run(&["%fl"], &c),
            Err(ToolError::NameUnreadable(Side::Left))
        );
        assert!(run(&["%dl"], &c).is_ok());
        for bad in ["../etc", "a\0b"] {
            c.left = pane("/l", &[bad], &[]);
            assert_eq!(run(&["%fl"], &c), Err(ToolError::Missing(Side::Left)));
        }
        c.left.files = vec!["relative".into()];
        assert_eq!(run(&["%fl"], &c), Err(ToolError::NotLocal(Side::Left)));
        // A search tab names real files, but its folder is not one: hits never reach a tool.
        c.left = pane("/l", &["a"], &[]);
        c.left.dir = "search:1".into();
        assert_eq!(run(&["%fl"], &c), Err(ToolError::NotLocal(Side::Left)));
    }

    #[test]
    fn expansion_stops_at_the_size_limits() {
        let mut c = context();
        c.left.files = vec!["/f".into(); 100_000];
        let prefix = "x".repeat(60 * 1024);
        assert_eq!(run(&[&format!("{prefix}%fl")], &c), Err(ToolError::TooMany));
        assert_eq!(run(&["%fl", "%fl"], &c), Err(ToolError::TooMany));
        c.left.files.truncate(1000);
        assert_eq!(run(&["%fl"], &c).unwrap().len(), 1000);
        c.left.dir = format!("/{}", "d".repeat(4000));
        assert_eq!(run(&[&"%dl".repeat(40)], &c), Err(ToolError::TooMany));
    }

    #[test]
    fn definitions_are_validated_and_repaired_entry_by_entry() {
        assert!(tool("bcompare", &["%fl", "%fr"]).is_valid());
        assert!(tool("~/bin/x", &["%fl%fl"]).is_valid());
        for bad in ["", " x", "-x", "./x", "a/b", "x\ny"] {
            assert!(!tool(bad, &[]).is_valid(), "{bad:?}");
        }
        assert!(!tool("x", &["%fl%fr"]).is_valid());
        assert!(!tool("x", &["a\tb"]).is_valid());
        assert!(!tool("x", &["a"; 65]).is_valid());
        let good = serde_json::to_value(tool("x", &["%fc"])).unwrap();
        let other = |id: &str, args: &[&str]| {
            let mut t = tool("x", args);
            t.id = id.into();
            serde_json::to_value(t).unwrap()
        };
        let (tools, repaired) = repair_tools(serde_json::json!([
            good.clone(),
            good,
            other("bad id", &[]),
            7,
            other("t2", &[])
        ]));
        assert!(repaired);
        assert_eq!(
            tools.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
            ["t1", "t2"]
        );
        assert_eq!(repair_tools(serde_json::json!({})), (vec![], true));
        let big = "x".repeat(40 * 1024);
        let (tools, repaired) = repair_tools(serde_json::json!([
            other("a", &[&big]),
            other("b", &[&big])
        ]));
        assert!(repaired && tools.len() == 1 && valid_tools(&tools));
        let many: Vec<_> = (0..60).map(|i| other(&format!("i{i}"), &[])).collect();
        assert_eq!(repair_tools(many.into()).0.len(), MAX_TOOLS);
    }

    #[test]
    fn search_paths_never_contain_the_working_directory() {
        let plan = |vars: &[(&str, &str)], appdir: Option<&str>| {
            tool_env(
                vars.iter().map(|(k, v)| ((*k).into(), (*v).into())),
                appdir.map(OsStr::new),
            )
        };
        let path = |p: &EnvPlan| p.replace[OsStr::new("PATH")].clone();
        for value in ["/usr/bin:", "/usr/bin:.", ":/usr/bin", "rel:/usr/bin"] {
            let result = plan(&[("PATH", value), ("LD_LIBRARY_PATH", ":")], None);
            assert_eq!(path(&result), "/usr/bin", "{value}");
            assert!(result.remove.contains(OsStr::new("LD_LIBRARY_PATH")));
        }
        assert_eq!(path(&plan(&[("PATH", ".")], None)), FALLBACK_PATH);
        assert_eq!(path(&plan(&[], None)), FALLBACK_PATH);
        let result = plan(
            &[
                ("APPDIR", "/tmp/.mount_x"),
                ("PATH", "/tmp/.mount_x/usr/bin:/usr/bin:"),
                ("LD_LIBRARY_PATH", "/tmp/.mount_x/usr/lib::/opt/lib"),
            ],
            Some("/tmp/.mount_x"),
        );
        assert_eq!(path(&result), "/usr/bin");
        assert_eq!(result.replace[OsStr::new("LD_LIBRARY_PATH")], "/opt/lib");
        assert!(result.remove.contains(OsStr::new("APPDIR")));
        // The loader also splits at semicolons.
        let result = plan(&[("LD_LIBRARY_PATH", "/opt/lib;.:/b;;rel;/c")], None);
        assert_eq!(
            result.replace[OsStr::new("LD_LIBRARY_PATH")],
            "/opt/lib:/b:/c"
        );
    }

    #[test]
    fn libraries_are_not_preloaded_from_the_working_directory() {
        for (key, value, kept) in [
            ("LD_PRELOAD", "./lib.so", None),
            ("LD_PRELOAD", "sub/lib.so $ORIGIN/x.so", None),
            ("LD_PRELOAD", "/a.so ./b.so:c.so", Some("/a.so:c.so")),
            ("LD_AUDIT", "./lib.so:/a.so", Some("/a.so")),
            ("LD_AUDIT", "../lib.so", None),
        ] {
            let plan = tool_env([(key.into(), value.into())], None);
            let replaced = plan.replace.get(OsStr::new(key));
            assert_eq!(replaced.map(|v| v.to_str().unwrap()), kept, "{value}");
            assert_eq!(plan.remove.contains(OsStr::new(key)), kept.is_none());
        }
    }

    #[test]
    fn a_list_at_the_exact_size_limit_survives_loading() {
        let mut tools = vec![tool("x", &[""]), tool("x", &[])];
        tools[1].id = "t2".into();
        let size = |t: &[ExternalTool]| serde_json::to_vec(t).unwrap().len();
        tools[0].args[0] = "x".repeat(MAX_TOOLS_JSON - size(&tools));
        assert_eq!(size(&tools), MAX_TOOLS_JSON);
        assert!(valid_tools(&tools));
        let json = serde_json::to_value(&tools).unwrap();
        assert!(repair_tools(json) == (tools.clone(), false));
        tools[0].args[0].push('x');
        assert!(!valid_tools(&tools));
        let (kept, repaired) = repair_tools(serde_json::to_value(&tools).unwrap());
        assert!(repaired && kept.len() == 1);
    }

    #[test]
    fn a_hit_this_user_may_not_run_does_not_hide_a_later_one() {
        let dir = tempfile::tempdir().unwrap();
        let (first, second) = (dir.path().join("1"), dir.path().join("2"));
        for folder in [&first, &second] {
            std::fs::create_dir(folder).unwrap();
            script(&folder.join("run"), "exit 0");
        }
        // Executable for others only, like a foreign file with mode 0700.
        let others = std::fs::Permissions::from_mode(0o611);
        std::fs::set_permissions(first.join("run"), others).unwrap();
        let search = std::env::join_paths([&first, &second]).unwrap();
        assert_eq!(
            resolve_program("run", dir.path(), &search).unwrap(),
            second.join("run")
        );
    }

    #[test]
    fn a_path_that_changed_its_type_is_not_passed_on() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path().to_str().unwrap();
        let link = |target: &str, name: &str| {
            std::os::unix::fs::symlink(dir.path().join(target), dir.path().join(name)).unwrap();
        };
        std::fs::write(dir.path().join("file"), "").unwrap();
        std::fs::create_dir(dir.path().join("folder")).unwrap();
        link("file", "to file");
        link("folder", "to folder");
        link("gone", "dangling");
        let check = |arg: &str, name: &str| {
            let c = ToolContext {
                left: pane(d, &[name], &[name]),
                ..ToolContext::default()
            };
            check_paths(&[arg.into()], &c)
        };
        let missing = Err(ToolError::Missing(Side::Left));
        for (name, is_dir) in [
            ("file", false),
            ("to file", false),
            ("dangling", false),
            ("folder", true),
            ("to folder", true),
        ] {
            let (files, dirs) = (check("%fl", name), check("%sdl", name));
            assert_eq!(
                files,
                if is_dir { missing.clone() } else { Ok(()) },
                "{name}"
            );
            assert_eq!(
                dirs,
                if is_dir { Ok(()) } else { missing.clone() },
                "{name}"
            );
        }
        let c = ToolContext {
            left: pane(&format!("{d}/file"), &[], &[]),
            ..ToolContext::default()
        };
        assert_eq!(check_paths(&["%dl".into()], &c), missing);
    }

    /// Runs in a process of its own: `RUST_MIN_STACK` makes every thread start fail there.
    #[test]
    fn without_a_thread_nothing_is_started_and_nothing_panics() {
        const CHILD: &str = "DUALFILE_TEST_NO_THREADS";
        if let Some(out) = std::env::var_os(CHILD) {
            let t = tool("/bin/touch", &[out.to_str().unwrap()]);
            let result = start(&t, &ToolContext::default(), Path::new("/"));
            assert!(matches!(result, Err(ToolError::Start(_))), "{result:?}");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out");
        let run = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "--test-threads=1", "--nocapture"])
            .arg("external_tool::tests::without_a_thread_nothing_is_started_and_nothing_panics")
            .env(CHILD, &out)
            .env("RUST_MIN_STACK", (1u64 << 60).to_string())
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&run.stdout);
        assert!(run.status.success() && text.contains("1 passed"), "{run:?}");
        std::thread::sleep(Duration::from_millis(200));
        assert!(!out.exists());
    }

    #[test]
    fn programs_must_be_executable_regular_files() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        std::fs::write(home.join("plain"), "x").unwrap();
        std::fs::create_dir(home.join("folder")).unwrap();
        script(&home.join("run me"), "exit 0");
        let find = |p: &str| resolve_program(p, home, home.as_os_str());
        assert_eq!(find("run me").unwrap(), home.join("run me"));
        assert_eq!(find("~/run me").unwrap(), home.join("run me"));
        assert_eq!(find("plain"), Err(ToolError::NotFound));
        assert_eq!(find("folder"), Err(ToolError::NotFound));
        assert_eq!(find("~/plain"), Err(ToolError::NotExecutable));
        assert_eq!(find("~/folder"), Err(ToolError::NotExecutable));
        assert_eq!(find("/no/such/program"), Err(ToolError::NotFound));
        assert_eq!(find("cd"), Err(ToolError::NotFound));
    }

    fn script(path: &Path, body: &str) {
        std::fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    fn wait_for(path: &Path) -> Vec<u8> {
        let end = Instant::now() + Duration::from_secs(10);
        while !path.exists() {
            assert!(Instant::now() < end, "tool did not run");
            std::thread::sleep(Duration::from_millis(10));
        }
        std::fs::read(path).unwrap()
    }

    #[test]
    fn a_started_tool_receives_its_arguments_folder_and_leaves_no_zombie() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let work = root.join("work dir");
        std::fs::create_dir(&work).unwrap();
        for name in ["a b.txt", "-x;$(id).txt"] {
            std::fs::write(work.join(name), "").unwrap();
        }
        // Rename at the end so the reader never sees a half-written file.
        script(
            &root.join("record"),
            "o=\"$1\"; shift; { printf '%s\\0' \"$$\" \"$(pwd -P)\" \"$@\"; } > \"$o.tmp\"; mv \"$o.tmp\" \"$o\"; exit 1",
        );
        let work = std::fs::canonicalize(work).unwrap();
        let w = work.to_str().unwrap();
        let out = root.join("out");
        let c = ToolContext {
            left: pane(w, &["a b.txt", "-x;$(id).txt"], &[]),
            ..ToolContext::default()
        };
        let t = tool("~/record", &[out.to_str().unwrap(), "%fl", "in=%dc"]);
        start(&t, &c, root).unwrap();
        let text = String::from_utf8(wait_for(&out)).unwrap();
        let got: Vec<_> = text.trim_end_matches('\0').split('\0').collect();
        let expected = [
            w.to_owned(),
            format!("{w}/a b.txt"),
            format!("{w}/-x;$(id).txt"),
            format!("in={w}"),
        ];
        assert_eq!(got[1..], expected);
        let end = Instant::now() + Duration::from_secs(10);
        while Path::new("/proc").join(got[0]).exists() {
            assert!(Instant::now() < end, "zombie left");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn a_general_opener_gets_no_menu_entry() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let d = root.to_str().unwrap();
        for name in ["a.DESKTOP", "b.txt"] {
            std::fs::write(root.join(name), "").unwrap();
        }
        std::os::unix::fs::symlink("a.DESKTOP", root.join("c.pdf")).unwrap();
        for program in ["xdg-open", "exo-open", "editor"] {
            script(&root.join(program), "exit 0");
        }
        std::os::unix::fs::symlink("xdg-open", root.join("open")).unwrap();
        let run = |program: &str, arg: &str, files: &[&str]| {
            let c = ToolContext {
                left: pane(d, files, &[]),
                ..ToolContext::default()
            };
            start(&tool(&format!("~/{program}"), &[arg]), &c, root).map_err(|e| e.kind())
        };
        for program in ["xdg-open", "exo-open", "open"] {
            for arg in ["%dc/a.DESKTOP", "%dc/c.pdf", "c.pdf"] {
                assert_eq!(run(program, arg, &[]), Err("toolLauncher"), "{arg}");
            }
            for arg in ["%fc", "%ml", "file://%fl"] {
                for files in [&["a.DESKTOP"][..], &["b.txt", "c.pdf"]] {
                    assert_eq!(run(program, arg, files), Err("toolLauncher"), "{program}");
                }
            }
            assert_eq!(run(program, "%fc", &["b.txt"]), Ok(()));
            // Selected, but not passed on.
            assert_eq!(run(program, "%dc", &["a.DESKTOP"]), Ok(()));
        }
        // An editor, or a program meant to start menu entries, still gets it.
        assert_eq!(run("editor", "%fc", &["a.DESKTOP"]), Ok(()));
    }

    #[test]
    fn a_vanished_file_and_an_invalid_name_are_not_passed_on() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path().to_str().unwrap();
        // Two different files share one displayed name.
        std::fs::write(dir.path().join(OsStr::from_bytes(b"a\xff")), "1").unwrap();
        std::fs::write(dir.path().join("a\u{fffd}"), "2").unwrap();
        let mut c = ToolContext {
            left: pane(d, &["a\u{fffd}"], &[]),
            ..ToolContext::default()
        };
        let t = tool("/bin/true", &["%fl"]);
        assert_eq!(
            start(&t, &c, dir.path()),
            Err(ToolError::NameUnreadable(Side::Left))
        );
        c.left = pane(d, &["gone"], &[]);
        assert_eq!(
            start(&t, &c, dir.path()),
            Err(ToolError::Missing(Side::Left))
        );
    }
}
