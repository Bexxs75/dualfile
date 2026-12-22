use super::*;
use serde_json::{json, to_value};

fn rule() -> SortRule {
    SortRule {
        id: "photos".into(),
        enabled: true,
        name: "Photos".into(),
        when: SortWhen {
            kinds: vec!["image".into()],
            ..Default::default()
        },
        date: DateSource::Exif,
        target: "{YYYY}/{MM}".into(),
    }
}

#[test]
fn rule_without_condition_is_invalid() {
    let mut rule = rule();
    rule.when = SortWhen {
        ignore_case: true,
        ..Default::default()
    };
    assert!(!rule.valid());
}

#[test]
fn sort_rule_limits_and_validation() {
    let mut rule = rule();
    assert!(rule.valid());
    for template in [
        "",
        "/photos",
        "photos/",
        "photos/../media",
        "a/b/c/d/e",
        "a\\b",
    ] {
        rule.target = template.into();
        assert!(!rule.valid(), "{template}");
    }
    rule.target = "{ext}".into();
    rule.when.size_min = Some((1 << 53) + 1);
    assert!(!rule.valid());
    rule.when.size_min = Some(3);
    rule.when.size_max = Some(2);
    assert!(!rule.valid());
    rule.when.size_max = Some(3);
    rule.when.date_from = Some("2100-02-29".into());
    assert!(!rule.valid());
    rule.when.date_from = Some("2000-02-29".into());
    rule.when.date_to = Some("2000-02-29".into());
    assert!(rule.valid());
    rule.when.name_pattern = Some("a/*".into());
    assert!(!rule.valid());
    rule.when.name_pattern = Some("IMG_[0-9]*".into());
    assert!(rule.valid());

    let mut settings = SortSettings::default();
    for index in 0..MAX_SORT_RULES {
        rule.id = index.to_string();
        settings.rules.push(rule.clone());
    }
    assert!(settings.valid());
    settings.rules[0].id = settings.rules[1].id.clone();
    assert!(!settings.valid());
    settings.rules[0].id = "a".repeat(129);
    assert!(!settings.valid());
    settings.rules[0].id = "unique".into();
    settings.rules[0].name = "a".repeat(61);
    assert!(!settings.valid());
    settings.rules[0].name = "Photos".into();
    rule.id = "extra".into();
    settings.rules.push(rule);
    assert!(!settings.valid());
}

#[test]
fn sort_rules_repair_each_rule_independently() {
    let first = rule();
    let mut last = rule();
    last.id = "last".into();
    let mut invalid = to_value(&first).unwrap();
    invalid["unexpected"] = json!(true);
    let (settings, repaired) = SortSettings::repair(json!({
        "rules": [first, invalid, first, last]
    }));
    assert!(repaired);
    assert_eq!(settings.rules, [first, last]);
    assert!(settings.valid());
}

use crate::{
    exclude::{ExclusionSet, ExclusionSettings, ScanRoot},
    filekind::MountTable,
    mediatags::CaptureDate,
    names::NameProfile,
    ops::JobHandle,
    vfs::VPath,
};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, UNIX_EPOCH},
};

struct Tree {
    _temp: tempfile::TempDir,
    source: PathBuf,
    target: PathBuf,
}

impl Tree {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("source");
        let target = temp.path().join("target");
        fs::create_dir(&source).unwrap();
        fs::create_dir(&target).unwrap();
        Self {
            _temp: temp,
            source,
            target,
        }
    }

    fn put(&self, name: &str, content: impl AsRef<[u8]>) {
        fs::write(self.source.join(name), content).unwrap();
    }

    fn request<'a>(&self, rules: &'a [SortRule]) -> SortRequest<'a> {
        SortRequest {
            source_dir: VPath::local(&self.source).unwrap(),
            target_root: VPath::local(&self.target).unwrap(),
            names: None,
            rules,
            exclusions: None,
            exclusion_settings: None,
            mount_info: None,
            require_writable: false,
            profile: NameProfile::Standard,
            mounts: None,
            now: UNIX_EPOCH + Duration::from_secs(1_750_000_000),
        }
    }

    fn plan(&self, rules: &[SortRule]) -> SortPlan {
        plan(&self.request(rules), &JobHandle::silent()).unwrap()
    }

    fn settings_exclusions(&self, settings: &ExclusionSettings) -> ExclusionSet {
        ExclusionSet::compile(
            settings,
            &[ScanRoot::local(&self.source), ScanRoot::local(&self.target)],
        )
        .0
    }
}

fn pictures() -> SortRule {
    SortRule {
        target: "sorted".into(),
        ..rule()
    }
}

#[test]
fn first_matching_rule_wins_and_is_named() {
    let tree = Tree::new();
    tree.put("one.jpg", b"picture");
    let later = SortRule {
        id: "later".into(),
        target: "later".into(),
        ..pictures()
    };
    let plan = tree.plan(&[pictures(), later]);
    assert_eq!(
        plan.rows[0].rule.as_ref().unwrap(),
        &("photos".into(), "Photos".into())
    );
    assert_eq!(plan.rows[0].target_dir.as_deref(), Some("sorted"));
}

#[test]
fn no_fallthrough_to_later_rule_when_date_is_missing() {
    let tree = Tree::new();
    tree.put("one.jpg", b"\xff\xd8\xff\xd9");
    let mounts = MountTable::parse("11 1 0:1 / / rw - ext4 /dev/x rw\n").unwrap();
    let rules = [rule(), pictures()];
    let mut request = tree.request(&rules);
    request.mounts = Some(&mounts);
    let plan = plan(&request, &JobHandle::silent()).unwrap();
    assert_eq!(
        plan.rows[0].outcome,
        Outcome::Unassigned(Reason::DateMissing)
    );
    assert_eq!(plan.rows[0].rule.as_ref().unwrap().0, "photos");
}

#[test]
fn name_pattern_uses_the_shared_glob() {
    let tree = Tree::new();
    for name in ["img_1.jpg", "aimg_1.jpg", "img_1.jpg.bak", "img_b.jpg"] {
        tree.put(name, b"");
    }
    let mut rule = pictures();
    rule.when.name_pattern = Some("IMG_[0-9].JPG".into());
    let check = |rule| {
        tree.plan(&[rule])
            .rows
            .into_iter()
            .filter(|row| row.target_dir.is_some())
            .map(|row| row.name)
            .collect::<Vec<_>>()
    };
    assert!(check(rule.clone()).is_empty());
    rule.when.ignore_case = true;
    assert_eq!(check(rule.clone()), ["img_1.jpg"]);
    rule.when.name_pattern = Some("some/*.jpg".into());
    assert!(!rule.valid());
}

#[test]
fn kind_rule_never_guesses_ambiguous_extension() {
    let tree = Tree::new();
    tree.put("clip.ts", b"");
    let mut rule = pictures();
    rule.when.kinds = vec!["code".into()];
    assert_eq!(
        tree.plan(&[rule]).rows[0].outcome,
        Outcome::Unassigned(Reason::TypeAmbiguous)
    );
}

#[test]
fn size_and_date_bounds_are_inclusive() {
    let tree = Tree::new();
    tree.put("one.jpg", b"123");
    tree.put("two.jpg", b"1234");
    let date = super::date::modified(
        fs::metadata(tree.source.join("one.jpg"))
            .unwrap()
            .modified()
            .ok(),
    )
    .unwrap();
    let mut rule = pictures();
    rule.when.size_min = Some(3);
    rule.when.size_max = Some(3);
    rule.when.date_from = Some(date.clone());
    rule.when.date_to = Some(date);
    let plan = tree.plan(&[rule]);
    assert!(plan.rows[0].target_dir.is_some());
    assert_eq!(plan.rows[1].outcome, Outcome::Unassigned(Reason::NoRule));
}

#[test]
fn conditions_combine_with_and_or() {
    let tree = Tree::new();
    for name in ["IMG.JPG", "IMG.png", "IMG", "IMG.gif", "OTHER.jpg"] {
        tree.put(name, b"");
    }
    let mut rule = pictures();
    rule.when.extensions = vec!["jpg".into(), "PNG".into()];
    rule.when.kinds.push("video".into());
    rule.when.name_pattern = Some("IMG*".into());
    let targets: Vec<_> = tree
        .plan(&[rule])
        .rows
        .into_iter()
        .filter(|row| row.target_dir.is_some())
        .map(|row| row.name)
        .collect();
    assert_eq!(targets, ["IMG.JPG", "IMG.png"]);
}

#[test]
fn exif_date_strict_forms() {
    let now = UNIX_EPOCH + Duration::from_secs(1_750_000_000);
    for (value, expected) in [
        ("2024:03:05 10:00:00", Ok("2024-03-05")),
        ("2024:02:29 23:59:60", Ok("2024-02-29")),
        ("", Err(Reason::DateInvalid)),
        ("0000:00:00 00:00:00", Err(Reason::DateInvalid)),
        ("2024:13:01 10:00:00", Err(Reason::DateInvalid)),
        ("2024:02:30 10:00:00", Err(Reason::DateInvalid)),
        ("1985:03:05 10:00:00", Err(Reason::DateImplausible)),
        ("2027:03:05 10:00:00", Err(Reason::DateImplausible)),
        ("2024:03:05 10:00", Err(Reason::DateInvalid)),
        ("2024-03-05 10:00:00", Err(Reason::DateInvalid)),
    ] {
        assert_eq!(
            super::date::capture(CaptureDate::Found(value.into()), now).as_deref(),
            expected.as_ref().copied(),
            "{value}"
        );
    }
    assert_eq!(
        super::date::capture(CaptureDate::Missing, now),
        Err(Reason::DateMissing)
    );
}

fn tiff_with_date(tag: u16, date: &str) -> Vec<u8> {
    let mut tiff = b"II\x2a\0\x08\0\0\0".to_vec();
    let field = |tag: u16, format: u16, count: u32, offset: u32| {
        let mut bytes = vec![];
        bytes.extend(tag.to_le_bytes());
        bytes.extend(format.to_le_bytes());
        bytes.extend(count.to_le_bytes());
        bytes.extend(offset.to_le_bytes());
        bytes
    };
    tiff.extend(1u16.to_le_bytes());
    if tag == 0x9003 {
        tiff.extend(field(0x8769, 4, 1, 26));
        tiff.extend(0u32.to_le_bytes());
        tiff.extend(1u16.to_le_bytes());
        tiff.extend(field(tag, 2, date.len() as u32 + 1, 44));
    } else {
        tiff.extend(field(tag, 2, date.len() as u32 + 1, 26));
    }
    tiff.extend(0u32.to_le_bytes());
    tiff.extend(date.as_bytes());
    tiff.push(0);
    tiff
}

#[test]
fn exif_uses_only_date_time_original() {
    let tree = Tree::new();
    for (tag, expected) in [(0x0132, None), (0x9003, Some("2024:03:05 10:00:00"))] {
        tree.put("photo.tiff", tiff_with_date(tag, "2024:03:05 10:00:00"));
        let file = fs::File::open(tree.source.join("photo.tiff")).unwrap();
        let actual = crate::mediatags::read_capture_date(&file);
        match (actual, expected) {
            (CaptureDate::Missing, None) => {}
            (CaptureDate::Found(value), Some(expected)) => assert_eq!(value, expected),
            _ => panic!("unexpected EXIF outcome"),
        }
    }
}

#[test]
#[cfg(unix)]
fn exif_never_follows_symlinks() {
    let tree = Tree::new();
    tree.put(
        "original.tiff",
        tiff_with_date(0x9003, "2024:03:05 10:00:00"),
    );
    std::os::unix::fs::symlink(
        tree.source.join("original.tiff"),
        tree.source.join("symlink.tiff"),
    )
    .unwrap();
    let plan = tree.plan(&[rule()]);
    assert_eq!(plan.rows.len(), 1);
    assert_eq!(plan.skipped.links, 1);
}

#[test]
fn exif_skips_oversized_files() {
    let tree = Tree::new();
    let path = tree.source.join("large.jpg");
    fs::File::create(&path)
        .unwrap()
        .set_len((64 << 20) + 1)
        .unwrap();
    assert!(matches!(
        crate::mediatags::read_capture_date(&fs::File::open(path).unwrap()),
        CaptureDate::Unreadable
    ));
}

#[test]
fn exif_not_read_on_network_or_unknown_mount() {
    let tree = Tree::new();
    tree.put("photo.tiff", tiff_with_date(0x9003, "2024:03:05 10:00:00"));
    let rules = [rule()];
    let local = MountTable::parse("11 1 0:1 / / rw - ext4 /dev/x rw\n");
    let network = MountTable::parse("11 1 0:1 / / rw - nfs server:/ rw\n");
    for (mount, target) in [
        (None, None),
        (network.as_ref(), None),
        (local.as_ref(), Some("2024/03")),
    ] {
        let mut request = tree.request(&rules);
        request.mounts = mount;
        let result = plan(&request, &JobHandle::silent()).unwrap();
        assert_eq!(result.rows[0].target_dir.as_deref(), target);
        if target.is_none() {
            assert_eq!(
                result.rows[0].outcome,
                Outcome::Unassigned(Reason::DateUnreadable)
            );
        }
    }
}

#[test]
fn modified_date_applies_the_given_local_offset() {
    let civil = super::date::civil_from_unix;
    assert_eq!(civil(0, -18000), (1969, 12, 31));
    assert_eq!(civil(82_800, 3600), (1970, 1, 2));
    assert_eq!(civil(1_709_164_800, 0), (2024, 2, 29));
    assert_eq!(civil(1_704_063_600, 3600), (2024, 1, 1));
    assert_eq!(super::date::modified(None), None);
    assert_eq!(
        super::date::modified(Some(UNIX_EPOCH - Duration::from_secs(1))),
        None
    );
}

#[test]
fn plan_never_writes() {
    let tree = Tree::new();
    tree.put("one.jpg", b"photo");
    let before = fs::metadata(tree.source.join("one.jpg")).unwrap();
    let rules = [pictures()];
    let mut request = tree.request(&rules);
    let absent = tree.target.join("new");
    request.target_root = VPath::local(&absent).unwrap();
    let plan = plan(&request, &JobHandle::silent()).unwrap();
    assert_eq!(plan.rows.len(), 1);
    assert!(!absent.exists());
    assert_eq!(fs::read(tree.source.join("one.jpg")).unwrap(), b"photo");
    assert_eq!(
        fs::metadata(tree.source.join("one.jpg"))
            .unwrap()
            .modified()
            .unwrap(),
        before.modified().unwrap()
    );
}

#[test]
#[cfg(unix)]
fn plan_lists_only_regular_unexcluded_files() {
    let tree = Tree::new();
    for name in ["a.jpg", ".hidden.jpg", "ignore.jpg", "ignored.tmp"] {
        tree.put(name, b"");
    }
    tree.put(".gitignore", "*.tmp\n");
    fs::create_dir(tree.source.join("folder.jpg")).unwrap();
    std::os::unix::fs::symlink(tree.source.join("a.jpg"), tree.source.join("link.jpg")).unwrap();
    rustix::fs::mknodat(
        rustix::fs::CWD,
        tree.source.join("fifo.jpg"),
        rustix::fs::FileType::Fifo,
        rustix::fs::Mode::RUSR,
        0,
    )
    .unwrap();
    let (settings, _) = ExclusionSettings::repair(json!({
        "rules":[{"id":"test","enabled":true,"scope":"everywhere","kind":{"glob":{"pattern":"ignore.jpg","target":"files","ignore_case":false}},"note":""}],
        "builtin":[], "use_gitignore":true
    }));
    let exclusions = tree.settings_exclusions(&settings);
    let mounts = MountTable::parse("11 1 0:1 / / rw - ext4 /dev/x rw\n").unwrap();
    let rules = [pictures()];
    let mut request = tree.request(&rules);
    request.exclusions = Some(&exclusions);
    request.mounts = Some(&mounts);
    let plan = plan(&request, &JobHandle::silent()).unwrap();
    assert_eq!(
        plan.rows
            .iter()
            .map(|row| row.name.as_str())
            .collect::<Vec<_>>(),
        ["a.jpg"]
    );
    assert_eq!(
        (
            plan.skipped.folders,
            plan.skipped.links,
            plan.skipped.hidden,
            plan.skipped.special,
            plan.skipped.excluded
        ),
        (1, 1, 2, 1, 2)
    );
}

#[test]
fn plan_refuses_project_source_folder() {
    let tree = Tree::new();
    let settings = ExclusionSettings {
        builtin: vec![crate::exclude::BuiltinOverride {
            id: "builtin.blender".into(),
            enabled: true,
            scope: crate::exclude::ExclusionScope::Everywhere,
        }],
        ..Default::default()
    };
    let exclusions = tree.settings_exclusions(&settings);
    let rules = [pictures()];
    let mut request = tree.request(&rules);
    request.exclusions = Some(&exclusions);
    for name in [".git", "x.blend"] {
        tree.put(name, b"marker");
        assert!(
            matches!(plan(&request, &JobHandle::silent()), Err(PlanError::ProjectFolder(label)) if !label.is_empty()),
            "{name}"
        );
        fs::remove_file(tree.source.join(name)).unwrap();
    }
}

#[test]
fn plan_refuses_excluded_target_root() {
    let tree = Tree::new();
    fs::write(tree.target.join(".git"), b"marker").unwrap();
    let exclusions = tree.settings_exclusions(&ExclusionSettings::default());
    let rules = [pictures()];
    let mut request = tree.request(&rules);
    request.exclusions = Some(&exclusions);
    assert!(matches!(
        plan(&request, &JobHandle::silent()),
        Err(PlanError::TargetExcluded)
    ));
}

#[test]
fn plan_refuses_incomplete_or_remote_gitignore() {
    let tree = Tree::new();
    tree.put("one.jpg", b"");
    tree.put(
        ".gitignore",
        format!("{}one.jpg\n", "# repeated\n".repeat(2000)),
    );
    let exclusions = tree.settings_exclusions(&ExclusionSettings {
        use_gitignore: true,
        ..Default::default()
    });
    let rules = [pictures()];
    let mut request = tree.request(&rules);
    request.exclusions = Some(&exclusions);
    let mounts = MountTable::parse("11 1 0:1 / / rw - ext4 /dev/x rw\n");
    for table in [None, mounts.as_ref()] {
        request.mounts = table;
        let plan = plan(&request, &JobHandle::silent()).unwrap();
        assert!(plan.ignore_unverified);
        assert!(plan.rows.is_empty());
    }
}

#[test]
#[cfg(unix)]
fn plan_counts_non_utf8_names_without_merging_keys() {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
    let tree = Tree::new();
    tree.put("x�.jpg", b"literal");
    fs::write(tree.source.join(OsStr::from_bytes(b"x\xff.jpg")), b"raw").unwrap();
    let plan = tree.plan(&[pictures()]);
    assert_eq!(plan.skipped.unrepresentable, 1);
    assert_eq!(plan.rows[0].name, "x�.jpg");
    assert_eq!(plan.rows.len(), 1);
}

#[test]
#[cfg(target_os = "linux")]
fn plan_target_conflicts_block_only_their_row() {
    let tree = Tree::new();
    for name in ["a.jpg", "b.jpg", "c.jpg"] {
        tree.put(name, b"");
    }
    let destination = tree.target.join("sorted");
    fs::create_dir(&destination).unwrap();
    fs::write(destination.join("A.JPG"), b"existing").unwrap();
    fs::create_dir(destination.join("b.jpg")).unwrap();
    let rules = [pictures()];
    let mut request = tree.request(&rules);
    request.profile = NameProfile::Compatible;
    let plan = plan(&request, &JobHandle::silent()).unwrap();
    assert_eq!(plan.rows[0].outcome, Outcome::Blocked(Reason::TargetExists));
    assert_eq!(plan.rows[1].outcome, Outcome::Blocked(Reason::TargetExists));
    assert_eq!(plan.rows[2].outcome, Outcome::Move);
    assert_eq!(
        run(&plan, &["c.jpg".into()], &JobHandle::silent())
            .unwrap()
            .operations
            .done
            .len(),
        1
    );
}

#[test]
#[cfg(target_os = "linux")]
fn plan_blocks_duplicate_compatible_reservations() {
    let tree = Tree::new();
    tree.put("A.jpg", b"");
    tree.put("a.jpg", b"");
    let rules = [pictures()];
    let mut request = tree.request(&rules);
    request.profile = NameProfile::Compatible;
    let plan = plan(&request, &JobHandle::silent()).unwrap();
    assert_eq!(plan.rows[0].outcome, Outcome::Move);
    assert_eq!(
        plan.rows[1].outcome,
        Outcome::Blocked(Reason::DuplicateTarget)
    );
}

#[test]
#[cfg(target_os = "linux")]
fn plan_rows_are_independent() {
    let tree = Tree::new();
    tree.put("a.jpg", b"");
    tree.put("b.jpg", b"");
    let first = SortRule {
        target: "b.jpg".into(),
        when: SortWhen {
            name_pattern: Some("a.jpg".into()),
            ..Default::default()
        },
        ..pictures()
    };
    let rules = [first, pictures()];
    let mut request = tree.request(&rules);
    request.target_root = request.source_dir.clone();
    let plan = plan(&request, &JobHandle::silent()).unwrap();
    assert_eq!(
        plan.rows[0].outcome,
        Outcome::Blocked(Reason::TargetNotFolder)
    );
    assert_eq!(plan.rows[1].outcome, Outcome::Move);
    assert_eq!(
        run(&plan, &["b.jpg".into()], &JobHandle::silent())
            .unwrap()
            .operations
            .done
            .len(),
        1
    );
    assert!(tree.source.join("a.jpg").is_file());
}

#[test]
#[cfg(target_os = "linux")]
fn plan_blocks_cross_mount_without_local_evidence() {
    let tree = Tree::new();
    tree.put("a.jpg", b"");
    let other = Path::new("/dev/shm");
    assert_ne!(
        super::run::mount_id(&tree.target),
        super::run::mount_id(other)
    );
    let rules = [pictures()];
    let mut request = tree.request(&rules);
    request.target_root = VPath::local(other).unwrap();
    let plan = plan(&request, &JobHandle::silent()).unwrap();
    assert_eq!(
        plan.rows[0].outcome,
        Outcome::Blocked(Reason::DifferentDrive)
    );
}

#[test]
fn plan_truncates_at_row_limit() {
    let tree = Tree::new();
    for name in ["1.jpg", "2.jpg", "3.jpg"] {
        tree.put(name, b"");
    }
    let rules = [pictures()];
    let plan =
        super::plan::plan_with_limits(&tree.request(&rules), &JobHandle::silent(), 2, || false)
            .unwrap();
    assert_eq!(plan.rows.len(), 2);
    assert_eq!(plan.truncated, Some(Truncated::Rows));
}

#[test]
fn plan_truncates_at_time_budget() {
    let tree = Tree::new();
    tree.put("one.jpg", b"");
    let rules = [pictures()];
    let plan =
        super::plan::plan_with_limits(&tree.request(&rules), &JobHandle::silent(), 20, || true)
            .unwrap();
    assert!(plan.rows.is_empty());
    assert_eq!(plan.truncated, Some(Truncated::Time));
}

#[test]
#[cfg(target_os = "linux")]
fn run_executes_exactly_the_selected_names() {
    let tree = Tree::new();
    tree.put("a.jpg", b"first");
    tree.put("b.jpg", b"second");
    let untouched = tree.source.join("b.jpg");
    let stamp = fs::metadata(&untouched).unwrap().modified().unwrap();
    let plan = tree.plan(&[pictures()]);
    let report = run(&plan, &["a.jpg".into()], &JobHandle::silent())
        .unwrap()
        .operations;
    assert_eq!(
        report.done,
        [VPath::local(tree.source.join("a.jpg")).unwrap()]
    );
    assert_eq!(
        fs::read(tree.target.join("sorted/a.jpg")).unwrap(),
        b"first"
    );
    assert_eq!(fs::read(&untouched).unwrap(), b"second");
    assert_eq!(fs::metadata(untouched).unwrap().modified().unwrap(), stamp);
}

#[test]
#[cfg(target_os = "linux")]
fn run_rejects_unknown_duplicate_blocked_and_unassigned_names() {
    let tree = Tree::new();
    for name in ["move.jpg", "blocked.jpg", "unassigned.txt"] {
        tree.put(name, b"");
    }
    fs::create_dir(tree.target.join("sorted")).unwrap();
    fs::write(tree.target.join("sorted/blocked.jpg"), b"existing").unwrap();
    let plan = tree.plan(&[pictures()]);
    for names in [
        vec!["unknown.jpg"],
        vec!["move.jpg", "move.jpg"],
        vec!["blocked.jpg"],
        vec!["unassigned.txt"],
    ] {
        assert!(matches!(
            run(
                &plan,
                &names.into_iter().map(str::to_owned).collect::<Vec<_>>(),
                &JobHandle::silent()
            ),
            Err(crate::error::Error::InvalidInput(_))
        ));
    }
    assert!(tree.source.join("move.jpg").exists());
    assert!(!tree.target.join("sorted/move.jpg").exists());
}

#[test]
#[cfg(target_os = "linux")]
fn run_creates_only_needed_folders() {
    let tree = Tree::new();
    tree.put("first.jpg", b"");
    tree.put("second.png", b"");
    let rule = SortRule {
        target: "{ext}/new".into(),
        ..pictures()
    };
    let plan = tree.plan(&[rule]);
    let report = run(&plan, &["first.jpg".into()], &JobHandle::silent())
        .unwrap()
        .operations;
    assert_eq!(report.created_dirs.len(), 2);
    assert!(tree.target.join("jpg/new/first.jpg").exists());
    assert!(!tree.target.join("png").exists());
}

#[test]
#[cfg(target_os = "linux")]
fn run_removes_an_empty_folder_after_a_failed_first_move() {
    let tree = Tree::new();
    tree.put("photo.jpg", b"");
    let plan = tree.plan(&[pictures()]);
    let report = super::run::run_with_hook(
        &plan,
        &["photo.jpg".into()],
        &JobHandle::silent(),
        |_, _| {
            fs::remove_file(tree.source.join("photo.jpg")).unwrap();
        },
    )
    .unwrap();
    assert_eq!(report.reasons[0].1, Reason::SourceMissing);
    assert!(report.operations.done.is_empty());
    assert!(report.operations.created.is_empty());
    assert!(!tree.target.join("sorted").exists());
    assert!(report.operations.created_dirs.is_empty());
}

#[test]
#[cfg(target_os = "linux")]
fn run_retains_a_created_folder_changed_by_another_writer() {
    let tree = Tree::new();
    tree.put("photo.jpg", b"");
    let plan = tree.plan(&[pictures()]);
    let report = super::run::run_with_hook(
        &plan,
        &["photo.jpg".into()],
        &JobHandle::silent(),
        |_, _| {
            fs::remove_file(tree.source.join("photo.jpg")).unwrap();
            fs::write(tree.target.join("sorted/other"), b"keep").unwrap();
        },
    )
    .unwrap();
    assert_eq!(report.operations.warnings[0].1, "cleanupFailed");
    assert!(tree.target.join("sorted/other").is_file());
}

#[test]
#[cfg(target_os = "linux")]
fn run_revalidates_source_size_time_and_identity() {
    let tree = Tree::new();
    for name in [
        "size.jpg",
        "time.jpg",
        "removed.jpg",
        "replaced.jpg",
        "linked.jpg",
        "ok.jpg",
    ] {
        tree.put(name, b"x");
    }
    let plan = tree.plan(&[pictures()]);
    tree.put("size.jpg", b"longer");
    fs::File::open(tree.source.join("time.jpg"))
        .unwrap()
        .set_modified(UNIX_EPOCH + Duration::from_secs(1_600_000_000))
        .unwrap();
    fs::remove_file(tree.source.join("removed.jpg")).unwrap();
    let source = tree.source.join("replaced.jpg");
    let timestamp = fs::metadata(&source).unwrap().modified().unwrap();
    tree.put("replacement", b"y");
    fs::File::open(tree.source.join("replacement"))
        .unwrap()
        .set_modified(timestamp)
        .unwrap();
    fs::rename(tree.source.join("replacement"), source).unwrap();
    fs::remove_file(tree.source.join("linked.jpg")).unwrap();
    std::os::unix::fs::symlink(tree.source.join("ok.jpg"), tree.source.join("linked.jpg")).unwrap();
    let names = plan
        .rows
        .iter()
        .map(|row| row.name.clone())
        .collect::<Vec<_>>();
    let report = run(&plan, &names, &JobHandle::silent()).unwrap();
    assert_eq!(report.reasons.len(), 5);
    assert_eq!(
        report
            .reasons
            .iter()
            .filter(|(_, reason)| *reason == Reason::SourceChanged)
            .count(),
        4
    );
    assert_eq!(
        report
            .reasons
            .iter()
            .filter(|(_, reason)| *reason == Reason::SourceMissing)
            .count(),
        1
    );
    assert_eq!(report.operations.done.len(), 1);
    assert!(tree.target.join("sorted/ok.jpg").is_file());
}

#[test]
#[cfg(target_os = "linux")]
fn run_never_overwrites_a_target_created_after_planning() {
    let tree = Tree::new();
    tree.put("one.jpg", b"source");
    let plan = tree.plan(&[pictures()]);
    fs::create_dir(tree.target.join("sorted")).unwrap();
    let target = tree.target.join("sorted/one.jpg");
    fs::write(&target, b"existing").unwrap();
    let before = fs::metadata(&target).unwrap().modified().unwrap();
    let result = run(&plan, &["one.jpg".into()], &JobHandle::silent()).unwrap();
    assert_eq!(result.reasons[0].1, Reason::TargetExists);
    assert_eq!(fs::read(&target).unwrap(), b"existing");
    assert_eq!(fs::metadata(&target).unwrap().modified().unwrap(), before);
    assert!(tree.source.join("one.jpg").is_file());
}

#[test]
#[cfg(target_os = "linux")]
fn run_rolls_back_directory_exchanged_after_validation() {
    let tree = Tree::new();
    tree.put("photo.jpg", b"photo");
    let plan = tree.plan(&[pictures()]);
    let source = tree.source.join("photo.jpg");
    let report = super::run::run_with_hook(
        &plan,
        &["photo.jpg".into()],
        &JobHandle::silent(),
        |_, after_move| {
            if !after_move {
                fs::rename(&source, tree.source.join("reviewed")).unwrap();
                fs::create_dir(&source).unwrap();
            } else {
                assert!(tree.target.join("sorted/photo.jpg").is_dir());
            }
        },
    )
    .unwrap();
    assert_eq!(report.reasons[0].1, Reason::RolledBack);
    assert!(source.is_dir());
    assert!(!tree.target.join("sorted").exists());
    assert!(report.operations.created.is_empty());
}

#[test]
#[cfg(target_os = "linux")]
fn run_rolls_back_equal_size_and_time_with_different_inode() {
    let tree = Tree::new();
    tree.put("photo.jpg", b"first");
    tree.put("replacement", b"other");
    let source = tree.source.join("photo.jpg");
    fs::File::open(tree.source.join("replacement"))
        .unwrap()
        .set_modified(fs::metadata(&source).unwrap().modified().unwrap())
        .unwrap();
    let plan = tree.plan(&[pictures()]);
    let report = super::run::run_with_hook(
        &plan,
        &["photo.jpg".into()],
        &JobHandle::silent(),
        |_, after_move| {
            if !after_move {
                fs::rename(tree.source.join("replacement"), &source).unwrap();
            }
        },
    )
    .unwrap();
    assert_eq!(report.reasons[0].1, Reason::RolledBack);
    assert_eq!(fs::read(source).unwrap(), b"other");
}

#[test]
#[cfg(target_os = "linux")]
fn run_reports_rollback_failure_and_preserves_both_paths() {
    let tree = Tree::new();
    tree.put("photo.jpg", b"reviewed");
    let plan = tree.plan(&[pictures()]);
    let source = tree.source.join("photo.jpg");
    let report = super::run::run_with_hook(
        &plan,
        &["photo.jpg".into()],
        &JobHandle::silent(),
        |_, after_move| {
            if after_move {
                fs::write(&source, b"collision").unwrap();
            } else {
                fs::rename(&source, tree.source.join("reviewed")).unwrap();
                fs::write(&source, b"replacement").unwrap();
            }
        },
    )
    .unwrap();
    assert_eq!(report.reasons[0].1, Reason::RollbackFailed);
    assert_eq!(report.operations.failed.len(), 1);
    assert!(report.operations.created.is_empty());
    assert_eq!(fs::read(source).unwrap(), b"collision");
    assert_eq!(
        fs::read(tree.target.join("sorted/photo.jpg")).unwrap(),
        b"replacement"
    );
}

#[test]
#[cfg(target_os = "linux")]
fn run_normal_move_records_one_undo_and_restores() {
    let tree = Tree::new();
    tree.put("photo.jpg", b"reviewed");
    let plan = tree.plan(&[pictures()]);
    let job = JobHandle::silent();
    let report = run(&plan, &["photo.jpg".into()], &job).unwrap();
    let journal = crate::undo::UndoJournal::new();
    let (entry, incomplete) = report.record_undo(&journal);
    assert!(!incomplete);
    let id = entry.unwrap().unwrap();
    assert_eq!(journal.list().len(), 1);
    journal.undo(id, &crate::vfs::LocalVfs, &job).unwrap();
    assert_eq!(
        fs::read(tree.source.join("photo.jpg")).unwrap(),
        b"reviewed"
    );
    assert!(!tree.target.join("sorted").exists());
}

#[test]
#[cfg(target_os = "linux")]
fn run_reports_every_row_exactly_once() {
    let tree = Tree::new();
    for name in ["a.jpg", "b.jpg", "c.jpg"] {
        tree.put(name, b"reviewed");
    }
    let plan = tree.plan(&[pictures()]);
    fs::remove_file(tree.source.join("b.jpg")).unwrap();
    let names = plan
        .rows
        .iter()
        .map(|row| row.name.clone())
        .collect::<Vec<_>>();
    let report =
        super::run::run_with_hook(&plan, &names, &JobHandle::silent(), |row, after_move| {
            if row.name == "c.jpg" {
                if after_move {
                    tree.put("c.jpg", b"collision");
                } else {
                    fs::rename(tree.source.join("c.jpg"), tree.source.join("reviewed")).unwrap();
                    tree.put("c.jpg", b"replacement");
                }
            }
        })
        .unwrap()
        .operations;
    assert_eq!(report.done.len(), 1);
    assert_eq!(report.skipped.len(), 1);
    assert_eq!(report.failed.len(), 1);
}

#[test]
#[cfg(target_os = "linux")]
fn run_cancel_leaves_later_rows_unstarted() {
    let tree = Tree::new();
    for name in ["a.jpg", "b.jpg"] {
        tree.put(name, b"reviewed");
    }
    let plan = tree.plan(&[pictures()]);
    let job = JobHandle::silent();
    let report =
        super::run::run_with_hook(&plan, &["b.jpg".into(), "a.jpg".into()], &job, |_, _| {
            job.cancel()
        })
        .unwrap()
        .operations;
    assert!(report.cancelled);
    assert_eq!(
        report.done,
        [VPath::local(tree.source.join("a.jpg")).unwrap()]
    );
    assert!(report.skipped.is_empty());
    assert!(report.failed.is_empty());
    assert!(tree.source.join("b.jpg").is_file());
}

#[test]
fn sort_fixture_matches_core() {
    let fixture: serde_json::Value =
        serde_json::from_str(include_str!("../../../../tests/fixtures/sort-rules.json")).unwrap();
    let rules: Vec<SortRule> = serde_json::from_value(fixture["rules"].clone()).unwrap();
    let tree = Tree::new();
    let files = fixture["files"].as_array().unwrap();
    for file in files {
        let name = file["name"].as_str().unwrap();
        let size = file["size"].as_u64().unwrap();
        let bytes = if let Some(exif) = file["exif"].as_str() {
            tiff_with_date(0x9003, exif)
        } else if name.ends_with("jpg") {
            b"\xff\xd8\xff\xd9".to_vec()
        } else {
            Vec::new()
        };
        tree.put(name, bytes);
        let entry = fs::OpenOptions::new()
            .write(true)
            .open(tree.source.join(name))
            .unwrap();
        entry.set_len(size).unwrap();
        let time = file["modified"].as_i64().unwrap();
        let delta = Duration::from_millis(time.unsigned_abs());
        entry
            .set_modified(if time >= 0 {
                UNIX_EPOCH + delta
            } else {
                UNIX_EPOCH - delta
            })
            .unwrap();
    }
    let mounts = MountTable::parse("11 1 0:1 / / rw - ext4 /dev/x rw\n").unwrap();
    let mut request = tree.request(&rules);
    request.mounts = Some(&mounts);
    request.now = UNIX_EPOCH + Duration::from_millis(fixture["now"].as_u64().unwrap());
    let review = plan(&request, &JobHandle::silent()).unwrap();
    assert_eq!(review.rows.len(), files.len());
    for (row, expected) in review.rows.iter().zip(files) {
        assert_eq!(row.name, expected["name"]);
        assert_eq!(
            json!(row.rule.as_ref().map(|rule| &rule.0)),
            expected["rule"],
            "{}",
            row.name
        );
        assert_eq!(json!(row.target_dir), expected["target"], "{}", row.name);
        let reason = match row.outcome {
            Outcome::Unassigned(reason) => Some(reason),
            _ => None,
        };
        assert_eq!(json!(reason), expected["reason"], "{}", row.name);
    }
}

#[test]
#[cfg(target_os = "linux")]
fn plan_cost_is_linear() {
    let tree = Tree::new();
    for index in 0..50 {
        tree.put(&format!("{index}.jpg"), b"file");
    }
    fs::create_dir(tree.target.join("sorted")).unwrap();
    let mut misses = pictures();
    misses.when.extensions = vec!["png".into()];
    let rules = [misses, pictures()];
    let mut request = tree.request(&rules);
    request.profile = NameProfile::Compatible;
    let review = plan(&request, &JobHandle::silent()).unwrap();
    assert_eq!(review.rows.len(), 50);
    assert_eq!(review.rule_checks, review.rows.len() * rules.len());
    assert_eq!(review.target_lists, 1);
    assert_eq!(review.capture_reads, 0);
}

#[test]
#[cfg(target_os = "linux")]
fn run_rechecks_source_after_pause() {
    let tree = Tree::new();
    tree.put("photo.jpg", b"reviewed");
    let plan = tree.plan(&[pictures()]);
    let job = JobHandle::silent();
    job.pause();
    std::thread::scope(|scope| {
        let handle = scope.spawn(|| run(&plan, &["photo.jpg".into()], &job).unwrap());
        tree.put("photo.jpg", b"updated source");
        job.resume();
        let report = handle.join().unwrap();
        assert_eq!(report.reasons[0].1, Reason::SourceChanged);
        assert!(report.operations.done.is_empty());
    });
}

#[test]
#[cfg(target_os = "linux")]
fn run_does_not_redirect_to_replaced_target_parent() {
    let tree = Tree::new();
    tree.put("photo.jpg", b"reviewed");
    fs::create_dir(tree.target.join("sorted")).unwrap();
    let plan = tree.plan(&[pictures()]);
    let report = super::run::run_with_hook(
        &plan,
        &["photo.jpg".into()],
        &JobHandle::silent(),
        |_, after_move| {
            if !after_move {
                fs::rename(tree.target.join("sorted"), tree.target.join("held")).unwrap();
                fs::create_dir(tree.target.join("sorted")).unwrap();
            }
        },
    )
    .unwrap();
    assert_eq!(report.reasons[0].1, Reason::RolledBack);
    assert_eq!(
        fs::read(tree.source.join("photo.jpg")).unwrap(),
        b"reviewed"
    );
    assert!(!tree.target.join("sorted/photo.jpg").exists());
    assert!(!tree.target.join("held/photo.jpg").exists());
}

#[test]
#[cfg(target_os = "linux")]
fn sort_undo_keeps_other_moves_when_an_early_destination_disappears() {
    let tree = Tree::new();
    tree.put("a.jpg", b"first");
    tree.put("b.jpg", b"second");
    let plan = tree.plan(&[pictures()]);
    let job = JobHandle::silent();
    let report = super::run::run_with_hook(
        &plan,
        &["a.jpg".into(), "b.jpg".into()],
        &job,
        |row, after_move| {
            if row.name == "b.jpg" && !after_move {
                fs::remove_file(tree.target.join("sorted/a.jpg")).unwrap();
            }
        },
    )
    .unwrap();
    assert_eq!(report.operations.done.len(), 2);
    let journal = crate::undo::UndoJournal::new();
    let (entry, incomplete) = report.record_undo(&journal);
    assert!(incomplete);
    let id = entry.unwrap().unwrap();
    assert_eq!(journal.list().len(), 1);
    let result = journal.undo(id, &crate::vfs::LocalVfs, &job).unwrap();
    assert!(result.failed.is_empty());
    assert_eq!(fs::read(tree.source.join("b.jpg")).unwrap(), b"second");
    assert!(!tree.target.join("sorted").exists());
}

#[test]
#[cfg(target_os = "linux")]
fn sort_resolves_linked_roots_once_and_records_real_undo_paths() {
    let tree = Tree::new();
    tree.put("photo.jpg", b"reviewed");
    let alias_dir = tempfile::tempdir().unwrap();
    let alias = alias_dir.path().join("linked-parent");
    std::os::unix::fs::symlink(tree._temp.path(), &alias).unwrap();
    let rules = [pictures()];
    let mut request = tree.request(&rules);
    request.source_dir = VPath::local(alias.join("source")).unwrap();
    request.target_root = VPath::local(alias.join("target")).unwrap();
    let job = JobHandle::silent();
    let plan = plan(&request, &job).unwrap();
    assert_eq!(plan.rows[0].outcome, Outcome::Move);
    let report = run(&plan, &["photo.jpg".into()], &job).unwrap();
    assert_eq!(
        report.operations.done,
        [request.source_dir.join("photo.jpg").unwrap()]
    );
    assert_eq!(
        fs::read(tree.target.join("sorted/photo.jpg")).unwrap(),
        b"reviewed"
    );
    let journal = crate::undo::UndoJournal::new();
    let (entry, incomplete) = report.record_undo(&journal);
    assert!(!incomplete);
    journal
        .undo(entry.unwrap().unwrap(), &crate::vfs::LocalVfs, &job)
        .unwrap();
    assert!(tree.source.join("photo.jpg").is_file());
}

#[test]
#[cfg(target_os = "linux")]
fn sort_blocks_symlinks_below_resolved_target_in_plan_and_run() {
    let tree = Tree::new();
    tree.put("photo.jpg", b"reviewed");
    let reviewed = tree.plan(&[pictures()]);
    let elsewhere = tree._temp.path().join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, tree.target.join("sorted")).unwrap();
    let blocked = tree.plan(&[pictures()]);
    assert_eq!(
        blocked.rows[0].outcome,
        Outcome::Blocked(Reason::TargetSymlink)
    );
    let report = run(&reviewed, &["photo.jpg".into()], &JobHandle::silent()).unwrap();
    assert_eq!(report.reasons[0].1, Reason::TargetSymlink);
    assert!(fs::read_dir(elsewhere).unwrap().next().is_none());
}

#[test]
#[cfg(target_os = "linux")]
fn sort_rejects_replaced_resolved_roots() {
    for replace_source in [false, true] {
        let tree = Tree::new();
        tree.put("photo.jpg", b"reviewed");
        let plan = tree.plan(&[pictures()]);
        let root = if replace_source {
            &tree.source
        } else {
            &tree.target
        };
        fs::rename(root, tree._temp.path().join("old")).unwrap();
        fs::create_dir(root).unwrap();
        let report = run(&plan, &["photo.jpg".into()], &JobHandle::silent()).unwrap();
        assert_eq!(
            report.reasons[0].1,
            if replace_source {
                Reason::SourceChanged
            } else {
                Reason::TargetUnverified
            }
        );
        assert!(report.operations.done.is_empty());
        assert!(!tree.target.join("sorted").exists());
    }
}

#[test]
#[cfg(target_os = "linux")]
fn sort_invalid_row_path_preserves_earlier_move_and_undo() {
    let tree = Tree::new();
    tree.put("a.jpg", b"first");
    tree.put("b.jpg", b"second");
    let mut plan = tree.plan(&[pictures()]);
    plan.rows[1].target_dir = Some("../outside".into());
    let job = JobHandle::silent();
    let report = run(&plan, &["a.jpg".into(), "b.jpg".into()], &job).unwrap();
    assert_eq!(report.operations.done.len(), 1);
    assert_eq!(
        report.operations.failed[0].0,
        plan.source_dir.join("b.jpg").unwrap()
    );
    assert_eq!(report.reasons[0].1, Reason::MoveFailed);
    let journal = crate::undo::UndoJournal::new();
    let (entry, incomplete) = report.record_undo(&journal);
    assert!(!incomplete);
    journal
        .undo(entry.unwrap().unwrap(), &crate::vfs::LocalVfs, &job)
        .unwrap();
    assert!(tree.source.join("a.jpg").is_file());
    assert!(tree.source.join("b.jpg").is_file());
}

#[test]
fn sort_settings_validation_matches_mock_at_whitespace_and_wire_size_boundaries() {
    let fixture: serde_json::Value =
        serde_json::from_str(include_str!("../../../../tests/fixtures/sort-rules.json")).unwrap();
    let cases = &fixture["validation"];
    for case in cases["extensionWhitespace"].as_array().unwrap() {
        let value = case["value"].as_str().unwrap();
        let valid = case["valid"].as_bool().unwrap();
        let mut rule = pictures();
        rule.when.extensions = vec![value.into()];
        assert_eq!(rule.valid(), valid);
        rule.when.extensions.clear();
        rule.target = value.into();
        assert_eq!(rule.valid(), valid);
    }
    let boundary = &cases["jsonBoundary"];
    let count = |key| boundary[key].as_u64().unwrap() as usize;
    let mut settings = SortSettings {
        rules: (0..count("ruleCount"))
            .map(|index| SortRule {
                id: index.to_string(),
                enabled: true,
                name: "Boundary".into(),
                date: DateSource::Modified,
                target: "\u{0002}".repeat(count("targetControls")) + "x",
                when: SortWhen {
                    extensions: vec!["\u{0001}".repeat(16); count("extensionCount")],
                    ..Default::default()
                },
            })
            .collect(),
    };
    for index in 0..count("padding") {
        settings.rules[index % count("ruleCount")].target.push('x');
    }
    assert_eq!(serde_json::to_vec(&settings).unwrap().len(), 64 * 1024);
    assert!(settings.valid());
    settings.rules[0].target.push('x');
    assert!(!settings.valid());
}

mod cross_drive {
    use super::*;
    use crate::sort::{
        journal::TEST_STATE,
        plan::FORCE_COPY,
        transfer::{Stage, FAULT},
    };
    use std::os::unix::fs::{symlink, MetadataExt, PermissionsExt};

    fn setup() -> Tree {
        let tree = Tree::new();
        tree.put("one.jpg", b"original");
        TEST_STATE.with_borrow_mut(|path| *path = Some(tree._temp.path().join("journal")));
        FORCE_COPY.set(true);
        FAULT.set(None);
        tree
    }
    fn reviewed(tree: &Tree, names: Option<Vec<String>>) -> SortPlan {
        let rules = [pictures()];
        let mounts = crate::filekind::MountTable::current().unwrap();
        let mut request = tree.request(&rules);
        request.mounts = Some(&mounts);
        request.names = names;
        let result = plan(&request, &JobHandle::silent()).unwrap();
        assert!(result.rows.iter().all(|r| r.cross_drive));
        result
    }
    fn execute(tree: &Tree) -> SortReport {
        run(
            &reviewed(tree, None),
            &["one.jpg".into()],
            &JobHandle::silent(),
        )
        .unwrap()
    }
    fn invariant(tree: &Tree) {
        let original = |path| fs::read(path).is_ok_and(|bytes| bytes == b"original");
        assert!(
            original(tree.source.join("one.jpg")) || original(tree.target.join("sorted/one.jpg"))
        );
        if let Ok(entries) = fs::read_dir(tree.target.join("sorted")) {
            assert!(!entries
                .flatten()
                .any(|e| e.file_name().to_string_lossy().contains("dualfile-part")));
        }
    }

    thread_local! {static STOP:std::cell::Cell<Stage>=const{std::cell::Cell::new(Stage::Write)};}
    #[test]
    fn cancellation_before_and_after_commit() {
        for stage in [
            Stage::BeforeCopy,
            Stage::Write,
            Stage::Verify,
            Stage::Publish,
            Stage::Remove,
        ] {
            let tree = setup();
            STOP.set(stage);
            FAULT.set(Some(|at, _, _, job| {
                if at == STOP.get() {
                    job.cancel()
                }
                Ok(())
            }));
            let report = execute(&tree);
            invariant(&tree);
            assert!(report.operations.cancelled);
            assert_eq!(
                report.operations.done.len(),
                usize::from(stage == Stage::Remove)
            );
            assert!(interrupted_moves().is_empty());
        }
    }
    #[test]
    fn write_full_disk_rename_and_remove_errors() {
        for stage in [
            Stage::BeforeCopy,
            Stage::Write,
            Stage::Publish,
            Stage::Remove,
        ] {
            let tree = setup();
            STOP.set(stage);
            FAULT.set(Some(|at, _, _, _| {
                if at == STOP.get() {
                    return Err(if at == Stage::BeforeCopy {
                        Reason::NoSpace
                    } else {
                        Reason::MoveFailed
                    });
                }
                Ok(())
            }));
            let report = execute(&tree);
            invariant(&tree);
            assert!(tree.source.join("one.jpg").exists());
            if stage == Stage::Remove {
                assert_eq!(report.reasons[0].1, Reason::SourceRetained);
                assert_eq!(
                    fs::read(tree.target.join("sorted/one.jpg")).unwrap(),
                    b"original"
                );
                let first = interrupted_moves();
                assert_eq!(first.len(), 1);
                assert_eq!(first, interrupted_moves());
            } else {
                assert_eq!(report.operations.failed.len(), 1);
                assert!(interrupted_moves().is_empty());
            }
        }
    }
    #[test]
    fn corrupted_copy_and_concurrent_target() {
        let tree = setup();
        FAULT.set(Some(|stage, _, target, _| {
            if stage == Stage::Verify {
                let temp = fs::read_dir(target.parent().unwrap())
                    .unwrap()
                    .next()
                    .unwrap()
                    .unwrap()
                    .path();
                fs::write(temp, b"corrupt!").unwrap();
            }
            Ok(())
        }));
        assert_eq!(execute(&tree).reasons[0].1, Reason::VerificationFailed);
        invariant(&tree);
        FAULT.set(Some(|stage, _, target, _| {
            if stage == Stage::Publish {
                fs::write(target, b"foreign").unwrap()
            }
            Ok(())
        }));
        assert_eq!(execute(&tree).reasons[0].1, Reason::TargetExists);
        assert_eq!(
            fs::read(tree.target.join("sorted/one.jpg")).unwrap(),
            b"foreign"
        );
        invariant(&tree);
    }
    #[test]
    fn source_changed_during_copy() {
        let tree = setup();
        FAULT.set(Some(|stage, source, _, _| {
            if stage == Stage::Verify {
                fs::write(source, b"new data").unwrap()
            }
            Ok(())
        }));
        assert_eq!(execute(&tree).operations.failed.len(), 1);
        assert_eq!(fs::read(tree.source.join("one.jpg")).unwrap(), b"new data");
        assert!(!tree.target.join("sorted/one.jpg").exists());
    }
    fn interrupt(tree: &Tree) -> (String, PathBuf) {
        FAULT.set(Some(|stage, _, _, _| {
            if stage == Stage::Verify {
                panic!("simulated interruption before publication");
            }
            Ok(())
        }));
        assert!(std::panic::catch_unwind(|| execute(tree)).is_err());
        FAULT.set(None);
        let entries = interrupted_moves();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries, interrupted_moves());
        let id = entries[0].id.clone();
        let temp = tree.target.join(format!("sorted/.dualfile-part-{id}"));
        assert_eq!(fs::read(&temp).unwrap(), b"original");
        (id, temp)
    }

    #[test]
    fn verified_retry_cleans_interruption() {
        let tree = setup();
        let (_, temp) = interrupt(&tree);
        assert_eq!(execute(&tree).operations.done.len(), 1);
        assert!(interrupted_moves().is_empty());
        assert!(!temp.exists());
        assert!(!tree.source.join("one.jpg").exists());
        assert_eq!(
            fs::read(tree.target.join("sorted/one.jpg")).unwrap(),
            b"original"
        );
    }

    fn swap_temp(temp: &Path) {
        // Same owner and mode; the old file stays elsewhere so its inode is not reused.
        fs::rename(temp, temp.with_file_name("set-aside")).unwrap();
        fs::write(temp, b"foreign!").unwrap();
        fs::set_permissions(temp, fs::Permissions::from_mode(0o600)).unwrap();
    }

    #[test]
    fn replaced_temporary_file_survives_discard_and_retry() {
        let tree = setup();
        let (id, temp) = interrupt(&tree);
        swap_temp(&temp);
        assert_eq!(execute(&tree).operations.done.len(), 1);
        assert_eq!(fs::read(&temp).unwrap(), b"foreign!");
        assert_eq!(interrupted_moves().len(), 1, "a retry keeps the entry");
        let kept = discard_interrupted_move(&id).unwrap();
        assert_eq!(kept.as_deref(), Some(&*temp));
        assert_eq!(fs::read(&temp).unwrap(), b"foreign!");
        assert!(interrupted_moves().is_empty());
    }

    #[test]
    fn inode_without_matching_birth_time_is_no_proof() {
        for birth in [json!([1, 2]), json!(null)] {
            let tree = setup();
            let (id, temp) = interrupt(&tree);
            let journal = tree._temp.path().join(format!("journal/{id}.json"));
            let mut record: serde_json::Value =
                serde_json::from_slice(&fs::read(&journal).unwrap()).unwrap();
            record["temporary_id"] = if birth.is_null() {
                birth
            } else {
                json!([fs::metadata(&temp).unwrap().ino(), birth[0], birth[1]])
            };
            fs::write(journal, serde_json::to_vec(&record).unwrap()).unwrap();
            discard_interrupted_move(&id).unwrap();
            assert!(temp.is_file());
            assert!(interrupted_moves().is_empty());
        }
    }

    #[test]
    fn legacy_entry_keeps_the_file_even_when_discarded() {
        let tree = setup();
        let (id, temp) = interrupt(&tree);
        let journal = tree._temp.path().join(format!("journal/{id}.json"));
        // Exactly what versions before source_stamp wrote.
        let legacy = format!(
            r#"{{"both":false,"source":"{}","target":"{}","temporary":"{}"}}"#,
            tree.source.join("one.jpg").display(),
            tree.target.join("sorted/one.jpg").display(),
            temp.display(),
        );
        fs::write(journal, legacy).unwrap();
        assert_eq!(execute(&tree).operations.done.len(), 1);
        assert_eq!(interrupted_moves().len(), 1);
        discard_interrupted_move(&id).unwrap();
        assert!(temp.is_file());
        assert!(interrupted_moves().is_empty());
        assert_eq!(
            fs::read(tree.target.join("sorted/one.jpg")).unwrap(),
            b"original"
        );
    }

    #[test]
    fn active_copy_cannot_be_discarded() {
        let tree = setup();
        FAULT.set(Some(|stage, _, target, _| {
            if stage == Stage::Verify {
                let part = fs::read_dir(target.parent().unwrap())
                    .unwrap()
                    .next()
                    .unwrap()
                    .unwrap();
                let name = part.file_name();
                let id = name
                    .to_str()
                    .unwrap()
                    .strip_prefix(".dualfile-part-")
                    .unwrap();
                assert!(interrupted_moves().is_empty());
                assert!(discard_interrupted_move(id).is_err());
                assert!(part.path().is_file());
            }
            Ok(())
        }));
        assert_eq!(execute(&tree).operations.done.len(), 1);
        assert!(interrupted_moves().is_empty());
    }

    #[test]
    fn failed_verification_does_not_resolve_previous_entry() {
        let tree = setup();
        let (id, temp) = interrupt(&tree);
        FAULT.set(Some(|stage, _, _, _| {
            if stage == Stage::Verify {
                return Err(Reason::VerificationFailed);
            }
            Ok(())
        }));
        assert_eq!(execute(&tree).operations.failed.len(), 1);
        assert_eq!(interrupted_moves()[0].id, id);
        assert!(temp.is_file());
        assert!(tree.source.join("one.jpg").is_file());
    }

    #[test]
    fn retry_after_source_change_preserves_interruption() {
        let tree = setup();
        let (_, temp) = interrupt(&tree);
        // A different size, so the changed source never shares a stamp with the interrupted one.
        tree.put("one.jpg", b"modified later");
        assert_eq!(execute(&tree).operations.done.len(), 1);
        assert_eq!(interrupted_moves().len(), 1);
        assert_eq!(fs::read(temp).unwrap(), b"original");
    }

    #[test]
    fn discard_keeps_source_and_final_target() {
        let tree = setup();
        let (id, temp) = interrupt(&tree);
        let target = tree.target.join("sorted/one.jpg");
        fs::write(&target, b"other").unwrap();
        assert!(discard_interrupted_move(&format!("../{id}")).is_err());
        assert_eq!(discard_interrupted_move(&id).unwrap(), None);
        assert!(interrupted_moves().is_empty());
        assert!(!temp.exists());
        assert_eq!(fs::read(tree.source.join("one.jpg")).unwrap(), b"original");
        assert_eq!(fs::read(target).unwrap(), b"other");
    }

    #[test]
    fn reject_symlink_and_foreign_temporary_path() {
        let tree = setup();
        let (id, temp) = interrupt(&tree);
        let foreign = tree.source.join(temp.file_name().unwrap());
        fs::rename(&temp, &foreign).unwrap();
        symlink(&foreign, &temp).unwrap();
        // Not the file this move created: only the entry goes.
        discard_interrupted_move(&id).unwrap();
        assert!(temp.is_symlink());
        assert_eq!(fs::read(&foreign).unwrap(), b"original");
        let (id, _) = interrupt(&tree);
        let journal = tree._temp.path().join(format!("journal/{id}.json"));
        let mut record: serde_json::Value =
            serde_json::from_slice(&fs::read(&journal).unwrap()).unwrap();
        record["temporary"] = json!(foreign);
        fs::write(journal, serde_json::to_vec(&record).unwrap()).unwrap();
        assert!(discard_interrupted_move(&id).is_err());
        assert_eq!(fs::read(foreign).unwrap(), b"original");
        assert_eq!(interrupted_moves().len(), 1);
    }

    #[test]
    fn tmpfs_below_devtmpfs_is_local_but_unsafe_ancestors_still_block() {
        let tree = setup();
        let dev = tree._temp.path().join("dev");
        fs::create_dir(&dev).unwrap();
        let shm = dev.join("shm");
        fs::rename(&tree.source, &shm).unwrap();
        let tree = Tree {
            source: shm,
            ..tree
        };
        let rules = [pictures()];
        for fs in ["devtmpfs", "nfs", "fuse.blob", "unknownfs"] {
            let mounts = MountTable::parse(&format!(
                "1 0 0:1 / / rw - ext4 root rw\n2 1 0:2 / {} rw - {fs} dev rw\n3 2 0:3 / {} rw - tmpfs shm rw\n",
                dev.display(), tree.source.display()
            )).unwrap();
            let mut request = tree.request(&rules);
            request.mounts = Some(&mounts);
            let plan = plan(&request, &JobHandle::silent()).unwrap();
            let expected = if fs == "devtmpfs" {
                Outcome::Move
            } else {
                Outcome::Blocked(Reason::DifferentDrive)
            };
            assert_eq!(plan.rows[0].outcome, expected);
        }
    }

    #[test]
    fn undo_requires_checksum_and_vacancy() {
        let tree = setup();
        let report = execute(&tree);
        invariant(&tree);
        let history = crate::undo::UndoJournal::new();
        let id = report.record_undo(&history).0.unwrap().unwrap();
        let undo = || {
            history
                .undo(id, &crate::vfs::LocalVfs, &JobHandle::silent())
                .unwrap()
        };
        tree.put("one.jpg", b"occupied");
        assert_eq!(undo().failed[0].1, crate::undo::UndoError::Conflict);
        assert_eq!(fs::read(tree.source.join("one.jpg")).unwrap(), b"occupied");
        fs::remove_file(tree.source.join("one.jpg")).unwrap();
        let target = tree.target.join("sorted/one.jpg");
        let time = target.metadata().unwrap().modified().unwrap();
        for bytes in [b"modified", b"original"] {
            fs::write(&target, bytes).unwrap();
            fs::File::open(&target).unwrap().set_modified(time).unwrap();
            let report = undo();
            if bytes == b"modified" {
                assert_eq!(report.failed[0].1, crate::undo::UndoError::Changed);
                assert!(!tree.source.join("one.jpg").exists());
                assert_eq!(fs::read(&target).unwrap(), bytes);
            } else {
                assert_eq!(report.done.len(), 1)
            }
        }
        invariant(&tree);
        assert!(!target.exists());
    }
    #[test]
    fn selected_folder_keeps_foreign_entries_and_never_follows_links() {
        let tree = setup();
        fs::create_dir(tree.source.join("album")).unwrap();
        symlink("../one.jpg", tree.source.join("album/link.jpg")).unwrap();
        let plan = reviewed(&tree, Some(vec!["album".into()]));
        tree.put("album/foreign", b"leave");
        let report = run(&plan, &["album/link.jpg".into()], &JobHandle::silent()).unwrap();
        assert_eq!(report.operations.done.len(), 1);
        assert_eq!(
            fs::read_link(tree.target.join("sorted/album/link.jpg")).unwrap(),
            Path::new("../one.jpg")
        );
        assert_eq!(
            fs::read(tree.source.join("album/foreign")).unwrap(),
            b"leave"
        );
        invariant(&tree);
    }

    #[test]
    fn actual_mount_round_trip_when_available() {
        use std::os::unix::fs::MetadataExt;
        let mut tree = setup();
        FORCE_COPY.set(false);
        let dir = tempfile::tempdir_in(std::env::current_dir().unwrap()).unwrap();
        if dir.path().metadata().unwrap().dev() == tree.source.metadata().unwrap().dev() {
            return;
        }
        tree.target = dir.path().to_owned();
        let source = tree.source.join("one.jpg");
        let before = source.metadata().unwrap();
        let report = execute(&tree);
        assert_eq!(report.operations.done.len(), 1, "{:?}", report.reasons);
        assert!(!source.exists());
        let target = tree.target.join("sorted/one.jpg");
        assert_eq!(fs::read(&target).unwrap(), b"original");
        assert_eq!(target.metadata().unwrap().mode(), before.mode());
        assert_eq!(
            target.metadata().unwrap().modified().unwrap(),
            before.modified().unwrap()
        );
        let history = crate::undo::UndoJournal::new();
        let id = report.record_undo(&history).0.unwrap().unwrap();
        let undo = history
            .undo(id, &crate::vfs::LocalVfs, &JobHandle::silent())
            .unwrap();
        assert_eq!(undo.done.len(), 1);
        assert!(!target.exists());
        invariant(&tree);
    }

    #[test]
    fn protected_and_special_files_are_blocked() {
        let tree = setup();
        fs::hard_link(tree.source.join("one.jpg"), tree.source.join("two.jpg")).unwrap();
        rustix::fs::mknodat(
            rustix::fs::CWD,
            tree.source.join("pipe.jpg"),
            rustix::fs::FileType::Fifo,
            rustix::fs::Mode::RUSR,
            0,
        )
        .unwrap();
        let plan = reviewed(&tree, None);
        assert_eq!(plan.rows.len(), 3);
        assert!(plan
            .rows
            .iter()
            .all(|row| row.outcome == Outcome::Blocked(Reason::ProtectedObject)));
        invariant(&tree);
    }

    #[test]
    fn empty_verified_subtree_is_restored_by_undo() {
        let tree = setup();
        fs::create_dir_all(tree.source.join("album/day")).unwrap();
        tree.put("album/day/a.jpg", b"photo");
        let plan = reviewed(&tree, Some(vec!["album".into()]));
        let report = run(&plan, &["album/day/a.jpg".into()], &JobHandle::silent()).unwrap();
        assert!(!tree.source.join("album").exists());
        let history = crate::undo::UndoJournal::new();
        let id = report.record_undo(&history).0.unwrap().unwrap();
        let undo = history
            .undo(id, &crate::vfs::LocalVfs, &JobHandle::silent())
            .unwrap();
        assert_eq!(undo.done.len(), 1);
        assert_eq!(
            fs::read(tree.source.join("album/day/a.jpg")).unwrap(),
            b"photo"
        );
    }

    fn mode(path: PathBuf) -> u32 {
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    }
    fn chmod(path: PathBuf, mode: u32) {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    }

    #[test]
    fn folders_keep_their_mode_when_sorted_and_when_undone() {
        let tree = setup();
        fs::create_dir_all(tree.source.join("album/day")).unwrap();
        tree.put("album/day/a.jpg", b"photo");
        chmod(tree.source.join("album"), 0o700);
        chmod(tree.source.join("album/day"), 0o750);
        let plan = reviewed(&tree, Some(vec!["album".into()]));
        let report = run(&plan, &["album/day/a.jpg".into()], &JobHandle::silent()).unwrap();
        assert_eq!(report.operations.done.len(), 1, "{:?}", report.reasons);
        assert_eq!(mode(tree.target.join("sorted/album")), 0o700);
        assert_eq!(mode(tree.target.join("sorted/album/day")), 0o750);
        assert!(!tree.source.join("album").exists());
        let history = crate::undo::UndoJournal::new();
        let id = report.record_undo(&history).0.unwrap().unwrap();
        history
            .undo(id, &crate::vfs::LocalVfs, &JobHandle::silent())
            .unwrap();
        assert_eq!(mode(tree.source.join("album")), 0o700);
        assert_eq!(mode(tree.source.join("album/day")), 0o750);
    }

    #[test]
    fn write_protected_source_folder_is_refused_before_copying() {
        let tree = setup();
        fs::create_dir(tree.source.join("album")).unwrap();
        tree.put("album/a.jpg", b"photo");
        chmod(tree.source.join("album"), 0o500);
        let plan = reviewed(&tree, Some(vec!["album".into()]));
        let report = run(&plan, &["album/a.jpg".into()], &JobHandle::silent()).unwrap();
        chmod(tree.source.join("album"), 0o700);
        assert_eq!(report.reasons[0].1, Reason::SourceReadOnly);
        assert!(!tree.target.join("sorted").exists());
        assert!(tree.source.join("album/a.jpg").exists());
    }

    #[test]
    fn preflight_counts_all_selected_bytes_and_reserve() {
        let tree = setup();
        tree.put("two.jpg", b"second");
        let plan = reviewed(&tree, None);
        super::super::transfer::SPACE.set(Some(super::super::transfer::RESERVE + 13));
        let report = run(
            &plan,
            &["one.jpg".into(), "two.jpg".into()],
            &JobHandle::silent(),
        )
        .unwrap();
        assert_eq!(report.reasons.len(), 2);
        assert!(report.reasons.iter().all(|(_, r)| *r == Reason::NoSpace));
        assert!(!tree.target.join("sorted").exists());
        assert_eq!(fs::read(tree.source.join("two.jpg")).unwrap(), b"second");
        invariant(&tree);
        super::super::transfer::SPACE.set(None);
    }

    #[test]
    fn new_ignore_rules_prevent_copy() {
        let tree = setup();
        let rules = [pictures()];
        let mounts = MountTable::current().unwrap();
        let (settings, _) =
            ExclusionSettings::repair(json!({"rules":[],"builtin":[],"use_gitignore":true}));
        let mut request = tree.request(&rules);
        request.mounts = Some(&mounts);
        request.exclusion_settings = Some(&settings);
        let reviewed = plan(&request, &JobHandle::silent()).unwrap();
        tree.put(".gitignore", b"*.jpg\n".as_slice());
        let report = run(&reviewed, &["one.jpg".into()], &JobHandle::silent()).unwrap();
        assert_eq!(report.reasons[0].1, Reason::Excluded);
        assert!(!tree.target.join("sorted").exists());
        invariant(&tree);
    }

    #[test]
    fn changed_destination_after_publish_keeps_source_and_journal() {
        let tree = setup();
        FAULT.set(Some(|stage, _, target, _| {
            if stage == Stage::Remove {
                fs::write(target, b"foreign change").unwrap()
            }
            Ok(())
        }));
        let report = execute(&tree);
        assert_eq!(report.reasons[0].1, Reason::SourceRetained);
        assert_eq!(interrupted_moves().len(), 1);
        assert_eq!(
            fs::read(tree.target.join("sorted/one.jpg")).unwrap(),
            b"foreign change"
        );
        invariant(&tree);
    }
}
