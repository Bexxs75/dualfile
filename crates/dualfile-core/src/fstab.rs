//! Display-only fstab parsing. Raw sources and options never survive parsing.
use crate::drives::{unescape, Drive};
use serde::Serialize;
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FstabInfo {
    pub user_mountable: bool,
    pub permission: Option<String>,
    pub automount: bool,
    pub noauto: bool,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FstabEntry {
    pub drive: Drive,
    pub hidden: bool,
}
pub fn parse_fstab(text: &str) -> Vec<FstabEntry> {
    let mut out = Vec::new();
    let bounded = String::from_utf8_lossy(&text.as_bytes()[..text.len().min(256 * 1024)]);
    for line in bounded.lines() {
        let f: Vec<_> = line.split_whitespace().collect();
        if f.len() < 4 || f[0].starts_with('#') {
            continue;
        }
        let point = unescape(f[1]);
        let options: Vec<_> = f[3].split(',').collect();
        if !point.starts_with('/')
            || point.chars().any(char::is_control)
            || point == "/"
            || point == "/boot"
            || point.starts_with("/boot/")
            || point == "/efi"
            || ["swap", "none", "proc", "tmpfs"].contains(&f[2])
            || options.iter().any(|v| ["bind", "rbind"].contains(v))
        {
            continue;
        }
        let mut drive = Drive::new(point, f[2], f[0], f[3]);
        drive.source = "fstab".into();
        drive.mounted = false;
        drive.fstab = Some(FstabInfo {
            permission: ["users", "user", "owner"]
                .into_iter()
                .find(|p| options.contains(p))
                .map(str::to_owned),
            user_mountable: options
                .iter()
                .any(|v| ["user", "users", "owner"].contains(v)),
            automount: options.contains(&"x-systemd.automount"),
            noauto: options.contains(&"noauto"),
        });
        if let Some(label) = options.iter().find_map(|v| v.strip_prefix("x-gvfs-name=")) {
            let label = unescape(label);
            if !label.chars().any(char::is_control) {
                drive.name = label;
            }
        }
        out.push(FstabEntry {
            drive,
            hidden: options.contains(&"x-gvfs-hide"),
        });
        if out.len() == 256 {
            break;
        }
    }
    out
}
/// Display and action authorization share this conservative permission matrix.
/// The helper remains authoritative; account names never leave the caller.
pub fn permitted(
    permission: Option<&str>,
    unmount: bool,
    device_owned: bool,
    mounted_by_user: bool,
) -> bool {
    match permission {
        Some("users") => true,
        Some("user") => !unmount || mounted_by_user,
        Some("owner") => device_owned && (!unmount || mounted_by_user),
        _ => false,
    }
}
/// Display-only aliases. Keep the configured path for helper calls and authorization.
pub type Aliases = std::collections::BTreeMap<String, String>;

pub fn aliases(entries: &[FstabEntry], table: &str) -> Aliases {
    let Some(mounts) = crate::filekind::MountTable::parse(table) else {
        return Aliases::new();
    };
    entries
        .iter()
        .filter_map(|entry| {
            let path = &entry.drive.path;
            let target = resolve(path, &mounts)?;
            (target != *path).then(|| (path.clone(), target))
        })
        .collect()
}

fn resolve(path: &str, mounts: &crate::filekind::MountTable) -> Option<String> {
    use rustix::fs::{open, openat, readlinkat, Mode, OFlags};
    use std::{collections::VecDeque, os::fd::AsRawFd, path::PathBuf};

    // O_PATH without O_DIRECTORY does not trigger autofs. Pin each component and
    // verify its mount before reading a link or looking up a child, even if the
    // cached mount table is stale. fdinfo needs no stat on the mounted filesystem.
    let flags = OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let mut dirs = vec![open("/", flags, Mode::empty()).ok()?];
    let mut current = PathBuf::from("/");
    let local = |fd: &rustix::fd::OwnedFd, path: &std::path::Path| {
        let expected = mounts.local_mount_id(path)?;
        let info = std::fs::read_to_string(format!("/proc/self/fdinfo/{}", fd.as_raw_fd())).ok()?;
        let id = info.lines().find_map(|line| line.strip_prefix("mnt_id:"))?;
        (id.trim().parse::<u64>().ok()? == expected).then_some(())
    };
    local(&dirs[0], &current)?;
    let mut pending: VecDeque<_> = path.split('/').map(str::to_owned).collect();
    let mut links = 0;
    while let Some(part) = pending.pop_front() {
        match part.as_str() {
            "" | "." => continue,
            ".." => {
                if current.pop() {
                    dirs.pop();
                }
                continue;
            }
            _ => {}
        }
        current.push(&part);
        // Keep the remaining suffix literal beyond a network or automount boundary.
        if mounts.local_mount_id(&current).is_none() {
            if pending.iter().any(|p| p == "..") {
                return None;
            }
            current.extend(pending);
            break;
        }
        let fd = match openat(dirs.last()?, &part, flags, Mode::empty()) {
            Ok(fd) => fd,
            Err(rustix::io::Errno::NOENT) if pending.is_empty() => break,
            Err(_) => return None,
        };
        local(&fd, &current)?;
        match readlinkat(&fd, "", Vec::new()) {
            Ok(target) => {
                links += 1;
                if links > 40 {
                    return None;
                }
                let target = target.to_str().ok()?;
                if target.starts_with('/') {
                    current = PathBuf::from("/");
                    dirs.truncate(1);
                } else {
                    current.pop();
                }
                for part in target.split('/').rev() {
                    pending.push_front(part.to_owned());
                }
            }
            Err(rustix::io::Errno::NOENT | rustix::io::Errno::INVAL) => dirs.push(fd),
            Err(_) => return None,
        }
    }
    let target = current.to_str()?;
    (!target.chars().any(char::is_control)).then(|| target.to_owned())
}

pub fn merge(mut drives: Vec<Drive>, entries: Vec<FstabEntry>, aliases: &Aliases) -> Vec<Drive> {
    for entry in entries {
        let target = aliases.get(&entry.drive.path).unwrap_or(&entry.drive.path);
        let matches = |d: &Drive| aliases.get(&d.path).unwrap_or(&d.path) == target;
        if entry.hidden {
            drives.retain(|d| !matches(d));
            continue;
        }
        if let Some(d) = drives.iter_mut().find(|d| matches(d)) {
            d.fstab = entry.drive.fstab;
            d.name = entry.drive.name;
        } else {
            drives.push(entry.drive);
        }
    }
    drives
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn symlink_mounts_keep_kernel_state_and_literal_action_paths() {
        use std::{fs, os::unix::fs::symlink};
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().display();
        fs::create_dir_all(format!("{base}/var/home/data")).unwrap();
        symlink("var/home", temp.path().join("home")).unwrap();
        symlink("cycle", temp.path().join("cycle")).unwrap();
        let entries = parse_fstab(&format!(
            "/dev/a {base}/home ext4 users,ro\n/dev/b {base}/home/data ext4 defaults\n/dev/c {base}/home/offline ext4 noauto,user\n/dev/d {base}/cycle ext4 defaults"
        ));
        let table = fs::read_to_string("/proc/self/mountinfo").unwrap();
        let aliases = aliases(&entries, &table);
        assert_eq!(aliases.len(), 3);
        let mounts = vec![
            Drive::new(format!("{base}/var/home"), "ext4", "/dev/a", "rw"),
            Drive::new(format!("{base}/var/home/data"), "ext4", "/dev/b", "ro"),
        ];
        let rows = merge(mounts.clone(), entries.clone(), &aliases);
        assert_eq!(rows.len(), 4);
        assert!(rows[0].mounted && !rows[0].read_only);
        assert_eq!(rows[0].path, format!("{base}/var/home"));
        assert!(rows[1].mounted && rows[1].read_only);
        assert!(!rows[2].mounted);
        assert_eq!(rows[2].path, format!("{base}/home/offline"));
        assert_eq!(aliases[&rows[2].path], format!("{base}/var/home/offline"));
        assert_eq!(entries[0].drive.path, format!("{base}/home"));
        let hidden = parse_fstab(&format!("/dev/a {base}/home ext4 x-gvfs-hide"));
        assert_eq!(merge(mounts, hidden, &aliases).len(), 1);
    }

    #[test]
    fn resolution_stops_before_network_and_automount_components() {
        use std::{fs, os::unix::fs::symlink};
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().display();
        symlink(temp.path().join("boundary"), temp.path().join("alias")).unwrap();
        symlink("must-not-follow", temp.path().join("boundary")).unwrap();
        let entries = parse_fstab(&format!("host:/data {base}/alias/data nfs user"));
        let table = fs::read_to_string("/proc/self/mountinfo").unwrap();
        assert!(aliases(&entries, "").is_empty());
        for fs in ["autofs", "nfs4", "fuse.sshfs"] {
            let table = format!("{table}99999999 1 0:1 / {base}/boundary rw - {fs} none rw\n");
            let result = aliases(&entries, &table);
            assert_eq!(
                result[&entries[0].drive.path],
                format!("{base}/boundary/data")
            );
        }
    }

    #[test]
    fn permission_matrix_checks_device_owner_and_mounting_user() {
        assert!(permitted(Some("users"), true, false, false));
        assert!(permitted(Some("user"), false, false, false));
        assert!(!permitted(Some("user"), true, false, false));
        assert!(permitted(Some("user"), true, false, true));
        assert!(!permitted(Some("owner"), false, false, true));
        assert!(permitted(Some("owner"), false, true, false));
        assert!(!permitted(Some("owner"), true, true, false));
        assert!(permitted(Some("owner"), true, true, true));
    }
    #[test]
    fn safe_bounded_display_and_merge() {
        let text = "host:/export /mnt/nfs nfs noauto,user 0 0\n//alice:secret@host/share /mnt/My\\040Disk cifs credentials=/root/secret,username=alice,password=secret,x-gvfs-name=Share 0 0\nUUID=abc /data ext4 x-systemd.automount,ro 0 0\n/dev/a /hide ext4 x-gvfs-hide 0 0\n/dev/a /bind none bind 0 0\n# comment\ngarbage";
        let entries = parse_fstab(text);
        assert_eq!(entries.len(), 4);
        assert!(entries[0].drive.fstab.as_ref().unwrap().user_mountable);
        assert_eq!(entries[1].drive.path, "/mnt/My Disk");
        assert!(entries[2].drive.fstab.as_ref().unwrap().automount);
        let public = format!("{:?} {}", entries, serde_json::to_string(&entries).unwrap());
        for secret in ["alice", "secret", "credentials", "username"] {
            assert!(!public.contains(secret));
        }
        let merged = merge(
            vec![Drive::new("/data".into(), "ext4", "/dev/a", "rw")],
            entries,
            &Aliases::new(),
        );
        assert_eq!(merged.len(), 3);
        assert!(merged[0].mounted);
        assert_eq!(parse_fstab(&"a /mnt/x ext4 user\n".repeat(300)).len(), 256);
    }
}
