//! Shared forward and reverse copy protocol. Only the commit section ignores cancellation.
use super::{journal::Intent, run::linux::open_directory, Reason};
use crate::{
    filekind::{Location, MountTable},
    ops::{JobHandle, ProgressEvent},
    safe_remove::{names, remove_own},
    scan_fs::Meta,
    vfs::VPath,
};
use rustix::fs::{self as sys, AtFlags, RenameFlags, XattrFlags};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, Metadata, OpenOptions},
    io::{self, Read, Seek, Write},
    os::unix::{
        ffi::OsStrExt,
        fs::{symlink, MetadataExt, OpenOptionsExt},
        io::AsRawFd,
    },
    path::{Path, PathBuf},
};

type Result<T> = std::result::Result<T, Reason>;
pub(crate) type Hash = [u8; 32];
pub(crate) const RESERVE: u64 = 16 << 20;
#[cfg(test)]
thread_local! {pub(super) static SPACE:std::cell::Cell<Option<u64>>=const{std::cell::Cell::new(None)};}
pub(super) fn available(path: &Path) -> Option<u64> {
    #[cfg(test)]
    if let Some(bytes) = SPACE.get() {
        return Some(bytes);
    }
    let s = sys::statvfs(path).ok()?;
    s.f_bavail.checked_mul(s.f_frsize)
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Stage {
    BeforeCopy,
    Write,
    Verify,
    Publish,
    Remove,
}
#[cfg(test)]
type Fault = fn(Stage, &Path, &Path, &JobHandle) -> Result<()>;
#[cfg(test)]
thread_local! {pub(super) static FAULT:std::cell::Cell<Option<Fault>>=const{std::cell::Cell::new(None)};}

fn failure(e: io::Error) -> Reason {
    match e.kind() {
        io::ErrorKind::StorageFull => Reason::NoSpace,
        io::ErrorKind::AlreadyExists => Reason::TargetExists,
        _ => Reason::MoveFailed,
    }
}
fn check(job: &JobHandle) -> Result<()> {
    if job.checkpoint() {
        Err(Reason::Cancelled)
    } else {
        Ok(())
    }
}
fn digest(file: &mut File, job: &JobHandle) -> Result<Hash> {
    file.rewind().map_err(failure)?;
    let mut hash = Sha256::new();
    let mut buffer = [0; 65536];
    loop {
        check(job)?;
        let n = file.read(&mut buffer).map_err(failure)?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
    }
    Ok(hash.finalize().into())
}

fn attributes(source: &File, target: &File, meta: &Metadata) -> Result<()> {
    let owner = sys::fstat(source).map_err(|_| Reason::MoveFailed)?;
    let _ = sys::fchown(
        target,
        Some(rustix::process::Uid::from_raw(owner.st_uid)),
        Some(rustix::process::Gid::from_raw(owner.st_gid)),
    );
    target
        .set_permissions(meta.permissions())
        .map_err(failure)?;
    let mut names = vec![0; 65536];
    let mut value = vec![0; 65536];
    if let Ok(n) = sys::flistxattr(source, &mut names[..]) {
        for name in names[..n].split(|b| *b == 0).filter(|n| !n.is_empty()) {
            if let Ok(size) = sys::fgetxattr(source, name, &mut value[..]) {
                let _ = sys::fsetxattr(target, name, &value[..size], XattrFlags::empty());
            }
        }
    }
    target
        .set_modified(meta.modified().map_err(failure)?)
        .map_err(failure)?;
    target.sync_all().map_err(failure)
}

fn pinned(dir: &File, name: &std::ffi::OsStr) -> PathBuf {
    PathBuf::from(format!("/proc/self/fd/{}", dir.as_raw_fd())).join(name)
}
fn still_named(path: &Path, dir: &File) -> bool {
    open_directory(path)
        .ok()
        .and_then(|fd| sys::fstat(fd).ok())
        .zip(sys::fstat(dir).ok())
        .is_some_and(|(a, b)| a.st_dev == b.st_dev && a.st_ino == b.st_ino)
}
pub(super) type Stamp = (u64, u64, u64, i64, i64, i64, i64, u64);
fn stamp(m: &Metadata) -> Stamp {
    (
        m.dev(),
        m.ino(),
        m.len(),
        m.mtime(),
        m.mtime_nsec(),
        m.ctime(),
        m.ctime_nsec(),
        m.nlink(),
    )
}
fn unchanged(path: &Path, meta: &Metadata) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| stamp(&m) == stamp(meta))
}
fn open_read(path: &Path) -> Result<File> {
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .map_err(failure)
}
pub(crate) fn verify(path: &Path, expected: &Meta, hash: Hash, job: &JobHandle) -> Result<()> {
    let dir =
        File::from(open_directory(path.parent().unwrap()).map_err(|_| Reason::SourceChanged)?);
    let path = pinned(&dir, path.file_name().unwrap());
    let m = fs::symlink_metadata(&path).map_err(failure)?;
    if Meta::from_std(m.clone()) != *expected {
        return Err(Reason::SourceChanged);
    }
    let actual = if m.is_symlink() {
        Sha256::digest(fs::read_link(path).map_err(failure)?.as_os_str().as_bytes()).into()
    } else if m.is_file() {
        digest(&mut open_read(&path)?, job)?
    } else {
        return Err(Reason::ProtectedObject);
    };
    if actual != hash {
        return Err(Reason::SourceChanged);
    }
    Ok(())
}

pub(crate) fn move_verified(
    source: &VPath,
    target: &VPath,
    expected: &Meta,
    expected_hash: Option<Hash>,
    job: &JobHandle,
) -> Result<(Meta, Hash)> {
    let (src, dst) = (source.path(), target.path());
    let (from, to) = (src.parent().unwrap(), dst.parent().unwrap());
    let mounts = MountTable::current().ok_or(Reason::DifferentDrive)?;
    if [from, to]
        .iter()
        .any(|p| mounts.location(p) != Location::Local)
    {
        return Err(Reason::DifferentDrive);
    }
    let a = File::from(open_directory(from).map_err(|_| Reason::SourceMissing)?);
    let b = File::from(open_directory(to).map_err(|_| Reason::TargetUnverified)?);
    let s = pinned(&a, src.file_name().unwrap());
    let d = pinned(&b, dst.file_name().unwrap());
    let meta = fs::symlink_metadata(&s).map_err(|_| Reason::SourceMissing)?;
    if meta.nlink() != 1
        || !(meta.is_file() || meta.is_symlink())
        || meta.mode() & 0o6000 != 0
        || meta.uid() != rustix::process::geteuid().as_raw()
    {
        return Err(Reason::ProtectedObject);
    }
    if expected.modified.is_none() || Meta::from_std(meta.clone()) != *expected {
        return Err(Reason::SourceChanged);
    }
    match fs::symlink_metadata(&d) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => (),
        Ok(_) => return Err(Reason::TargetExists),
        _ => return Err(Reason::TargetUnverified),
    }
    if available(to).is_none_or(|n| n < expected.len.saturating_add(RESERVE)) {
        return Err(Reason::NoSpace);
    }
    let stage = |_point: Stage| -> Result<()> {
        #[cfg(test)]
        if let Some(hook) = FAULT.get() {
            hook(_point, src, dst, job)?
        }
        if _point != Stage::Remove {
            check(job)?
        }
        Ok(())
    };
    stage(Stage::BeforeCopy)?;
    let temp_name = super::journal::new_temp().map_err(|_| Reason::JournalFailed)?;
    let temp = pinned(&b, temp_name.as_ref());
    // Stays open to the end, so the inode of the temporary file cannot be reused.
    let own = if meta.is_symlink() {
        let link = fs::read_link(&s).map_err(failure)?;
        symlink(&link, &temp).map_err(failure)?;
        OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_PATH | libc::O_NOFOLLOW)
            .open(&temp)
    } else {
        OpenOptions::new()
            .create_new(true)
            .mode(0o600)
            .read(true)
            .write(true)
            .open(&temp)
    }
    .map_err(failure)?;
    // The entry is written once, with the identity of the still empty file.
    let intent = Intent::begin(src, dst, stamp(&meta), temp_name.clone(), &own).map_err(|_| {
        let _ = remove_own(&temp, &own);
        Reason::JournalFailed
    })?;
    let mut owned = own.metadata().map_err(failure)?;
    let mut published = false;
    let result = (|| {
        let mut files = None;
        let hash: Hash = if meta.is_symlink() {
            let link = fs::read_link(&s).map_err(failure)?;
            stage(Stage::Verify)?;
            if fs::read_link(&temp).map_err(failure)? != link
                || fs::read_link(&s).map_err(failure)? != link
            {
                return Err(Reason::VerificationFailed);
            }
            Sha256::digest(link.as_os_str().as_bytes()).into()
        } else {
            let mut input = open_read(&s)?;
            if stamp(&input.metadata().map_err(failure)?) != stamp(&meta) {
                return Err(Reason::SourceChanged);
            }
            let mut output = own.try_clone().map_err(failure)?;
            if owned.mode() & 0o777 != 0o600 {
                return Err(Reason::ProtectedObject);
            }
            let mut buf = [0; 65536];
            let mut copied = 0;
            loop {
                stage(Stage::Write)?;
                let n = input.read(&mut buf).map_err(failure)?;
                if n == 0 {
                    break;
                }
                copied += n as u64;
                if copied > meta.len() {
                    return Err(Reason::SourceChanged);
                }
                output.write_all(&buf[..n]).map_err(failure)?;
                job.emit(ProgressEvent::BytesCopied {
                    path: source.clone(),
                    bytes: copied,
                    total_bytes: meta.len(),
                });
            }
            output.sync_all().map_err(failure)?;
            stage(Stage::Verify)?;
            let written = output.metadata().map_err(failure)?;
            let hash = digest(&mut output, job)?;
            if output.metadata().map_err(failure)?.len() != meta.len()
                || hash != digest(&mut input, job)?
            {
                return Err(Reason::VerificationFailed);
            }
            if !unchanged(&temp, &written) {
                return Err(Reason::VerificationFailed);
            }
            owned = written;
            files = Some((input, output));
            hash
        };
        if expected_hash.is_some_and(|h| h != hash) {
            return Err(Reason::SourceChanged);
        }
        stage(Stage::Publish)?;
        if !unchanged(&s, &meta) || !still_named(from, &a) {
            return Err(Reason::SourceChanged);
        }
        if !unchanged(&temp, &owned) || !still_named(to, &b) {
            return Err(Reason::TargetUnverified);
        }
        sys::renameat_with(
            &b,
            temp_name.as_str(),
            &b,
            dst.file_name().unwrap(),
            RenameFlags::NOREPLACE,
        )
        .map_err(|e| failure(e.into()))?;
        published = true;
        job.record_change(target);
        if let Some((input, output)) = files.as_mut() {
            attributes(input, output, &meta)?;
        } else {
            let times = sys::Timestamps {
                last_access: sys::Timespec {
                    tv_sec: meta.atime(),
                    tv_nsec: meta.atime_nsec(),
                },
                last_modification: sys::Timespec {
                    tv_sec: meta.mtime(),
                    tv_nsec: meta.mtime_nsec(),
                },
            };
            sys::utimensat(
                &b,
                dst.file_name().unwrap(),
                &times,
                AtFlags::SYMLINK_NOFOLLOW,
            )
            .map_err(|_| Reason::MoveFailed)?;
        }
        b.sync_all().map_err(failure)?;
        let final_meta = fs::symlink_metadata(&d).map_err(failure)?;
        if (
            final_meta.dev(),
            final_meta.ino(),
            final_meta.len(),
            final_meta.nlink(),
        ) != (owned.dev(), owned.ino(), meta.len(), 1)
        {
            return Err(Reason::VerificationFailed);
        }
        // Metadata changes after publication can conceal concurrent writes. Read
        // the pinned file once more before releasing the only original.
        if let Some((_, output)) = files.as_mut() {
            if digest(output, &JobHandle::silent())? != hash
                || final_meta.mode() & 0o777 != meta.mode() & 0o777
            {
                return Err(Reason::VerificationFailed);
            }
        } else if Hash::from(Sha256::digest(
            fs::read_link(&d).map_err(failure)?.as_os_str().as_bytes(),
        )) != hash
        {
            return Err(Reason::VerificationFailed);
        }
        stage(Stage::Remove)?;
        if !still_named(from, &a)
            || !still_named(to, &b)
            || !unchanged(&d, &final_meta)
            || !unchanged(&s, &meta)
        {
            return Err(Reason::SourceRetained);
        }
        sys::unlinkat(&a, src.file_name().unwrap(), AtFlags::empty())
            .map_err(|_| Reason::SourceRetained)?;
        Ok((Meta::from_std(final_meta), hash))
    })();
    if published && result.is_err() {
        return Err(Reason::SourceRetained);
    }
    if !published && names(&temp, &own) && remove_own(&temp, &own).is_err() {
        return Err(Reason::CleanupFailed);
    }
    if (!published && b.sync_all().is_ok()) || (published && a.sync_all().is_ok()) {
        let _ = intent.finish();
        if published && result.is_ok() {
            super::journal::complete_retries(src, dst, stamp(&meta), &b);
        }
    }
    result
}
