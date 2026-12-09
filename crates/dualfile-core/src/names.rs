use crate::error::{Error, Result};

use crate::vfs::{Scheme, VPath};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NameProfile {
    Standard,
    Compatible,
}

impl NameProfile {
    pub fn code(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Compatible => "compatible",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NameIssue {
    Empty,
    Dot,
    Separator,
    Nul,
    TooLong,
    Backslash,
    ForbiddenChar,
    Control,
    ReservedName,
    EdgeSpace,
    EdgeDot,
    Duplicate,
}

impl NameIssue {
    pub fn code(self) -> &'static str {
        match self {
            Self::Empty => "empty",
            Self::Dot => "dot",
            Self::Separator => "separator",
            Self::Nul => "nul",
            Self::TooLong => "tooLong",
            Self::Backslash => "backslash",
            Self::ForbiddenChar => "forbiddenChar",
            Self::Control => "control",
            Self::ReservedName => "reservedName",
            Self::EdgeSpace => "edgeSpace",
            Self::EdgeDot => "edgeDot",
            Self::Duplicate => "duplicate",
        }
    }
}

pub fn name_issue(name: &str, profile: NameProfile) -> Option<NameIssue> {
    use NameIssue::*;
    let common = [
        (name.trim().is_empty(), Empty),
        (matches!(name, "." | ".."), Dot),
        (name.contains('/'), Separator),
        (name.contains('\0'), Nul),
        (name.len() > 255, TooLong),
        (name.contains('\\'), Backslash),
    ];
    if let Some((_, issue)) = common.into_iter().find(|(matches, _)| *matches) {
        return Some(issue);
    }
    if profile == NameProfile::Standard {
        return None;
    }
    if name.contains([':', '*', '?', '"', '<', '>', '|']) {
        return Some(ForbiddenChar);
    }
    if name.chars().any(char::is_control) {
        return Some(Control);
    }
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_matches(' ')
        .to_ascii_uppercase();
    if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || matches!(
            stem.as_bytes(),
            [b'C', b'O', b'M', b'1'..=b'9'] | [b'L', b'P', b'T', b'1'..=b'9']
        )
    {
        return Some(ReservedName);
    }
    if name.starts_with(' ') || name.ends_with(' ') {
        return Some(EdgeSpace);
    }
    name.ends_with('.').then_some(EdgeDot)
}

pub fn validate_name(name: &str) -> Result<()> {
    validate_name_for(name, NameProfile::Standard)
}

pub fn validate_name_for(name: &str, profile: NameProfile) -> Result<()> {
    match name_issue(name, profile) {
        Some(_) => Err(Error::InvalidName(name.to_owned())),
        None => Ok(()),
    }
}

pub fn check_batch(names: &[String], profile: NameProfile) -> Vec<Option<NameIssue>> {
    let keys: Vec<_> = names
        .iter()
        .map(|name| match profile {
            NameProfile::Standard => name.clone(),
            NameProfile::Compatible => name.to_lowercase(),
        })
        .collect();
    let mut counts = HashMap::new();
    for key in &keys {
        *counts.entry(key).or_insert(0usize) += 1;
    }
    names
        .iter()
        .zip(&keys)
        .map(|(name, key)| {
            name_issue(name, profile).or_else(|| (counts[key] > 1).then_some(NameIssue::Duplicate))
        })
        .collect()
}

pub fn profile_for(path: &VPath, mount_table: Option<&str>) -> NameProfile {
    let compatible = match path.scheme() {
        Scheme::Smb | Scheme::Webdav => true,
        Scheme::Local => mount_table
            .zip(path.path().to_str())
            .and_then(|(table, path)| crate::drives::mount_fstype(path, table))
            .is_some_and(|fs| {
                matches!(
                    fs.as_str(),
                    "vfat"
                        | "msdos"
                        | "exfat"
                        | "ntfs"
                        | "ntfs3"
                        | "fuse.ntfs-3g"
                        | "fuse.exfat"
                        | "fuse.exfat-fuse"
                        | "cifs"
                        | "smb3"
                        | "davfs"
                        | "davfs2"
                        | "fuseblk"
                )
            }),
        _ => false,
    };
    if compatible {
        NameProfile::Compatible
    } else {
        NameProfile::Standard
    }
}

pub fn keep_both_name(name: &str, mut exists: impl FnMut(&str) -> bool) -> Result<String> {
    validate_name(name)?;
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && !ext.is_empty() => (stem, format!(".{ext}")),
        _ => (name, String::new()),
    };
    for index in 2_u32.. {
        let suffix = format!(" ({index})");
        let max_stem = 255usize.saturating_sub(suffix.len() + extension.len());
        let mut stem_end = stem.len().min(max_stem);
        while !stem.is_char_boundary(stem_end) {
            stem_end -= 1;
        }
        if stem_end == 0 {
            return Err(Error::InvalidName(name.to_owned()));
        }
        let candidate = format!("{}{suffix}{extension}", &stem[..stem_end]);
        if !exists(&candidate) {
            return Ok(candidate);
        }
    }
    unreachable!("u32 name suffix space exhausted")
}

/// Splits `name` into stem and extension for "duplicate here". Files keep their extension,
/// `.tar.<ext>` counts as one (`a.tar.gz` -> `a` + `.tar.gz`), a leading dot is no extension
/// and folders never have one.
fn split_copy_name(name: &str, is_dir: bool) -> (&str, &str) {
    if is_dir {
        return (name, "");
    }
    let Some(dot) = name.rfind('.').filter(|&i| i > 0 && i + 1 < name.len()) else {
        return (name, "");
    };
    let stem = &name[..dot];
    if let Some(tar) = stem.strip_suffix(".tar").filter(|s| !s.is_empty()) {
        return (tar, &name[tar.len()..]);
    }
    (stem, &name[dot..])
}

/// Drops a trailing `_copy` / `_copyN` (N >= 2) so that copying `a_copy.txt` yields
/// `a_copy2.txt` instead of `a_copy_copy.txt`.
fn strip_copy_suffix(stem: &str) -> &str {
    let digits = stem.trim_end_matches(|c: char| c.is_ascii_digit());
    let number = &stem[digits.len()..];
    let Some(base) = digits.strip_suffix("_copy").filter(|b| !b.is_empty()) else {
        return stem;
    };
    match number {
        "" => base,
        n if n.parse::<u32>().is_ok_and(|n| n >= 2) && !n.starts_with('0') => base,
        _ => stem,
    }
}

/// Name for a copy placed in the same folder: `name_copy.ext`, then `name_copy2.ext`,
/// `name_copy3.ext`, ... The first one for which `exists` is false. The suffix is not
/// translated on purpose (stable names, same as asked by testers).
pub fn copy_name(name: &str, is_dir: bool, mut exists: impl FnMut(&str) -> bool) -> Result<String> {
    validate_name(name)?;
    let (stem, extension) = split_copy_name(name, is_dir);
    let stem = strip_copy_suffix(stem);
    for index in 1_u32.. {
        let suffix = if index == 1 {
            "_copy".to_owned()
        } else {
            format!("_copy{index}")
        };
        let max_stem = 255usize.saturating_sub(suffix.len() + extension.len());
        let mut stem_end = stem.len().min(max_stem);
        while !stem.is_char_boundary(stem_end) {
            stem_end -= 1;
        }
        if stem_end == 0 {
            return Err(Error::InvalidName(name.to_owned()));
        }
        let candidate = format!("{}{suffix}{extension}", &stem[..stem_end]);
        if !exists(&candidate) {
            return Ok(candidate);
        }
    }
    unreachable!("u32 name suffix space exhausted")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_names() {
        for name in ["", "  ", ".", "..", "a/b", "a\0b"] {
            assert!(validate_name(name).is_err(), "{name:?}");
        }
        assert!(validate_name(&"x".repeat(256)).is_err());
        assert!(validate_name("Notiz.").is_ok());
        assert!(validate_name("Notiz ").is_ok());
    }

    #[test]
    fn shared_name_rules_and_precedence() {
        let cases: Vec<(String, Option<String>, Option<String>)> =
            serde_json::from_str(include_str!("../../../tests/fixtures/name-check.json")).unwrap();
        for (name, standard, compatible) in cases {
            for (profile, expected) in [
                (NameProfile::Standard, standard),
                (NameProfile::Compatible, compatible),
            ] {
                assert_eq!(
                    name_issue(&name, profile).map(NameIssue::code),
                    expected.as_deref(),
                    "{profile:?} {name:?}"
                );
            }
        }
    }

    #[test]
    fn flags_all_batch_collisions_and_preserves_individual_issues() {
        let names = ["A.txt", "a.txt", "a.txt", "CON", "con"].map(str::to_owned);
        assert_eq!(
            check_batch(&names, NameProfile::Standard),
            [
                None,
                Some(NameIssue::Duplicate),
                Some(NameIssue::Duplicate),
                None,
                None,
            ]
        );
        assert_eq!(
            check_batch(&names, NameProfile::Compatible),
            [
                Some(NameIssue::Duplicate),
                Some(NameIssue::Duplicate),
                Some(NameIssue::Duplicate),
                Some(NameIssue::ReservedName),
                Some(NameIssue::ReservedName),
            ]
        );
    }

    #[test]
    fn destination_profiles_follow_nested_lexical_mounts_and_schemes() {
        use NameProfile::{Compatible, Standard};
        let table = "1 0 0:1 / / rw - ext4 root rw\n2 1 0:2 / /media/usb rw - vfat usb rw\n3 2 0:3 / /media/usb/inside rw - ext4 nested rw";
        for (path, expected) in [
            ("/tmp", Standard),
            ("/media/./usb//out", Compatible),
            ("/media//usb/./inside/out", Standard),
            ("/media/usb-other/out", Standard),
        ] {
            let path = VPath::local(path).unwrap();
            assert_eq!(profile_for(&path, Some(table)), expected);
            assert_eq!(profile_for(&path, None), Standard);
            assert_eq!(profile_for(&path, Some("")), Standard);
        }
        for fstype in ["vfat", "exfat", "ntfs3", "cifs", "fuseblk"] {
            let table = format!("1 0 0:1 / /mnt rw - {fstype} test rw");
            assert_eq!(
                profile_for(&VPath::local("/mnt/x").unwrap(), Some(&table)),
                Compatible
            );
        }
        for (path, expected) in [
            ("smb:id!/x", Compatible),
            ("webdav:id!/x", Compatible),
            ("sftp:id!/x", Standard),
            ("ftp:id!/x", Standard),
            ("nfs:id!/x", Standard),
            ("plugin:id!/x", Standard),
            ("archive:/tmp/a.zip!/x", Standard),
        ] {
            let path = crate::parse_ipc_path(path).unwrap();
            assert_eq!(profile_for(&path, Some(table)), expected);
        }
    }

    #[test]
    fn creates_keep_both_names_without_collisions() {
        let reserved = ["report (2).txt", "report (3).txt"];
        let result =
            keep_both_name("report.txt", |candidate| reserved.contains(&candidate)).unwrap();
        assert_eq!(result, "report (4).txt");
        assert_eq!(keep_both_name("archive", |_| false).unwrap(), "archive (2)");
        assert_eq!(keep_both_name(".bashrc", |_| false).unwrap(), ".bashrc (2)");
        assert_eq!(
            keep_both_name(&"x".repeat(255), |_| false).unwrap().len(),
            255
        );
    }

    fn name(n: &str, dir: bool, taken: &[&str]) -> String {
        copy_name(n, dir, |c| taken.contains(&c)).unwrap()
    }

    #[test]
    fn copy_names_keep_extensions_and_count_up() {
        assert_eq!(name("foto.jpg", false, &[]), "foto_copy.jpg");
        assert_eq!(
            name("foto.jpg", false, &["foto_copy.jpg"]),
            "foto_copy2.jpg"
        );
        assert_eq!(
            name("foto.jpg", false, &["foto_copy.jpg", "foto_copy2.jpg"]),
            "foto_copy3.jpg"
        );
        assert_eq!(name("archiv.tar.gz", false, &[]), "archiv_copy.tar.gz");
        assert_eq!(name("notiz", false, &[]), "notiz_copy");
        assert_eq!(name(".bashrc", false, &[]), ".bashrc_copy");
        assert_eq!(name("a.b.txt", false, &[]), "a.b_copy.txt");
        assert_eq!(name("v1.2", true, &[]), "v1.2_copy");
        assert_eq!(name("ende.", false, &[]), "ende._copy");
    }

    #[test]
    fn copy_of_a_copy_continues_the_numbering() {
        assert_eq!(
            name("foto_copy.jpg", false, &["foto_copy.jpg"]),
            "foto_copy2.jpg"
        );
        assert_eq!(
            name(
                "foto_copy2.jpg",
                false,
                &["foto_copy.jpg", "foto_copy2.jpg"]
            ),
            "foto_copy3.jpg"
        );
        // `_copy1` and `_copy0` are not generated names, they stay ordinary stems.
        assert_eq!(name("a_copy1.txt", false, &[]), "a_copy1_copy.txt");
        assert_eq!(name("_copy.txt", false, &[]), "_copy_copy.txt");
    }

    #[test]
    fn copy_name_respects_the_length_limit() {
        let long = "x".repeat(255);
        assert_eq!(copy_name(&long, false, |_| false).unwrap().len(), 255);
        assert!(copy_name("a/b", false, |_| false).is_err());
    }
}
