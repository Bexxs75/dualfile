use super::*;
use std::fs;
fn run(p: &Path) -> DupeResult {
    find_duplicates(
        &[p.to_path_buf()],
        &DupeOptions::default(),
        &JobHandle::silent(),
        &mut |_| {},
    )
    .unwrap()
}
fn put(p: &Path, bytes: &[u8]) {
    fs::write(p, bytes).unwrap();
}
#[test]
fn three_folders_and_reclaimable_sorting() {
    let d = tempfile::tempdir().unwrap();
    for name in ["a", "b", "c"] {
        let p = d.path().join(name);
        fs::create_dir(&p).unwrap();
        put(&p.join("same"), b"identical");
        put(&p.join("tiny"), b"xx");
    }
    let r = run(d.path());
    assert!(!r.incomplete);
    assert_eq!(r.groups.len(), 2);
    assert_eq!(r.groups[0].size, 9);
    assert_eq!(r.groups[0].entries.len(), 3);
    assert_eq!(r.groups[0].reclaimable_bytes, 18);
    assert_eq!(r.groups[1].reclaimable_bytes, 4);
    assert_eq!(
        r.groups[0].hash,
        Sha256::digest(b"identical")
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    );
}
#[test]
fn equal_size_different_content_and_empty_files_excluded() {
    let d = tempfile::tempdir().unwrap();
    for (name, data) in [("a", "abc"), ("b", "abd"), ("e1", ""), ("e2", "")] {
        put(&d.path().join(name), data.as_bytes());
    }
    assert!(run(d.path()).groups.is_empty());
    let r = find_duplicates(
        &[d.path().to_path_buf()],
        &DupeOptions {
            min_size: 0,
            ..Default::default()
        },
        &JobHandle::silent(),
        &mut |_| {},
    )
    .unwrap();
    assert!(r.groups.is_empty());
}
#[test]
fn same_prefix_different_end_and_large_different_middle() {
    for (size, difference, expected_full) in [
        (128 << 10, (128 << 10) - 1, false),
        (2 << 20, 1 << 20, false),
        (2 << 20, 256 << 10, true),
        (2 << 20, (2 << 20) - 1, false),
    ] {
        let d = tempfile::tempdir().unwrap();
        let mut data = vec![42; size];
        put(&d.path().join("a"), &data);
        data[difference] = 43;
        put(&d.path().join("b"), &data);
        let mut full_bytes = 0;
        let r = find_duplicates(
            &[d.path().to_path_buf()],
            &DupeOptions::default(),
            &JobHandle::silent(),
            &mut |p| {
                if p.stage == DupeStage::FullHash {
                    full_bytes = p.total.unwrap();
                }
            },
        )
        .unwrap();
        assert!(r.groups.is_empty());
        assert_eq!(full_bytes > 0, expected_full);
    }
}
#[cfg(unix)]
#[test]
fn hardlinks_and_overlapping_roots_are_one_entry_and_symlinks_excluded() {
    use std::os::unix::fs::symlink;
    let d = tempfile::tempdir().unwrap();
    put(&d.path().join("a"), b"same");
    fs::hard_link(d.path().join("a"), d.path().join("alias")).unwrap();
    symlink("a", d.path().join("sym")).unwrap();
    symlink(d.path(), d.path().join("loop")).unwrap();
    assert!(run(d.path()).groups.is_empty());
    put(&d.path().join("b"), b"same");
    let r = find_duplicates(
        &[
            d.path().to_path_buf(),
            d.path().to_path_buf(),
            d.path().join("a"),
        ],
        &DupeOptions::default(),
        &JobHandle::silent(),
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(r.groups.len(), 1);
    let g = &r.groups[0];
    assert_eq!(g.reclaimable_bytes, 4);
    assert_eq!(g.entries.len(), 2);
    assert_eq!(g.entries[0].path, d.path().join("a"));
    assert_eq!(g.entries[0].linked_paths, [d.path().join("alias")]);
    assert_eq!(g.entries[0].hard_links, 2);
}
#[test]
fn modifications_during_each_hash_stage_are_discarded() {
    for stage in [DupeStage::PartialHash, DupeStage::FullHash] {
        let d = tempfile::tempdir().unwrap();
        let a = d.path().join("a");
        let b = d.path().join("b");
        put(&a, &vec![0; 256 << 10]);
        put(&b, &vec![0; 256 << 10]);
        let mut changed = false;
        let mut start = None;
        let r = find_duplicates(
            &[d.path().to_path_buf()],
            &DupeOptions::default(),
            &JobHandle::silent(),
            &mut |p| {
                if p.stage == stage {
                    let initial = *start.get_or_insert(p.bytes_read);
                    if !changed && p.bytes_read > initial {
                        changed = true;
                        put(&a, b"changed");
                        put(&b, b"changed");
                    }
                }
            },
        )
        .unwrap();
        assert!(changed);
        assert!(r.groups.is_empty());
        assert!(r.incomplete);
        assert!(r.skipped.iter().any(|(_, e)| *e == ScanIssue::Changed));
    }
}
#[test]
fn same_size_mtime_change_is_rejected() {
    let d = tempfile::tempdir().unwrap();
    let a = d.path().join("a");
    let b = d.path().join("b");
    put(&a, b"aaaa");
    put(&b, b"aaaa");
    let mut changed = false;
    let r = find_duplicates(
        &[d.path().to_path_buf()],
        &DupeOptions::default(),
        &JobHandle::silent(),
        &mut |p| {
            if p.stage == DupeStage::PartialHash && p.bytes_read > 0 && !changed {
                changed = true;
                for file in [&a, &b] {
                    fs::File::options()
                        .write(true)
                        .open(file)
                        .unwrap()
                        .set_modified(std::time::UNIX_EPOCH)
                        .unwrap();
                }
            }
        },
    )
    .unwrap();
    assert!(r.groups.is_empty());
    assert!(r.skipped.iter().any(|(_, e)| *e == ScanIssue::Changed));
}
#[test]
fn cancellation_in_enumeration_and_hashing() {
    for stage in [DupeStage::Size, DupeStage::PartialHash, DupeStage::FullHash] {
        let d = tempfile::tempdir().unwrap();
        put(&d.path().join("a"), &vec![0; 128 << 10]);
        put(&d.path().join("b"), &vec![0; 128 << 10]);
        let job = JobHandle::silent();
        let r = find_duplicates(
            &[d.path().to_path_buf()],
            &DupeOptions::default(),
            &job,
            &mut |p| {
                if p.stage == stage && (stage == DupeStage::Size || p.bytes_read > 0) {
                    job.cancel();
                }
            },
        )
        .unwrap();
        assert!(r.cancelled && r.incomplete);
    }
}
#[test]
fn file_read_error_is_reported_and_other_candidates_survive() {
    let d = tempfile::tempdir().unwrap();
    for n in ["a", "b", "c"] {
        put(&d.path().join(n), b"same");
    }
    let mut removed = false;
    let r = find_duplicates(
        &[d.path().to_path_buf()],
        &DupeOptions::default(),
        &JobHandle::silent(),
        &mut |p| {
            if p.stage == DupeStage::PartialHash && !removed {
                removed = true;
                fs::remove_file(d.path().join("a")).unwrap();
            }
        },
    )
    .unwrap();
    assert!(r.incomplete);
    assert_eq!(r.groups.len(), 1);
    assert_eq!(r.groups[0].entries.len(), 2);
    assert_eq!(r.skipped[0].1, ScanIssue::Io(std::io::ErrorKind::NotFound));
}
#[test]
fn budget_depth_minimum_and_error_cap() {
    let d = tempfile::tempdir().unwrap();
    put(&d.path().join("a"), b"x");
    put(&d.path().join("b"), b"x");
    for opts in [
        DupeOptions {
            max_entries: 1,
            ..Default::default()
        },
        DupeOptions {
            max_depth: 0,
            ..Default::default()
        },
    ] {
        let r = find_duplicates(
            &[d.path().to_path_buf()],
            &opts,
            &JobHandle::silent(),
            &mut |_| {},
        )
        .unwrap();
        assert!(r.incomplete);
    }
    let r = find_duplicates(
        &[d.path().to_path_buf()],
        &DupeOptions {
            min_size: 2,
            ..Default::default()
        },
        &JobHandle::silent(),
        &mut |_| {},
    )
    .unwrap();
    assert!(r.groups.is_empty());
    let roots: Vec<_> = (0..250).map(|i| d.path().join(i.to_string())).collect();
    let r = find_duplicates(
        &roots,
        &DupeOptions::default(),
        &JobHandle::silent(),
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(r.skipped_count, 250);
    assert_eq!(r.skipped.len(), 200);
}
#[test]
fn progress_has_all_stages_and_exact_hash_counts() {
    let d = tempfile::tempdir().unwrap();
    put(&d.path().join("a"), b"same");
    put(&d.path().join("b"), b"same");
    let mut events = Vec::new();
    let r = find_duplicates(
        &[d.path().to_path_buf()],
        &DupeOptions::default(),
        &JobHandle::silent(),
        &mut |p| events.push(p),
    )
    .unwrap();
    assert!(events
        .iter()
        .any(|p| p.stage == DupeStage::Size && p.total.is_none()));
    for stage in [DupeStage::PartialHash, DupeStage::FullHash] {
        assert!(events
            .iter()
            .any(|p| p.stage == stage && p.done == 2 && p.total == Some(2)));
    }
    assert!(events
        .windows(2)
        .all(|p| p[0].bytes_read <= p[1].bytes_read));
    assert_eq!(r.bytes_read, 16);
}
#[test]
fn keep_rules_ties_unknown_dates_and_alias_folder() {
    let entry = |p: &str, seconds| DupeEntry {
        path: p.into(),
        linked_paths: vec![],
        modified: Some(std::time::UNIX_EPOCH + std::time::Duration::from_secs(seconds)),
        hard_links: 1,
    };
    let mut g = DupeGroup {
        hash: String::new(),
        size: 1,
        reclaimable_bytes: 2,
        entries: vec![entry("/z/long", 1), entry("/a/long", 1), entry("/b/x", 2)],
    };
    for (rule, expected) in [
        (KeepRule::Oldest, "/a/long"),
        (KeepRule::Newest, "/b/x"),
        (KeepRule::ShortestPath, "/b/x"),
        (KeepRule::InFolder("/z".into()), "/z/long"),
        (KeepRule::InFolder("/none".into()), "/a/long"),
    ] {
        let s = suggest_keep(&g, rule).unwrap();
        assert_eq!(s.keep.path, Path::new(expected));
        assert_eq!(s.redundant.len(), 2);
    }
    g.entries[0].linked_paths.push("/preferred/alias".into());
    assert_eq!(
        suggest_keep(&g, KeepRule::InFolder("/preferred".into()))
            .unwrap()
            .keep
            .path,
        Path::new("/z/long")
    );
    for e in &mut g.entries {
        e.modified = None;
    }
    for rule in [KeepRule::Oldest, KeepRule::Newest] {
        assert_eq!(
            suggest_keep(&g, rule).unwrap().keep.path,
            Path::new("/a/long")
        );
    }
    g.entries[0].modified = Some(std::time::UNIX_EPOCH);
    for rule in [KeepRule::Oldest, KeepRule::Newest] {
        assert_eq!(
            suggest_keep(&g, rule).unwrap().keep.path,
            Path::new("/z/long")
        );
    }
    g.entries = vec![entry("/z/x", 2), entry("/a/x", 2)];
    for rule in [
        KeepRule::Oldest,
        KeepRule::Newest,
        KeepRule::ShortestPath,
        KeepRule::InFolder("/".into()),
    ] {
        assert_eq!(suggest_keep(&g, rule).unwrap().keep.path, Path::new("/a/x"));
    }
    g.entries.clear();
    assert!(suggest_keep(&g, KeepRule::Oldest).is_none());
}
#[cfg(unix)]
#[test]
fn replacing_parent_with_symlink_during_hash_does_not_escape() {
    use std::os::unix::fs::symlink;
    let d = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let sub = d.path().join("sub");
    fs::create_dir(&sub).unwrap();
    for n in ["a", "b"] {
        put(&sub.join(n), b"same");
        put(&outside.path().join(n), b"same");
    }
    let mut swapped = false;
    let r = find_duplicates(
        &[d.path().to_path_buf()],
        &DupeOptions::default(),
        &JobHandle::silent(),
        &mut |p| {
            if p.stage == DupeStage::PartialHash && !swapped {
                swapped = true;
                fs::rename(&sub, d.path().join("old")).unwrap();
                symlink(outside.path(), &sub).unwrap();
            }
        },
    )
    .unwrap();
    assert!(r.groups.is_empty());
    assert_eq!(r.bytes_read, 0);
    assert!(r.incomplete);
}

#[cfg(unix)]
#[test]
fn fifo_is_not_opened_and_unreadable_file_is_skipped() {
    use std::os::unix::fs::PermissionsExt;
    let d = tempfile::tempdir().unwrap();
    rustix::fs::mknodat(
        rustix::fs::CWD,
        d.path().join("pipe"),
        rustix::fs::FileType::Fifo,
        rustix::fs::Mode::from_raw_mode(0o600),
        0,
    )
    .unwrap();
    let r = run(d.path());
    assert!(r.groups.is_empty());
    assert_eq!(r.bytes_read, 0);
    if rustix::process::geteuid().is_root() {
        return;
    }
    let locked = d.path().join("locked");
    put(&locked, b"same");
    put(&d.path().join("readable"), b"same");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o0)).unwrap();
    let r = run(d.path());
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o600)).unwrap();
    assert!(r.incomplete);
    assert!(r.groups.is_empty());
    assert!(r
        .skipped
        .iter()
        .any(|(_, kind)| *kind == ScanIssue::Io(std::io::ErrorKind::PermissionDenied)));
}

#[test]
fn sample_ranges_and_size_prefix_at_threshold() {
    for size in [0, 1, (256 << 10) - 1, 256 << 10, (256 << 10) + 1, 2 << 20] {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("sample");
        let data: Vec<u8> = (0..size).map(|i| (i % 251) as u8).collect();
        put(&path, &data);
        let candidate = Candidate {
            meta: scan_fs::metadata(&path).unwrap(),
            entry: DupeEntry {
                path,
                linked_paths: vec![],
                modified: None,
                hard_links: 1,
            },
        };
        let mut bytes = 0;
        let hash = hash_file(&candidate, false, &JobHandle::silent(), &mut |n| bytes += n).unwrap();
        let mut expected = Sha256::new();
        expected.update((size as u64).to_le_bytes());
        if size <= 256 << 10 {
            expected.update(&data);
            assert_eq!(bytes, size as u64);
        } else {
            let chunk = 64 << 10;
            let middle = (size - chunk) / 2;
            expected.update(&data[..chunk]);
            expected.update(&data[middle..middle + chunk]);
            expected.update(&data[size - chunk..]);
            assert_eq!(bytes, 3 * chunk as u64);
        }
        assert_eq!(
            hash,
            expected
                .finalize()
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>()
        );
    }
}

#[test]
fn disappearing_during_full_hash_is_not_confirmed() {
    let d = tempfile::tempdir().unwrap();
    for name in ["a", "b"] {
        put(&d.path().join(name), &vec![42; 512 << 10]);
    }
    let mut removed = false;
    let result = find_duplicates(
        &[d.path().to_path_buf()],
        &DupeOptions::default(),
        &JobHandle::silent(),
        &mut |p| {
            if p.stage == DupeStage::FullHash && !removed {
                removed = true;
                fs::remove_file(d.path().join("a")).unwrap();
            }
        },
    )
    .unwrap();
    assert!(removed);
    assert!(result.groups.is_empty());
    assert!(result.incomplete);
    assert_eq!(
        result.skipped[0].1,
        ScanIssue::Io(std::io::ErrorKind::NotFound)
    );
}

#[test]
fn matching_samples_still_read_entire_files_before_returning_groups() {
    let d = tempfile::tempdir().unwrap();
    let data = vec![42; 512 << 10];
    for name in ["a", "b"] {
        put(&d.path().join(name), &data);
    }
    let result = run(d.path());
    assert_eq!(result.groups.len(), 1);
    assert_eq!(
        result.groups[0].hash,
        Sha256::digest(&data)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    );
    assert_eq!(
        result.bytes_read,
        2 * (((3 * 64) << 10) + data.len() as u64)
    );
}

fn with_exclusions(
    root: &Path,
    settings: crate::exclude::ExclusionSettings,
    mut options: DupeOptions,
) -> DupeResult {
    use crate::exclude::{ExclusionSet, ScanRoot};
    options.exclusions = Some(
        ExclusionSet::compile(&settings, &[ScanRoot::local(root)])
            .0
            .into(),
    );
    find_duplicates(
        &[root.to_path_buf()],
        &options,
        &JobHandle::silent(),
        &mut |_| {},
    )
    .unwrap()
}

#[test]
fn excluded_folder_hides_copy_without_incomplete() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir(root.join("node_modules")).unwrap();
    put(&root.join("a"), b"same");
    put(&root.join("node_modules/b"), b"same");
    let result = with_exclusions(
        root,
        Default::default(),
        DupeOptions {
            max_entries: 2,
            ..Default::default()
        },
    );
    assert!(result.groups.is_empty());
    assert!(!result.incomplete);
    assert_eq!(result.exclusions.skipped, 1);
    assert_eq!(
        result.exclusions.by_rule.get("builtin.node-modules"),
        Some(&1)
    );
    assert_eq!(run(root).groups.len(), 1);
}

#[test]
fn root_is_never_excluded() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("node_modules");
    fs::create_dir_all(root.join(".git")).unwrap();
    put(&root.join("a"), b"same");
    put(&root.join(".git/b"), b"same");
    let result = with_exclusions(&root, Default::default(), Default::default());
    assert_eq!(result.groups.len(), 1);
    assert_eq!(result.exclusions.skipped, 0);
}

#[test]
fn include_projects_overrides_markers_only() {
    let dir = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(dir.path()).unwrap();
    for dir in ["one", "two"] {
        fs::create_dir_all(root.join(dir).join(".git")).unwrap();
        fs::create_dir_all(root.join(dir).join("node_modules")).unwrap();
        put(&root.join(dir).join("visible"), b"same");
        put(&root.join(dir).join("node_modules/hidden"), b"same");
    }
    put(&root.join("a"), b"same");
    let result = with_exclusions(
        &root,
        Default::default(),
        DupeOptions {
            include_projects: vec![root.join("one"), root.parent().unwrap().to_path_buf()],
            ..Default::default()
        },
    );
    let group = &result.groups[0];
    assert_eq!(group.entries.len(), 2);
    assert!(group
        .entries
        .iter()
        .any(|entry| entry.path.ends_with("one/visible")));
    assert_eq!(result.exclusions.projects.len(), 1);
    assert!(result.exclusions.projects[0].path.ends_with("/two"));
    assert_eq!(result.exclusions.by_rule["builtin.node-modules"], 1);
}

#[cfg(unix)]
#[test]
fn symlink_root_uses_lexical_place() {
    use crate::exclude::*;
    let dir = tempfile::tempdir().unwrap();
    let actual = dir.path().join("real");
    fs::create_dir(&actual).unwrap();
    put(&actual.join("skip.tmp"), b"skip");
    let alias = dir.path().join("alias");
    std::os::unix::fs::symlink(&actual, &alias).unwrap();
    let settings = ExclusionSettings {
        rules: vec![ExclusionRule {
            id: "alias".into(),
            enabled: true,
            scope: ExclusionScope::Place(alias.display().to_string()),
            kind: RuleKind::Glob {
                pattern: "*.tmp".into(),
                target: Target::Files,
                ignore_case: false,
            },
            note: String::new(),
        }],
        ..Default::default()
    };
    let (_, preview) = ExclusionSet::compile(&settings, &[ScanRoot::local(&alias)]);
    let result = with_exclusions(&alias, settings, Default::default());
    assert_eq!(result.exclusions.rules_active, preview.active);
    assert_eq!(result.exclusions.by_rule["alias"], 1);
}

#[test]
fn overlapping_scan_roots_count_each_logical_exclusion_once() {
    use crate::exclude::{ExclusionSet, ScanRoot};
    let dir = tempfile::tempdir().unwrap();
    let outer = dir.path();
    let inner = outer.join("inner");
    fs::create_dir_all(inner.join("project/.git")).unwrap();
    fs::create_dir_all(inner.join("node_modules")).unwrap();
    let roots = vec![outer.to_path_buf(), inner];
    let (exclusions, _) = ExclusionSet::compile(
        &Default::default(),
        &roots
            .iter()
            .map(|root| ScanRoot::local(root))
            .collect::<Vec<_>>(),
    );
    let result = find_duplicates(
        &roots,
        &DupeOptions {
            exclusions: Some(exclusions.into()),
            ..Default::default()
        },
        &JobHandle::silent(),
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(result.exclusions.skipped, 2);
    assert_eq!(result.exclusions.by_rule["builtin.git"], 1);
    assert_eq!(result.exclusions.by_rule["builtin.node-modules"], 1);
    assert_eq!(result.exclusions.projects.len(), 1);
}

#[test]
fn gitignore_negation_cannot_reinclude_a_child_of_pruned_folder() {
    use crate::exclude::{ExclusionSet, ExclusionSettings, ScanRoot};
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("pruned")).unwrap();
    put(&dir.path().join("pruned/keep.txt"), b"same");
    put(&dir.path().join("visible.txt"), b"same");
    put(
        &dir.path().join(".gitignore"),
        b"pruned/\n!pruned/keep.txt\n",
    );
    let (exclusions, _) = ExclusionSet::compile(
        &ExclusionSettings {
            use_gitignore: true,
            ..Default::default()
        },
        &[ScanRoot::local(dir.path())],
    );
    let result = find_duplicates(
        &[dir.path().into()],
        &DupeOptions {
            exclusions: Some(exclusions.into()),
            ..Default::default()
        },
        &JobHandle::silent(),
        &mut |_| {},
    )
    .unwrap();
    assert!(!result.incomplete);
    assert_eq!(result.exclusions.by_rule["gitignore"], 1);
    assert!(result.groups.is_empty());
}

#[test]
fn kind_filter_limits_candidates_without_incomplete() {
    let dir = tempfile::tempdir().unwrap();
    for (name, data) in [
        ("a.mp4", b"video"),
        ("b.mp4", b"video"),
        ("a.txt", b"other"),
        ("b.txt", b"other"),
    ] {
        put(&dir.path().join(name), data);
    }
    assert_eq!(run(dir.path()).groups.len(), 2);
    let options = DupeOptions {
        kinds: vec![FileKind::Video],
        max_entries: 3,
        ..Default::default()
    };
    let roots = [dir.path().to_path_buf()];
    let scan = || find_duplicates(&roots, &options, &JobHandle::silent(), &mut |_| {}).unwrap();
    let result = scan();
    assert!(!result.incomplete);
    assert_eq!(result.groups.len(), 1);
    assert_eq!(result.kind_filter.skipped, 2);
    assert_eq!(result.kind_filter.sniffed, 0);
    fs::remove_file(dir.path().join("b.mp4")).unwrap();
    put(&dir.path().join("a.txt"), b"video");
    assert!(scan().groups.is_empty());
}

#[cfg(target_os = "linux")]
#[test]
fn kind_filter_sniffs_only_ambiguous_extensions() {
    let dir = tempfile::tempdir().unwrap();
    let child = dir.path().join("child");
    fs::create_dir(&child).unwrap();
    let mut transport = [0; 380];
    for start in [0, 188, 376] {
        transport[start..start + 4].copy_from_slice(&[0x47, 0, 0, 0x10]);
    }
    put(&child.join("a.ts"), &transport);
    put(&child.join("b.mp4"), &transport);
    put(&child.join("c.ts"), b"import a");
    put(&child.join("empty.ts"), b"");
    let result = find_duplicates(
        &[dir.path().to_path_buf(), child],
        &DupeOptions {
            kinds: vec![FileKind::Video],
            min_size: 0,
            ..Default::default()
        },
        &JobHandle::silent(),
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(result.kind_filter.sniffed, 2);
    assert_eq!(result.kind_filter.skipped, 1);
    assert_eq!(result.groups.len(), 1);
    assert_eq!(result.groups[0].entries.len(), 2);
}

#[test]
fn kind_filter_uses_extension_on_nested_network_mounts_and_network_roots() {
    let dir = tempfile::tempdir().unwrap();
    let nested = dir.path().join("nested");
    fs::create_dir(&nested).unwrap();
    let mut transport = [0; 380];
    for start in [0, 188, 376] {
        transport[start..start + 4].copy_from_slice(&[0x47, 0, 0, 0x10]);
    }
    put(&nested.join("a.ts"), &transport);
    for root in [dir.path(), nested.as_path()] {
        let table = MountTable::parse(&format!(
            "1 0 0:1 / / rw - ext4 root rw\n2 1 0:2 / {} rw - nfs server rw\n",
            nested.display()
        ));
        let options = DupeOptions {
            kinds: vec![FileKind::Video],
            ..Default::default()
        };
        let job = JobHandle::silent();
        let mut scan = Scan {
            exclusions: LocalWalk::new(None, &[]),
            options: &options,
            job: &job,
            progress: &mut |_| {},
            result: DupeResult::default(),
            candidates: Vec::new(),
            paths: HashSet::new(),
            rejected_kinds: HashSet::new(),
            mounts: table,
            identities: HashMap::new(),
            stopped: false,
        };
        scan.walk(root.to_path_buf(), 0);
        assert!(scan.candidates.is_empty());
        assert_eq!(scan.result.kind_filter.skipped, 1);
        assert_eq!(scan.result.kind_filter.sniffed, 0);
    }
}

#[cfg(target_os = "linux")]
#[test]
fn kind_filter_does_not_count_unreadable_or_nonregular_ts() {
    use std::os::unix::fs::{symlink, PermissionsExt};

    let dir = tempfile::tempdir().unwrap();
    let unreadable = dir.path().join("unreadable.ts");
    put(&unreadable, b"typescript");
    symlink(&unreadable, dir.path().join("link.ts")).unwrap();
    fs::set_permissions(&unreadable, fs::Permissions::from_mode(0o000)).unwrap();

    let result = find_duplicates(
        &[dir.path().to_path_buf()],
        &DupeOptions {
            kinds: vec![FileKind::Video],
            ..Default::default()
        },
        &JobHandle::silent(),
        &mut |_| {},
    )
    .unwrap();
    assert!(!result.incomplete);
    assert_eq!(result.kind_filter.skipped, 1);
    // Root can read the regular file despite its mode. A symlink never counts.
    assert_eq!(
        result.kind_filter.sniffed,
        u64::from(rustix::process::geteuid().as_raw() == 0)
    );
}
