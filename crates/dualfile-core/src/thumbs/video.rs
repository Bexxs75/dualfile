//! Optional system ffmpeg, with no shell and no input protocols except the supplied file descriptor.
use super::*;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Instant;

pub fn supported(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|s| s.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("mp4" | "mkv" | "mov" | "avi" | "webm" | "m4v")
    )
}

pub(super) fn available() -> bool {
    let dirs: Vec<_> =
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).collect();
    crate::helpers::find_in_dirs(
        if cfg!(windows) {
            "ffmpeg.exe"
        } else {
            "ffmpeg"
        },
        &dirs,
    )
    .is_some()
}

pub(super) fn decode(
    file: &fs::File,
    path: &Path,
    job: &JobHandle,
) -> Result<DynamicImage, ThumbStatus> {
    run(file, path, job, None, Duration::from_secs(10))
}

fn run(
    file: &fs::File,
    path: &Path,
    job: &JobHandle,
    search: Option<&Path>,
    timeout: Duration,
) -> Result<DynamicImage, ThumbStatus> {
    let extension = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let demuxer = match extension.as_str() {
        "avi" => "avi",
        "mkv" | "webm" => "matroska",
        _ => "mov",
    };
    let mut command = Command::new("ffmpeg");
    if let Some(search) = search {
        command.env("PATH", search);
    }
    let mut child = command
        .args([
            "-nostdin",
            "-hide_banner",
            "-loglevel",
            "error",
            "-max_alloc",
            "67108864",
            "-protocol_whitelist",
            "pipe",
            "-f",
            demuxer,
            "-i",
            "pipe:0",
            "-ss",
            "1",
            "-frames:v",
            "1",
            "-an",
            "-sn",
            "-dn",
            "-threads",
            "1",
            "-vf",
            "scale=320:320:force_original_aspect_ratio=decrease",
            "-f",
            "image2pipe",
            "-vcodec",
            "png",
            "pipe:1",
        ])
        .stdin(Stdio::from(
            file.try_clone().map_err(|_| ThumbStatus::Unreadable)?,
        ))
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| {
            if e.kind() == io::ErrorKind::NotFound {
                ThumbStatus::Unsupported
            } else {
                ThumbStatus::Unreadable
            }
        })?;
    let mut stdout = child.stdout.take().unwrap();
    let (send, receive) = mpsc::sync_channel(1);
    // A bounded channel keeps both the pipe reader and the collected PNG bounded.
    std::thread::spawn(move || loop {
        let mut buf = vec![0; 8192];
        match stdout.read(&mut buf) {
            Ok(n) => {
                buf.truncate(n);
                if send.send(Ok(buf)).is_err() || n == 0 {
                    break;
                }
            }
            Err(e) => {
                let _ = send.send(Err(e));
                break;
            }
        }
    });
    let start = Instant::now();
    let mut data = Vec::new();
    let outcome = loop {
        if job.is_cancelled() {
            break Err(ThumbStatus::Cancelled);
        }
        if start.elapsed() >= timeout {
            break Err(ThumbStatus::Unreadable);
        }
        match receive.recv_timeout(Duration::from_millis(10)) {
            Ok(Ok(chunk)) if chunk.is_empty() => {
                // EOF alone does not mean the child exited: keep the same hard deadline.
                match child.try_wait() {
                    Ok(Some(status)) if status.success() => break Ok(()),
                    Ok(Some(_)) | Err(_) => break Err(ThumbStatus::Unreadable),
                    Ok(None) => std::thread::sleep(Duration::from_millis(10)),
                }
            }
            Ok(Ok(chunk)) => {
                if data.len() + chunk.len() > 1 << 20 {
                    break Err(ThumbStatus::Unreadable);
                }
                data.extend_from_slice(&chunk);
            }
            Ok(Err(_)) => break Err(ThumbStatus::Unreadable),
            Err(mpsc::RecvTimeoutError::Disconnected) => match child.try_wait() {
                Ok(Some(status)) if status.success() => break Ok(()),
                Ok(Some(_)) | Err(_) => break Err(ThumbStatus::Unreadable),
                Ok(None) => std::thread::sleep(Duration::from_millis(10)),
            },
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    };
    if outcome.is_err() {
        let _ = child.kill();
    }
    let _ = child.wait();
    outcome?;
    let (width, height) = image::ImageReader::with_format(Cursor::new(&data), ImageFormat::Png)
        .into_dimensions()
        .map_err(|_| ThumbStatus::Unreadable)?;
    if width > EDGE || height > EDGE {
        return Err(ThumbStatus::Unreadable);
    }
    let size = data.len() as u64;
    let img = decode_stream(
        Cursor::new(data),
        size,
        ImageFormat::Png,
        job,
        &AtomicU64::new(0),
    )
    .map_err(|_| ThumbStatus::Unreadable)?;
    if img.width() > EDGE || img.height() > EDGE {
        return Err(ThumbStatus::Unreadable);
    }
    Ok(img)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn fake(script: &str, timeout: Duration) -> Result<DynamicImage, ThumbStatus> {
        let dir = tempfile::tempdir().unwrap();
        let executable = dir.path().join("ffmpeg");
        fs::write(&executable, format!("#!/bin/sh\n{script}\n")).unwrap();
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o700)).unwrap();
        let source = dir.path().join("-source.mp4");
        let png = DynamicImage::new_rgb8(2, 2);
        let mut bytes = Cursor::new(Vec::new());
        png.write_to(&mut bytes, ImageFormat::Png).unwrap();
        fs::write(&source, bytes.into_inner()).unwrap();
        run(
            &fs::File::open(&source).unwrap(),
            &source,
            &JobHandle::silent(),
            Some(dir.path()),
            timeout,
        )
    }

    #[test]
    fn fake_success_and_broken_output() {
        assert_eq!(fake("/bin/cat", Duration::from_secs(2)).unwrap().width(), 2);
        assert_eq!(
            fake("printf broken", Duration::from_secs(2)).unwrap_err(),
            ThumbStatus::Unreadable
        );
    }

    #[test]
    fn hanging_child_is_killed_and_reaped() {
        let start = Instant::now();
        assert_eq!(
            fake("exec /bin/sleep 30", Duration::from_millis(100)).unwrap_err(),
            ThumbStatus::Unreadable
        );
        assert!(start.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn missing_helper_is_unsupported() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("a.mp4");
        fs::write(&source, b"x").unwrap();
        assert_eq!(
            run(
                &fs::File::open(&source).unwrap(),
                &source,
                &JobHandle::silent(),
                Some(dir.path()),
                Duration::from_secs(1)
            )
            .unwrap_err(),
            ThumbStatus::Unsupported
        );
    }

    #[test]
    fn excessive_output_and_dimensions_are_rejected() {
        assert_eq!(
            fake("/bin/head -c 2000000 /dev/zero", Duration::from_secs(2)).unwrap_err(),
            ThumbStatus::Unreadable
        );
    }
}
