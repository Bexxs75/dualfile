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

fn find_program(search: &std::ffi::OsStr) -> Option<PathBuf> {
    let dirs: Vec<_> = std::env::split_paths(search)
        .filter(|p| p.is_absolute())
        .collect();
    crate::helpers::find_in_dirs(
        if cfg!(windows) {
            "ffmpeg.exe"
        } else {
            "ffmpeg"
        },
        &dirs,
    )
}

pub fn available() -> bool {
    find_program(&std::env::var_os("PATH").unwrap_or_default()).is_some()
}

fn command(program: &Path, search: &std::ffi::OsStr, work: &Path) -> Command {
    let mut command = Command::new(program);
    command
        .env_clear()
        .env("PATH", search)
        .env("LANG", "C")
        .env("HOME", work)
        .current_dir(work)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    command
}

fn major_version(bytes: &[u8]) -> Option<u32> {
    let text = std::str::from_utf8(bytes).ok()?;
    let version = text
        .strip_prefix("ffmpeg version ")?
        .split_whitespace()
        .next()?;
    version
        .trim_start_matches('n')
        .split('.')
        .next()?
        .parse()
        .ok()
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
    let search = search
        .map(|p| p.as_os_str().to_owned())
        .unwrap_or_else(|| std::env::var_os("PATH").unwrap_or_default());
    let program = find_program(&search).ok_or(ThumbStatus::Unsupported)?;
    let work = crate::archive::WorkDir::create().map_err(|_| ThumbStatus::Unreadable)?;
    let deadline = Instant::now() + timeout;
    // One probe per executable per process, including concurrent thumbnail requests.
    static VERSIONS: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<PathBuf, Option<u32>>>,
    > = std::sync::OnceLock::new();
    let major = {
        let versions = VERSIONS.get_or_init(Default::default);
        let mut versions = loop {
            if job.is_cancelled() {
                return Err(ThumbStatus::Cancelled);
            }
            if Instant::now() >= deadline {
                return Err(ThumbStatus::Unreadable);
            }
            match versions.try_lock() {
                Ok(guard) => break guard,
                Err(std::sync::TryLockError::Poisoned(e)) => break e.into_inner(),
                Err(std::sync::TryLockError::WouldBlock) => {
                    std::thread::sleep(Duration::from_millis(10))
                }
            }
        };
        if let Some(version) = versions.get(&program) {
            *version
        } else {
            let mut probe = command(&program, &search, &work.0);
            probe.arg("-version");
            let bytes = collect(&mut probe, job, deadline)?;
            let version = major_version(&bytes);
            versions.insert(program.clone(), version);
            version
        }
    };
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
    let attempt = |fd: bool| {
        use std::io::Seek;
        let mut input = file.try_clone().map_err(|_| ThumbStatus::Unreadable)?;
        input.rewind().map_err(|_| ThumbStatus::Unreadable)?;
        let mut command = command(&program, &search, &work.0);
        command.stdin(Stdio::from(input));
        // ffmpeg rejects fd numbers in URLs; the fd protocol takes a separate option.
        if fd {
            command.args(["-fd", "0"]);
        }
        command.args([
            "-nostdin",
            "-hide_banner",
            "-loglevel",
            "error",
            "-max_alloc",
            "67108864",
            "-protocol_whitelist",
            if fd { "fd" } else { "pipe" },
            "-f",
            demuxer,
            "-i",
            if fd { "fd:" } else { "pipe:0" },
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
        ]);
        collect(&mut command, job, deadline)
    };
    let data = if major.is_none_or(|v| v >= 6) {
        match attempt(true) {
            Err(ThumbStatus::Unreadable) if Instant::now() < deadline && !job.is_cancelled() => {
                attempt(false)?
            }
            result => result?,
        }
    } else {
        attempt(false)?
    };
    decode_png(data, job)
}

fn collect(
    command: &mut Command,
    job: &JobHandle,
    deadline: Instant,
) -> Result<Vec<u8>, ThumbStatus> {
    if job.is_cancelled() {
        return Err(ThumbStatus::Cancelled);
    }
    if Instant::now() >= deadline {
        return Err(ThumbStatus::Unreadable);
    }
    let mut child = command.spawn().map_err(|_| ThumbStatus::Unreadable)?;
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
    let mut data = Vec::new();
    let outcome = loop {
        if job.is_cancelled() {
            break Err(ThumbStatus::Cancelled);
        }
        if Instant::now() >= deadline {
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
    // Also reap descendants which kept stdout open or outlived their parent.
    #[cfg(unix)]
    if let Some(pid) = rustix::process::Pid::from_raw(child.id() as i32) {
        let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
    }
    if outcome.is_err() {
        let _ = child.kill();
    }
    let _ = child.wait();
    outcome?;
    Ok(data)
}

fn decode_png(data: Vec<u8>, job: &JobHandle) -> Result<DynamicImage, ThumbStatus> {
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
        fs::write(&executable, format!("#!/bin/sh\nif [ \"$1\" = -version ]; then echo 'ffmpeg version 7.0'; exit; fi\n{script}\n")).unwrap();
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
    fn availability_search_requires_an_executable_in_an_absolute_directory() {
        let dir = tempfile::tempdir().unwrap();
        assert!(find_program(dir.path().as_os_str()).is_none());
        let program = dir.path().join("ffmpeg");
        fs::write(&program, "#!/bin/sh\nexit 0\n").unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o600)).unwrap();
        assert!(find_program(dir.path().as_os_str()).is_none());
        fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(find_program(dir.path().as_os_str()), Some(program));
    }

    #[test]
    fn absolute_search_and_version_parsing() {
        assert!(find_program(std::ffi::OsStr::new(":.:relative")).is_none());
        assert_eq!(major_version(b"ffmpeg version 5.1.2 Copyright"), Some(5));
        assert_eq!(major_version(b"ffmpeg version n7.0 Copyright"), Some(7));
        assert_eq!(major_version(b"ffmpeg version git-master"), None);
    }

    #[test]
    fn fd_arguments_environment_and_pipe_fallback() {
        assert!(fake(
            r#"
            [ "$HOME" = "$PWD" ] || exit 1
            [ "$LANG" = C ] || exit 1
            [ -z "$USER" ] || exit 1
            case " $* " in *" -protocol_whitelist fd "*" -i fd: "*) ;; *) exit 1;; esac
            /bin/cat
        "#,
            Duration::from_secs(2)
        )
        .is_ok());
        assert!(fake(
            r#"
            case " $* " in *" -i fd: "*) /bin/head -c 10 >/dev/null; exit 1;; esac
            case " $* " in *" -protocol_whitelist pipe "*" -i pipe:0 "*) /bin/cat;; *) exit 1;; esac
        "#,
            Duration::from_secs(2)
        )
        .is_ok());
    }

    #[test]
    fn real_mp4_with_trailing_index_and_above_image_limit() {
        let Some(program) = find_program(&std::env::var_os("PATH").unwrap_or_default()) else {
            assert!(fake("/bin/cat", Duration::from_secs(2)).is_ok());
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("-trailing-index.mp4");
        let status = Command::new(&program)
            .args([
                "-nostdin",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=1280x720:rate=30",
                "-t",
                "3",
                "-c:v",
                "mpeg4",
                "-q:v",
                "2",
                "-threads",
                "1",
            ])
            .arg(&source)
            .status()
            .unwrap();
        assert!(status.success());
        let bytes = fs::read(&source).unwrap();
        assert!(
            bytes.len() >= 2 * 1024 * 1024,
            "fixture must exceed pipe buffering"
        );
        let atom = |name: &[u8]| bytes.windows(4).position(|w| w == name).unwrap();
        assert!(atom(b"moov") > atom(b"mdat"));
        let image = decode(
            &fs::File::open(&source).unwrap(),
            &source,
            &JobHandle::silent(),
        )
        .unwrap();
        assert_eq!(image.width(), 320);
        let cache = ThumbCache::new(dir.path().join("cache"));
        let limits = ThumbLimits {
            max_file_bytes: 1,
            allow_remote: false,
            cache_limit_bytes: 1024 * 1024,
            network_mount: false,
        };
        let path = crate::vfs::VPath::local(&source).unwrap();
        assert_eq!(
            generate(
                &crate::vfs::LocalVfs,
                &path,
                "large-video",
                &limits,
                &cache,
                &JobHandle::silent()
            )
            .status,
            ThumbStatus::Ok
        );
    }

    #[test]
    fn old_version_uses_pipe_and_probe_is_cached() {
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("ffmpeg");
        let count = dir.path().join("probes");
        fs::write(
            &program,
            format!(
                r#"#!/bin/sh
if [ "$1" = -version ]; then echo probe >> '{}'; echo 'ffmpeg version 5.1'; exit; fi
case " $* " in *" -i pipe:0 "*) /bin/cat;; *) exit 1;; esac
"#,
                count.display()
            ),
        )
        .unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
        let source = dir.path().join("test.mp4");
        let mut bytes = Cursor::new(Vec::new());
        DynamicImage::new_rgb8(2, 2)
            .write_to(&mut bytes, ImageFormat::Png)
            .unwrap();
        fs::write(&source, bytes.into_inner()).unwrap();
        for _ in 0..2 {
            run(
                &fs::File::open(&source).unwrap(),
                &source,
                &JobHandle::silent(),
                Some(dir.path()),
                Duration::from_secs(2),
            )
            .unwrap();
        }
        assert_eq!(fs::read_to_string(count).unwrap(), "probe\n");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn timeout_and_cancellation_kill_descendants_and_clean_workdir() {
        for cancel in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let program = dir.path().join("ffmpeg");
            let pid_file = dir.path().join("child");
            let work_file = dir.path().join("work");
            fs::write(
                &program,
                format!(
                    r#"#!/bin/sh
if [ "$1" = -version ]; then echo 'ffmpeg version 7.0'; exit; fi
echo "$PWD" > '{}'
/bin/sleep 30 &
echo $! > '{}'
wait
"#,
                    work_file.display(),
                    pid_file.display()
                ),
            )
            .unwrap();
            fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
            let source = dir.path().join("test.mp4");
            fs::write(&source, b"input").unwrap();
            let job = JobHandle::silent();
            let cancelling = if cancel {
                let (job, pid_file) = (job.clone(), pid_file.clone());
                Some(std::thread::spawn(move || {
                    let deadline = Instant::now() + Duration::from_secs(2);
                    while !pid_file.exists() && Instant::now() < deadline {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    job.cancel();
                }))
            } else {
                None
            };
            let result = run(
                &fs::File::open(&source).unwrap(),
                &source,
                &job,
                Some(dir.path()),
                if cancel {
                    Duration::from_secs(5)
                } else {
                    Duration::from_millis(200)
                },
            );
            if let Some(thread) = cancelling {
                thread.join().unwrap();
            }
            assert_eq!(
                result.unwrap_err(),
                if cancel {
                    ThumbStatus::Cancelled
                } else {
                    ThumbStatus::Unreadable
                }
            );
            let pid = fs::read_to_string(&pid_file).unwrap();
            let proc_stat = format!("/proc/{}/stat", pid.trim());
            let deadline = Instant::now() + Duration::from_secs(2);
            loop {
                match fs::read_to_string(&proc_stat) {
                    Err(_) => break,
                    Ok(stat) if stat.split_whitespace().nth(2) == Some("Z") => break,
                    _ if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(5)),
                    _ => panic!("descendant is still running"),
                }
            }
            assert!(!Path::new(fs::read_to_string(work_file).unwrap().trim()).exists());
        }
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
