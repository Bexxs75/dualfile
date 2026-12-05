# #64 AppImage relocation — implementation and VM proof

Frozen order: SHA-256 `203efbb58dfd9787f2b3a079bfc93fb27b30023aae022160413efbd0a00bdfa0`.
No commits, pushes or publication are part of this work order.

## Implementation

- `appimage_relocation_status` checks a real regular `$APPIMAGE`, excludes Flatpak and compares canonical paths. Any filename beneath the real Applications directory is already installed. No preferences or suppression variables are written.
- The existing Modal presents EN/DE text, both paths, default **Move and restart**, and **Not now** / Escape. Other startup prompts wait behind it. Active file jobs defer the dialog; the backend also checks the job/update gate and asks to close a separate Settings window.
- Relocation validates destination components with DesktopEntry, streams SHA-256 through the existing core sha2 dependency, creates a 0755 Applications directory, copies to a temporary file there, sets 0755, fsyncs and checks size/hash of source and copy. A matching destination is reused; a different file or symlink is rejected.
- Publication uses `tempfile::persist_noclobber`, rather than overwrite-capable rename. On Unix this can use hardlink/unlink; the complete verified file becomes visible without clobbering a racing destination. This is the explicit implementation deviation from “atomically rename”. No additional dependency was added.
- DesktopEntry installs the menu/icon. Only marked autostart and FileManager1 service Exec lines naming the source are rewritten; disabled flags and other content survive. Foreign references stay unchanged. Snapshot rollback restores modified integration files and removes a newly copied image on installation/spawn/handshake failure. Rollback failures are included in the error. Empty created directories may remain; temporary image files do not.
- The new image starts with cleaned AppImage environment/current directory and a private Unix-socket handoff. Before initializing GTK or either instance guard, it consumes and removes `DUALFILE_RELOCATED_FROM` and the handoff variable, acknowledges readiness and waits for the old PID to disappear (30-second bound). The old process exits through Tauri after successful acknowledgement. The mounted new UI's status query triggers deletion, after both instance guards and setup succeeded. Wrong location/owner/type, symlinks, changed content and identical canonical paths prevent deletion. If startup fails after acknowledgement, the source remains available for manual recovery; the old GUI cannot be resurrected after it exits.

## Updater evidence (installed locked plugin 2.14.1)

Code inspection of `tauri-plugin-updater/src/lib.rs`, `UpdaterExt::updater_builder`, shows `app.env().appimage` passed to `builder.executable_path(appimage)`. `src/updater.rs`, `UpdaterBuilder::build`, uses that executable path directly as `extract_path` on Linux. `Update::install_appimage` moves the old image into a temporary directory on the same filesystem, writes the downloaded AppImage bytes at `extract_path` and restores permissions; write failure restores the old image. Archive payloads likewise unpack the AppImage to that path, not to the archive's versioned name. The existing signature verification remains in place. Thus a start at `~/Applications/Dualfile.AppImage` updates that exact file. Menu, autostart and D-Bus service remain pointed to it. `scripts/build-appimage.sh` names release artifacts with a version, which does not determine the installation path.

## Automated checks

The new core digest test checks a known SHA-256 and length. Tauri unit tests cover canonical prompt eligibility, copy/reuse/collision, permissions, symlink/file rejection, menu/icon installation, owned/foreign references, disabled autostart preservation, rollback and old-file cleanup conditions. Vitest covers prompt/default action, EN/DE, decline and repeat on next mount, IPC invocation, errors and ineligible starts.

Run from this checkout:

```sh
npm run typecheck && npm test && npm run build && cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```

Tauri is a separate workspace; on a host with GTK/WebKit development libraries:

```sh
cd src-tauri
cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```

## KDE and GNOME VM checklist (reviewer)

Use a disposable user profile in each VM and a built, executable AppImage containing this change. Preserve a recovery copy outside that profile.

1. Start a version-named image in Downloads. Verify localized prompt, source/destination, default action, and absence of an opt-out checkbox. Decline or press Escape: app keeps running and source remains. Exit and restart: prompt returns.
2. Enable minimized autostart and default-folder integration. Close Settings. Accept relocation. Expect one new main window, no second-instance forwarding back to the old process, and eventual deletion of the old source. Check `$APPIMAGE` of the new process is the fixed Applications path, permissions are 0755, menu/icon exist and both managed Exec lines name that path. Open a folder externally and log in again to test autostart.
3. Run under a different filename already in Applications and via a symlink pointing there: no relocation prompt. Run a plain binary and Flatpak: no prompt or filesystem changes.
4. Start a newer image in Downloads with different bytes already at the fixed target: no relocation question; both files remain unchanged. Repeat with a symlink or regular file named Applications and a foreign menu entry: no question, diagnostic reason only. With unwritable menu directories or no free destination space, any attempted relocation must fail without a temporary image or partial launcher changes.
5. Put byte-identical image at the target: reuse it. Place foreign unmarked autostart/service files: verify bytes unchanged. For owned disabled autostart, verify it stays disabled after relocation.
6. Force the new image to fail before handshake: old GUI remains and integrations roll back. Force failure after handshake but before new UI: old file remains for recovery. Test tray/minimized starts and simultaneous second launches; no duplicate settings writers. A competing third instance may win the normal single-instance race; then the old source must remain.
7. On a disposable signed release/update channel, update the relocated image. Verify signature checks, replacement at the fixed path, permissions, automatic restart and unchanged menu/autostart/default-folder launch paths. Confirm the new version and that the relocation question stays absent.
8. For cleanup conditions, start the new image with `DUALFILE_RELOCATED_FROM` pointing respectively to an identical owned file, changed file, symlink, directory, missing file and the new image itself. Only the first may disappear. A start outside Applications or in Flatpak must ignore cleanup. Verify the one-shot variable is removed before subprocesses launch.

## Proof results in this checkout (2026-12-05)

| Check | Result |
| --- | --- |
| `npm run typecheck` | Passed; also passed after final UI changes. |
| `npm test` | 92 files passed, 1 skipped; 1,751 tests passed, 1 skipped. |
| Focused final UI/system tests | 3 files, 63 tests passed. |
| `npm run build` | Passed, including final rebuild. Vite reports a large chunk and an ineffective dynamic import of the Tauri window module. |
| Root `cargo fmt --check` | Passed. |
| Root `cargo clippy --workspace --all-targets -- -D warnings` | Passed. |
| Root `cargo test --workspace` | Failed: 572 core tests passed, `lister::tests::a_unix_socket_is_refused` failed because the sandbox denies Unix socket creation (`Operation not permitted`). The remaining workspace test binaries were not reached. The new known-SHA-256 test passed. |
| `cd src-tauri && cargo fmt --check` | Passed, including final source. |
| Tauri Clippy (`--offline`) | Blocked before application compilation: `glib-sys` cannot run `pkg-config` (command missing). Full Tauri tests therefore deferred to the reviewer per the order. |
| Additional GTK-free filesystem harness | 31 tests passed, including all 6 relocation filesystem tests plus existing DesktopEntry/Autostart tests. Temporary harness used the actual desktop/autostart modules and extracted filesystem code from the relocation module; Tauri command wrappers and process handoff were excluded. This does **not** substitute for compiling/testing the Tauri app. |
| `git diff --check` | Passed. |

The exact agreed proof chain was executed; its final cargo-test stage exited 101. No failing assertion was suppressed or production requirement weakened to make it pass. No commit, push, publish, package installation, VM operation or edit to another checkout was performed. No approval was requested. The Unix socket denial also prevents exercising the real handoff in this sandbox. Full Tauri compilation, real process handoff/single-instance behavior, filesystem failures on real mounts and signed updates remain VM/reviewer proof obligations.

Explicit deviations/limits: no-clobber publication instead of rename; empty created directories may remain after rollback; failure after acknowledged handoff retains the old file for recovery rather than restoring the old GUI. All are described above. No new dependencies or persistent opt-out were added.

## Files changed

- `CHANGELOG.md`
- `crates/dualfile-core/src/file_digest.rs`
- `crates/dualfile-core/src/lib.rs`
- `docs/plans/064-appimage-relocate.md`
- `docs/wiki/settings-updates.md`
- `src-tauri/build.rs`
- `src-tauri/capabilities/default.json`
- `src-tauri/permissions/autogenerated/appimage_relocate.toml`
- `src-tauri/permissions/autogenerated/appimage_relocation_status.toml`
- `src-tauri/src/appimage_relocation.rs`
- `src-tauri/src/desktop_entry.rs`
- `src-tauri/src/folder_integration.rs`
- `src-tauri/src/lib.rs`
- `src-tauri/src/system.rs`
- `src/app/system.test.ts`
- `src/components/dialogs/AppImageRelocation.test.tsx`
- `src/components/dialogs/AppImageRelocation.tsx`
- `src/components/dialogs/SystemDialogs.tsx`
- `src/i18n/de.ts`
- `src/i18n/en.ts`
- `src/ipc/mock.ts`
- `src/ipc/system.ts`
- `src/ipc/tauri.ts`

## Package 2 — independent review fixes (2026-12-05)

Frozen order SHA-256: `0a5ae701cf1930eaafca043f0a649b16cb1f0db43e3d167c05088311b21277a5`.
The current explicit instruction overrides the frozen order's commit instruction: no commit, push or publication.

| Item | Implementation and regression proof |
| --- | --- |
| H1 | Read-only preflight returns `needed=false` and a diagnostic `blocked` code for differing targets, file/symlink Applications, disallowed paths and foreign menu entries. Identical destinations remain eligible. Rust test covers each case, including an invalid source path. Status-query failure also stays out of the dialog. |
| M1 | DesktopEntry rejects final symlinks and path traversal; existing parent components may resolve within canonical HOME. Snapshots now validate against actual HOME, including configured XDG paths. Test relocates through both symlinked `.config` and `.local`; existing outside-HOME rejection tests remain. |
| M2 | Cleanup scans menu and Desktop launchers for unmarked Exec/TryExec references (raw and desktop-escaped paths). Matching launchers retain the old image with a diagnostic; unreadable entries conservatively prevent deletion. Tests cover both keys in both directories. |
| M3 | UI awaits `controller.saveNow(true)` before relocation; rejection logs a warning and still proceeds. Test holds the save promise, asserts no premature IPC, then rejects it and verifies relocation. |
| M4 | Added ready/timeout/early-exit/wrong-ready handshake test, two distinct identical images outside Applications cleanup test, no-clobber publication race test, and rendered SystemUpdates tests for both deferred startup questions. |
| N1 | `/proc/<pid>/stat` zombie state counts as exited, including names with parentheses. A receive-handoff error no longer returns from application startup; the frontend reports a localized toast when available. Tests cover zombie parsing and the toast. No old-file cleanup is armed after a failed handoff. |
| N2 | Spawn uses `process_group(0)`; handshake helper-process test also asserts its process group. Terminal behavior remains a VM check. |
| N3 | Copies use `.Dualfile-relocate-`; subsequent attempts remove owned regular remnants with that prefix, including when reusing an existing target. Publication fsyncs the target directory. Tests cover stale-file cleanup and racing publication. |
| N6 | Command errors expose codes; dialog maps known codes to EN/DE messages and uses a generic localized fallback for unknown details. Busy state has `role="status"`. Tests cover English busy text, localized failures and hidden raw backend details. |
| 10 | Additional VM steps below; not executed in this sandbox. |

Additional KDE/GNOME VM checks:

9. Put a newer version in Downloads while a different image occupies `~/Applications/Dualfile.AppImage`. Start it twice: no relocation question and no overwrite; diagnostic log records the blocked reason.
10. Symlink `.config` and `.local` (or `.local/share/applications`) into a stow/home-manager tree **inside HOME**. Enable managed autostart, relocate and verify menu/autostart targets. A final symlinked launcher or a resolved path outside HOME must be rejected.
11. Add an unmarked Gear Lever launcher naming the old image in Exec or TryExec. Relocate: new image runs, but old image and the foreign launcher remain usable and untouched.
12. Launch from a terminal, relocate, then close that terminal: the new application remains running. Also force receiver handshake failure after acknowledgment: startup continues and, when its UI mounts, a localized warning appears; old image is retained.

Package 2 proof and limitations:

- Full agreed root command executed on final source: `npm run typecheck && npm test && npm run build && cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`.
  - Typecheck passed; Vitest: **92 files passed, 1 skipped; 1,757 tests passed, 1 skipped**.
  - Production build passed; existing large-chunk and ineffective-dynamic-import warnings remain.
  - Root formatting and Clippy passed.
  - Root tests: **572 passed, 1 failed**, `lister::tests::a_unix_socket_is_refused`, because Unix socket creation is denied with `Operation not permitted`. Chain exit status: **101**; later workspace test binaries were not reached.
  - `git diff --check` passed.
- Tauri `cargo fmt --check` passes. Tauri Clippy stops in GLib/GObject/GIO build scripts because `pkg-config` is absent; the complete Tauri app and its tests could not be compiled here.
- A temporary GTK-free harness at `/tmp/dualfile-064-p2-harness` compiles the actual DesktopEntry/Autostart modules and the current relocation module with only Tauri command wrappers removed. **38 tests pass; 1 handshake test fails at UnixListener::bind with EPERM**. Harness Clippy also passed (`--all-targets -- -A dead-code -D warnings`; dead-code allowance is solely for functions whose Tauri callers were removed from the harness). This harness does not substitute for the Tauri build. No test was disabled to hide the denial.
- No dependency installation, external checkout change, commit, push, publication or VM operation was performed. No approval was requested.
- No product requirement was redesigned. The already documented no-clobber publication and rollback limits remain. A warning after receiver failure requires a main UI to mount; single-instance arbitration and actual terminal/desktop behavior require VM verification. The process-group assertion is present but is blocked along with the socket test in this sandbox.

Package 2 changed files: `src-tauri/src/appimage_relocation.rs`, `src-tauri/src/desktop_entry.rs`, `src-tauri/src/lib.rs`, `src/app.system.test.tsx`, `src/components/dialogs/AppImageRelocation.tsx`, `src/components/dialogs/AppImageRelocation.test.tsx`, `src/i18n/en.ts`, `src/i18n/de.ts`, `src/ipc/system.ts`, and this document.
