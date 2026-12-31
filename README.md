<p align="center"><img src=".github/logo.png" alt="Dualfile" width="120"></p>

<h1 align="center">Dualfile</h1>

<p align="center"><strong>A keyboard-first, two-pane file manager for Linux: local folders, archives and servers side by side, and files that arrive intact.</strong></p>

<p align="center">
  <a href="https://github.com/Bexxs75/dualfile/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/Bexxs75/dualfile/actions/workflows/ci.yml/badge.svg?branch=main"></a>
  <a href="https://github.com/Bexxs75/dualfile/releases/latest"><img alt="Release" src="https://img.shields.io/github/v/release/Bexxs75/dualfile"></a>
  <a href="https://github.com/Bexxs75/dualfile/releases"><img alt="Downloads" src="https://img.shields.io/github/downloads/Bexxs75/dualfile/total?label=downloads&color=brightgreen"></a>
  <a href="LICENSE"><img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-blue"></a>
  <img alt="Platform: Linux x86_64 and arm64" src="https://img.shields.io/badge/platform-Linux%20x86__64%20%7C%20arm64-555">
  <img alt="Made with Rust and Tauri 2" src="https://img.shields.io/badge/Made%20with-Rust%20%26%20Tauri%202-orange">
  <a href="https://discord.gg/CutTkXaJBf"><img alt="Join the Dualfile Discord" src="https://img.shields.io/badge/chat-Discord-5865F2?logo=discord&logoColor=white"></a>
</p>

## Why Dualfile

- **Move files safely.** Copy and move run as background jobs, moves between drives and to or from servers are read back and compared before the source is deleted, and Undo checks every item before it touches anything, then lists what was restored and what was skipped and why.
- **One view for everything you work with.** Local folders, archives (ZIP, 7Z, TAR, RAR) and servers (SFTP, FTP/FTPS, SMB, WebDAV, NFS) open in the same two panes, so copying between local folders and servers is just F5.
- **Keyboard first, at home on modern Linux.** Function keys, rebindable shortcuts and a command palette; runs on Wayland and X11 with KDE Plasma and GNOME. MIT-licensed, with a Rust core.

<p align="center"><img src="docs/screenshots/demo.gif" alt="Dualfile demo: photos are selected in the left pane with Space, F5 copies them to an SFTP server in the right pane, and the copy runs as a background job with progress while the user keeps working."></p>

## Screenshots

<p align="center"><img src="docs/screenshots/dual-pane.png" alt="Dualfile main window: two file panes with tabs, a toolbar with command palette and a function-key bar"></p>

<table>
  <tr>
    <td align="center"><img src="docs/screenshots/thumbnails.png" alt="One pane switched to the thumbnail view showing photo previews, the other in the details view"><br><sub>Thumbnail view in one pane, details in the other</sub></td>
    <td align="center"><img src="docs/screenshots/viewer.png" alt="The internal file viewer with Text, Hex and Image/media modes"><br><sub>Internal viewer: text, hex, image/media</sub></td>
  </tr>
  <tr>
    <td align="center" colspan="2"><img src="docs/screenshots/settings.png" alt="Settings window on the Appearance page with themes, accent color and font options"><br><sub>Settings with themes, accent color and a live file-list preview</sub></td>
  </tr>
</table>

## For Total Commander, Double Commander and Midnight Commander users

The layout and the keys will feel familiar: two panes, F3 view, F4 edit, F5 copy, F6 move, F7 new folder, F8 delete, Tab to switch panes, Insert or Space to select, `+`/`-`/`*` to select by pattern. A few things work differently. Each pane has its own tabs. F8 and Delete move to the trash (always with a confirmation), while permanent deletion is Shift+F8 with its own dialog. Archives and servers open as folders in the same pane, with saved connections in a sidebar. Shortcuts can be rebound in Settings, and `Ctrl+K` opens a command palette.

## What you can do with it

**Move and organize files**

- Copy, move, rename and delete in background jobs with pause/resume and progress; optional SHA-256 verification of transfers (since 0.1.0).
- Moving between drives and to or from servers reads every copy back and compares it before the source is deleted; if that cannot be proven, the source stays (0.9.0).
- Review a copy or move before it starts: one row per selected item, editable target names, conflicts marked. By default it appears on conflicts; Shift+F5 / Shift+F6 always show it (0.8.0).
- Undo with a per-item check and a report of restored and skipped items (0.6.0), also on SFTP, FTP, SMB and WebDAV connections (0.8.0). Uploads to FTP, NFS and WebDAV cannot be undone, and uploads to SFTP and SMB only if they were verified (0.9.0).
- Review before anything changes: multi-rename, folder sync and duplicate cleanup show one row per item with source and target, conflicts are marked, and rows can be deselected (0.6.0).
- Sort files into folders by rules (extension, name pattern, file type, date, size), with a review first. Unclear files stay unassigned and are never guessed; a template sorts photos by EXIF capture date (0.6.0). Sorting also works across local drives, with verified copies (0.8.0).
- Multi-rename with a preview, including EXIF capture date and ID3 tag placeholders (0.2.0, 0.5.3).
- Create files and folders, duplicate a file in place, and use a built-in Trash view with restore (0.3.6, 0.4.4, 0.4.9).

**Start programs and your own tools**

- Start programs, AppImages and scripts that have the execute permission with a double click or Enter. Dualfile asks first and shows the full path (this can be switched off), and offers to add the missing permission to a downloaded AppImage or program. Local files only (0.9.1).
- Your own tools: run external programs with files and folders from both panes, with placeholders such as `%fl`, `%dr` or `%mc` and an optional key. Local files only (0.9.0, 0.9.1).
- Your own toolbar buttons with an icon and a text for any command, including your tools, bookmarks and saved filters (0.9.0).

**Connect and compare**

- Native SFTP, FTP/FTPS, SMB, WebDAV and NFS connections with saved profiles and server-certificate and host-key confirmation (0.1.0, 0.2.0, 0.2.5).
- Network locations known to your desktop (Dolphin places, GNOME Files bookmarks) appear in the sidebar; optional discovery of SMB, NFS, SFTP and WebDAV services on the local network (built-in mDNS, Avahi optional; off by default) (0.3.5, 0.3.8, 0.8.0).
- Turn a network location mounted by your desktop (GVfs, KIO-FUSE) into a Dualfile connection and continue in the same folder; no password is copied (0.8.0).
- Compare and synchronize two folders, compare two text files (0.1.0).
- Browse ZIP, 7Z, TAR (including GZ/BZ2/XZ) and RAR archives like folders, open a file inside an archive without unpacking, and extract with a right-click (0.4.5 to 0.4.13). The AppImage ships its own 7-Zip for RAR.

**Find and look**

- Mark a folder with Space to see its size in the size column (local drives only, 0.10.0).
- Copy, cut and paste files with Ctrl+C, Ctrl+X and Ctrl+V or the context menu (0.11.0).
- Optionally select entries with the right mouse button (0.10.0).
- Thumbnail view with three sizes, remembered per folder; previews for common image formats, SVG, TIFF, RAW (embedded JPEG) and, if ffmpeg is installed, video (0.5.0, 0.5.1).
- Internal viewer with text, hex and image/media modes, and a quick view (0.1.0).
- Find files by name and content (Ctrl+Shift+S). Results open in their own tab where you can sort, filter, open, view and compare them; local results can also be copied, renamed, moved, trashed, deleted or dragged out; searching on servers is not possible yet (0.9.0, 0.10.0, 0.11.0).
- Filter chips (type, size, modified, extension) with saved filters; duplicate-file and similar-image search; disk usage by file type (0.2.0, 0.5.3, 0.6.0).
- File properties show the kind of file and, on request, check it against the content (0.8.0).
- Shared exclusion rules for duplicates, disk usage, similar images and folder comparison (0.6.0).

**Work your way**

- Drag files out of Dualfile into other Linux apps, and drop files from other apps into a pane (0.3.6, 0.7.0); drag tabs to reorder them or onto the other pane; lock tabs to a folder, marked with a pin in the path bar (0.2.0, 0.7.2, 0.9.0).
- Stretch the active pane to the full width, for example for long paths in search results (0.9.1).
- Dualfile's own title bar on Wayland with KDE and GNOME, so minimizing to the tray leaves no task bar entry (0.8.0).
- Command palette (`Ctrl+K`), rebindable shortcuts, bookmarks, and an embedded terminal below the panes (Ctrl+`) (0.2.0, 0.2.2).
- Places sidebar with mounts, XDG folders, bookmarks, connections and removable devices (0.3.5).
- Optional setting to open folders from other programs, such as "Show in folder" in a browser, in Dualfile (0.4.14, 0.4.15).
- Eleven themes (Slate, Paper, Workshop, White, Spaceship, Graphite, Silver, Comet, Cream, Mocha, Nebula), accent colors, font and density settings, per-pane tint; English and German interface.
- A system check for optional helper programs, with install commands for your distribution (0.8.0).
- A log file for troubleshooting with an anonymizing viewer (Settings → Info & Help).

## Download

[Download from GitHub Releases](https://github.com/Bexxs75/dualfile/releases/latest). Each release has these files:

| Format | Available |
|---|---|
| Linux x86_64 AppImage (`Dualfile-<version>-x86_64.AppImage`) | Yes |
| Linux arm64 AppImage (`Dualfile-<version>-aarch64.AppImage`, Raspberry Pi) | Yes |
| Linux x86_64 tar.gz (`Dualfile-<version>-x86_64.tar.gz`) | Yes |
| Linux arm64 tar.gz (`Dualfile-<version>-aarch64.tar.gz`) | Yes |

For an AppImage, make the downloaded file executable and run it. A tar.gz extracts to a `Dualfile-<version>-<arch>/` folder; start it with `./Dualfile-<version>-<arch>/AppRun`. Check the release notes and checksums first.

## Compatibility and requirements

Linux with a graphical desktop (Wayland or X11). KDE Plasma and GNOME integration includes importing system places; this is not a guarantee for every desktop/distribution combination. The Tauri shell uses GTK 3 and WebKitGTK 4.1. AppImage execution may require FUSE 2, or extraction on systems without FUSE. RAR browsing uses the 7-Zip shipped in the AppImage; other builds need an installed `7z` or `unrar` helper. Persistent remote credentials use the Linux desktop keyring (Secret Service/KWallet). Video thumbnails need `ffmpeg` on the system.

Enable the notification-area icon in Settings → General (off by default). Closing hides the window in the tray. Use the tray menu to reopen Dualfile or quit. If no tray is available, the window minimizes normally. GNOME may require an AppIndicator extension.

Settings → General → Window → Title bar takes effect after a restart. Automatic uses Dualfile’s title bar on Wayland and the system title bar on X11. You can also choose either title bar explicitly. With the tray enabled, Dualfile’s minimize button hides the window and removes its task bar entry. On X11, system minimization does the same. On Wayland (KDE Plasma, GNOME), minimizing via the system title bar or desktop keeps the task bar entry because the compositor does not report minimization to apps.

Settings also lets you add or remove the user-local start-menu entry. The startup prompt appears at most three times.

## Is it safe to install?

The source is available for inspection, and the shipped dependencies are listed in [THIRD-PARTY-LICENSES.md](THIRD-PARTY-LICENSES.md). Release assets are built by the GitHub Actions release workflow. The workflow signs each AppImage with the Tauri updater key and publishes a `latest.json` and a `SHA256SUMS` file next to the downloads. The in-app updater verifies that signature before it installs an update; the AppImage download itself is not signed in a way your system checks.

An AppImage is executable software, not a sandbox. Download only from the official release page. To check a download against the checksum file:

```sh
sha256sum --check --ignore-missing SHA256SUMS
```

Run this in the directory containing the checksum file and downloaded assets. A matching checksum detects a damaged or changed download; because the checksum file comes from the same page, it does not prove publisher identity or absence of bugs. Keep backups when testing file operations. Report vulnerabilities through [SECURITY.md](SECURITY.md).

## Updates

Settings → Info & Help shows the installed version and offers a manual check. An optional startup check runs once without blocking the app. An available update shows a banner with release notes, Update and Later; Later suppresses that version until a newer one arrives. Installation requires an explicit click and no active file jobs. AppImage updates show progress, can be cancelled before installation, and restart Dualfile afterwards. Other launch formats open the release page instead.

## Keyboard shortcuts

Defaults from [`src/state/keymap.ts`](src/state/keymap.ts); most can be rebound in Settings → Keyboard, and file-list shortcuts depend on focus.

| Key | Action |
|---|---|
| Tab | Switch pane |
| Enter / Backspace / Alt+Up | Open / parent folder / parent folder |
| Alt+Left / Alt+Right | Back / forward |
| Insert or Space | Toggle selection |
| `+` / `-` / `*` | Select by pattern / deselect by pattern / invert selection |
| Ctrl+A | Select all |
| F2 | Rename |
| F3 / Ctrl+Q | Viewer / quick view |
| F4 | Edit |
| F5 / F6 | Copy / move |
| Ctrl+C / Ctrl+X / Ctrl+V | Copy / cut / paste files within Dualfile. Search results and archives are source-only. Selected text takes priority. |
| Shift+F5 / Shift+F6 | Copy / move, always with the review |
| F7 / Shift+F7 | New folder / new empty file |
| F8 / Delete | Move to trash |
| Shift+F8 / Shift+Delete | Permanent deletion dialog |
| F9 / Shift+F9 | Show or hide sidebar / switch icon rail |
| Ctrl+T / Ctrl+W / Ctrl+Tab | New / close / next tab |
| Alt+1 … Alt+9 | Open bookmark 1 to 9 |
| Ctrl+L | Edit path |
| Ctrl+R / Ctrl+H | Refresh / show hidden files |
| Ctrl+U | Swap panes |
| Ctrl+Z / Ctrl+Shift+Z | Undo / undo history |
| Ctrl+M | Multi-rename |
| Ctrl+Shift+P | Pack |
| Ctrl+Shift+D / Ctrl+Shift+F | Compare directories / compare files |
| Ctrl+Shift+S | Find files |
| Ctrl+Shift+1 / Ctrl+Shift+2 | Details / thumbnail view |
| Ctrl+` | Terminal |
| Ctrl+D | Add folder to / remove it from Places |
| Ctrl+K | Command palette |

## Documentation

- [Changelog](CHANGELOG.md), [contribution guide](CONTRIBUTING.md), [security policy](SECURITY.md).
- [Third-party license inventory](THIRD-PARTY-LICENSES.md). Regenerate with `scripts/gen-third-party.py`; Rust licenses come from the local Cargo registry cache (populated by a build) or a `--vendor` mirror.

## Contributing

Bug reports and proposals are welcome in English through [GitHub Issues](https://github.com/Bexxs75/dualfile/issues). Read [CONTRIBUTING.md](CONTRIBUTING.md) and the [Code of Conduct](CODE_OF_CONDUCT.md). Remove private data from examples and screenshots.

## Status

Dualfile is in active development; the current version is shown by the Release badge above, and the [changelog](CHANGELOG.md) lists every change. Releases are built and signed by CI, and the CI workflow on `main` currently passes. Dualfile is still young software, so keep backups of important data and report anything that surprises you.

## Tech stack

Rust workspaces (`dualfile-core`, `dualfile-remote` and a separate Tauri shell), Tauri 2, React 19, TypeScript, Vite, Tailwind CSS and Lucide icons. Unit/component tests use Cargo and Vitest.

## Development

Use Node.js 24 (the locked Vitest requires at least 22.12 in its supported release lines), npm, Python 3.11+ for the license generator, and Rust with rustfmt/clippy. No fixed Rust version is declared yet; workflows currently use `stable`.

On Ubuntu 22.04, the workflow installs `build-essential`, `pkg-config`, `libwebkit2gtk-4.1-dev`, `libgtk-3-dev`, `libssl-dev`, `libdbus-1-dev`, `libxdo-dev`, `libayatana-appindicator3-dev`, `librsvg2-dev` and `patchelf`. AppImage packaging additionally uses `libfuse2`, `file`, `curl`, `desktop-file-utils` and an executable `appimagetool`.

```sh
npm ci
npm run dev                 # browser UI with mock backend
npm run tauri dev           # native application
npm run typecheck
npm test
npm run build
cargo fmt --check
cargo clippy --workspace -- -D warnings
cargo test --workspace
# Repeat Rust checks in src-tauri, which is a separate workspace.
python3 scripts/test_make_latest_json.py
python3 scripts/gen-third-party.py
# Set APPIMAGETOOL to your installed executable before running:
bash scripts/build-appimage.sh
```

The AppImage script writes to `dist-appimage/` by default and repacks Tauri's AppDir for Linux graphics compatibility. Any updater signature must be made **after** that final repack.

## Project structure

| Path | Purpose |
|---|---|
| `crates/dualfile-core/` | File operations, archives, search, comparison, undo and disk tools |
| `crates/dualfile-remote/` | Native remote protocols |
| `src-tauri/` | Desktop shell, IPC and packaging |
| `src/` | React interface, state, themes and translations |
| `scripts/` | Packaging, updater manifest and license inventory |
| `.github/` | Issue/PR templates and CI/draft-release workflows |

## License

[MIT](LICENSE), copyright 2026 Dualfile contributors. Dependencies retain their own licenses; see [THIRD-PARTY-LICENSES.md](THIRD-PARTY-LICENSES.md).

## Support

Dualfile is free and open source. If it helps you, you can support development:

[![Support on Ko-fi](https://ko-fi.com/img/githubbutton_sm.svg)](https://ko-fi.com/V7W12ALQE3)
