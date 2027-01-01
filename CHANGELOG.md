# Changelog

Notable changes follow the [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) structure.
This reconstruction groups local history and package reports; `0.1.0` is a pre-release development baseline, not a published-release claim.

## [Unreleased]

### Fixed

- Overwriting from the copy and move plan replaces only the file that was shown: the target is checked again right before it is replaced, past any cached listing and on WebDAV bound to its revision. Pipes, sockets and device files are never offered for overwriting. Holding Space approves one row only, and a choice that no longer applies does not count towards the space needed.

## [0.12.2] - 2027-01-01

### Added

- The copy and move plan can overwrite an existing file: choose **Overwrite** in its row. Nothing is replaced unless chosen. This works for files, not for folders or within the same folder.

### Changed

- The connections dialog is tidier: one row per connection with its buttons aligned, and the import actions below the list.

## [0.12.1] - 2027-01-01

### Fixed

- On a smartphone, F8 now asks whether to delete permanently. Before, moving to the trash failed with "not found".
- On a smartphone, an existing file can be overwritten. Before, Dualfile failed because the phone cannot set file permissions.
- The log now records the exact cause when a file cannot be copied, also when it is skipped.

## [0.12.0] - 2027-01-01

### Added

- Smartphones connected by USB (MTP) appear under Devices in the sidebar; a click mounts and opens them, and the context menu unmounts them. This needs GVfs with MTP support (`gvfs` and `gvfs-mtp`).
- On KDE, if a phone cannot be opened because KDE is probably holding it, Dualfile offers a button that stops KDE’s `kiod6` service and opens the phone.

## [0.11.4] - 2026-12-31

### Fixed

- The plan review dialog has space between its content and the window edge again, and scrolls in small windows.
- The undo notice no longer covers the buttons of the plan review dialog.
- The plan review dialog shows server and archive paths in readable form instead of the internal one, and the first column heading is readable.

## [0.11.3] - 2026-12-31

### Changed

- Updated many of the libraries Dualfile is built on, among them those for FTP, SFTP, SMB, NFS and WebDAV connections, 7z archives and SVG thumbnails.

### Fixed

- Dragging files into browsers, mail or office programs no longer offers them a link to an internal placeholder address.
- XFCE: dragging files into Thunar now copies them instead of moving them. Hold Shift before you start dragging to move.
- A folder no longer opens by itself after you drag files out of the Dualfile window.

## [0.11.2] - 2026-12-30

### Fixed

- Files dragged out of Dualfile can now be read by sandboxed programs (Flatpak, Snap) that have no access to their folder.
- Dragging several files to Caja or Nemo now copies all of them. Before, Caja received only the first file and Nemo created a link instead of a copy.

## [0.11.1] - 2026-12-30

### Security

- Updated libraries with published security advisories, among them the XML parser used for WebDAV server responses and parts of the SSH implementation.

### Fixed

- Starting Dualfile and refreshing the connection list no longer prompt you to unlock the keychain. Dualfile asks again if a saved SFTP key passphrase is wrong.
- Dualfile warns you when a password you asked to save can only be kept for the current session.
- The copy dialog shows file sizes for files dragged in from other apps. Move previews include selected files even when moving them needs no extra disk space.
- The drop frame clears when a native drop lands outside a drop target.
- Space measures a folder after you click it and still toggles its selection.
- A failed copy or cut clears the previous file selection from the clipboard.
- A temporary read error no longer removes files left on the clipboard after a partial move.
- Holding Shift before you start dragging a file now moves it. Before, no drag started at all.

## [0.11.0] - 2026-12-29

### Added

- Copy, cut and paste files within Dualfile using Ctrl+C, Ctrl+X and Ctrl+V or the context menu. You can copy or cut search results and paste them into a writable folder.
- You can rename, move, trash and permanently delete local search results, or drag them to another application. Dualfile checks for replacements and marks changed results.

### Fixed

- Search results now respect the right mouse button setting for selecting files.
- On Wayland, every second drag and drop inside Dualfile had no effect.
- Folder sizes measured with Space skip nested mounts and show a lower bound, so an unreachable share no longer blocks the measurement.
- Dualfile clears a measured folder size when its own operations change a subfolder, even several levels down.

## [0.10.2] - 2026-12-29

### Changed

- On the first start, Dualfile uses the light theme "White" if your system is not set to dark. A theme you already use stays as it is.
- The AppImage contains update information, so AppImageUpdate and similar tools can update it.

## [0.10.1] - 2026-12-29

### Changed

- Moving to the Trash that takes longer now appears in the job list and can be cancelled. Items already moved stay in the Trash.
- If an internal error interrupts a job, Dualfile now stays open and reports the interrupted job instead of closing. Temporary files may be left behind.
- On SMB and NFS connections, any cancelled or failed copy or move to the server can leave a `*.dualfile-tmp-*` file behind; on SFTP, a cancelled or failed replace can. Dualfile no longer deletes it because it cannot be sure the file is its own. You can delete it yourself.

### Fixed

- After selecting with Shift, dragging could move files instead of copying them (seen on GNOME with X11).
- A bookmark on a server folder, or an open tab on an NFS connection, stopped settings from being saved. Folders of saved connections can now be pinned; if the server is disconnected, the bookmark opens the connection dialog.
- Notice boxes for server connections are readable in all themes, the Trash in the sidebar no longer shows as empty when a drive's trash holds items, and the browser menu no longer appears next to dialogs.

## [0.10.0] - 2026-12-28

### Added

- Six new themes: Graphite, Silver, Comet, Cream, Mocha and Nebula.
- Folder size: mark a folder with Space and Dualfile calculates its size in the background and shows it in the size column (local drives only). Everything in the folder counts, including what disk usage excludes.
- Right mouse button: in the settings you can let it select entries, also by dragging. A long press then opens the context menu.
- Search results can be copied, with F5 or by dragging them to the other pane.

### Changed

- The transfer dialog shows full paths instead of names, up to 100 entries.

### Fixed

- On Fedora Atomic and similar systems, Dualfile said the drive had to be mounted first in your home folder. File actions work there now.

## [0.9.2] - 2026-12-24

Please update: this release closes cases in which opening, copying or deleting files could expose or damage data, see “Fixed”.

### Changed

- Copies keep the permissions of their source and are never more open than it, locally and on SFTP and NFS servers, also while the copy is still running. New files follow your umask. SMB, FTP and WebDAV have no such permissions.
- Dualfile no longer passes program shortcuts (`.desktop` files) to the default application, neither with Enter, double click or Open nor with F4, because their command could start without asking. A message explains it; F3 shows the content. Your own tools that would pass such a file straight to the default application are not started on it.
- Changing the user, the sign-in method or another connection setting of a saved server ends the running connection. With a different account or sign-in method, the stored password is removed and Dualfile asks for it again.

### Fixed

- A tab locked to a server folder stopped working after the server was reconnected. The lock now follows the new connection to the same server and user.
- Trash on a drive without its own trash: moving to the home trash now copies, verifies and only then deletes. Before, a failure could leave a folder half moved, a link to a folder copied the whole folder behind it, and restoring always failed.
- Copying or moving a folder into itself through a second way to the same place (for example a server connection and a mounted folder) nested it over and over. Dualfile now stops and removes nothing; a partial copy may remain in the destination.
- When moving to the Trash failed, completely or partly, Dualfile still reported success and offered Undo. It now reports success only after the job has finished without errors, and shows an error otherwise.
- Undo now also restores the right version when the Trash already holds items from the same path, as long as it can be told apart; otherwise Ctrl+Z is not offered.
- A faulty or malicious SMB server could crash Dualfile with an oversized answer.
- Certain nested update or plugin data could crash Dualfile.

## [0.9.1] - 2026-12-23

Please update if you open the same folder both as a server connection and as a mounted folder, or through two connections: ‘Overwrite’ could delete files there, see “Fixed”.

### Added

- Programs, AppImages and scripts with the execute permission now start with a double click, Enter or Open. Dualfile asks first and shows the full path; you can switch the question off under Settings → File list. If a downloaded program or AppImage lacks the execute permission, Dualfile offers to add it (for the owner of the file only) and start the file; it always asks for this. Scripts without the permission open as before. Nothing is started from search results, archives and servers, or in the Flatpak version (GitHub #30).
- New placeholders for your own tools: `%ml`, `%mr` and `%mc` stand for everything selected on the left, on the right or in the active pane, files and folders together.
- A toolbar button stretches the active pane to the full width, for example for long paths in search results. Commands that need the other pane, such as copying, show it again.

### Changed

- Overwriting files takes longer with servers and mounted network folders: before each file, Dualfile checks whether source and destination are the same folder. For this it briefly creates a small file named `dualfile-probe-…` in the destination folder.
- If that cannot be ruled out and the content is the same, nothing is overwritten, and a move keeps the source. When merging folders in such a case, the source folder stays as well.
- Your own tools no longer pass on relative paths in `LD_PRELOAD` and `LD_AUDIT`.

### Fixed

- Data loss, also present in 0.9.0 and earlier: if the same folder was open in two ways, for example as an SFTP connection and as a mounted folder, moving a file onto itself with ‘Overwrite’ deleted the only copy. Moving an empty folder onto itself deleted the folder. Dualfile now recognizes this and changes nothing.
- Your own tools no longer use a selection you cannot see: if quick view covers the other pane, that pane is shown again first.
- The date in search results is no longer cut off.

## [0.9.0] - 2026-12-23

Please update if you move files between drives or to and from servers: this release fixes cases in which 0.8.0 could lose data, see “Fixed”.

### Added

- Your own tools: start external programs with files and folders from both panes. Create them under Settings → Tools with a name, program, arguments, placeholders such as `%fl` and `%dr`, and an optional key. They appear in the Tools menu and the command palette. Tools need local files and cannot be started from the Flatpak version yet (GitHub #26).
- Your own toolbar buttons: right-click the toolbar to add up to 20 buttons with an icon and a text for any command, including your own tools, bookmarks and saved filters (GitHub #27).
- Find files is now in the Tools menu and on Ctrl+Shift+S. Results open in their own tab with folder, size, date and first match, where you can sort, filter, open, view and compare them or show them in their folder. Copying, moving, renaming and deleting from the results is not possible yet, and neither is searching on servers (GitHub #28).
- The path bar marks the folder a tab is locked to; click it to jump back. Tabs locked to the root of a server or archive can now open its subfolders (GitHub #20).

### Changed

- Moving between drives and to or from servers reads every copy back and compares it before the source is deleted, even if verification is set to ‘Never’. This takes longer, most of all on FAT, exFAT and network drives; files moved to FTP or WebDAV are downloaded again for the check.
- If Dualfile cannot prove that source and copy still match, it keeps the source and says that the files are now in both places. On SFTP, FTP and SMB servers it recognizes a change to the source by size and time only.
- Uploads to SFTP and SMB can only be undone if they were verified after the upload, so not with verification set to ‘Never’. **Uploads and new files on WebDAV and uploads on FTP and NFS can no longer be undone** (0.8.0 allowed it), because these servers give no safe proof that a file is still yours. Renaming and moving within a server can still be undone, except for moved WebDAV folders whose empty source folders stayed behind.
- Moving from WebDAV leaves the empty source folders on the server. If the server does not provide a strong ETag for a file, the file stays there too. Moving to WebDAV keeps the source if the server sends no ETag at all.
- Duplicating follows the verification setting.
- The free space check counts only the selected rows, and moving within one drive no longer needs free space unless the move is verified (then the files are copied).
- A command that loses its key to another one through ‘Replace’ stays without a key instead of returning to its default. Ctrl+Shift+Z and Shift+F10 are reserved and can no longer be assigned.

### Fixed

Data loss, also present in 0.8.0 and earlier:

- When moving to another drive or server, a file that was changed during the move could be deleted without the change having been copied. In some cases this also hit files that were added to the folder during the move.
- Moving a folder that contains the mount point of another drive also emptied that drive: its files were copied to the destination and then deleted. The mounted drive now stays untouched.
- When moving from a server or undoing an upload, a file that someone else had replaced in the meantime could be deleted; on WebDAV a whole folder with its contents.
- Cleaning up after an interrupted sort across drives could delete a foreign file with the name of the temporary file. Dualfile now keeps any file it cannot identify and shows its path.
- When moving with verification set to ‘Never’, the part of a resumed upload that was already on the server was not checked before the source was deleted.

Other fixes:

- Undo now brings files back after a move to another drive; it used to fail.
- Going back or forward could leave a locked folder.
- Holding Enter could confirm the dialog that opened, for example for moving to the trash.
- Packing to a drive that is not mounted is refused.
- A space at the end of the destination path was removed, so files could end up in a different folder.
- Creating, renaming, deleting and moving are now blocked when the active folder is on a read-only or unmounted drive. Trash and packing are no longer offered where a server does not support them.
- Spaces in file names were partly missing in the file list.
- Sorting and undo restore the permissions of folders they recreate; private folders could become readable by others.
- Links whose target is not valid UTF-8 are copied unchanged locally and refused for servers instead of being altered.

## [0.8.0] - 2026-12-19

### Added

- File properties show the kind by extension. On request, Dualfile checks up to 512 bytes of one file, including on network drives and servers, and flags a different kind (#125).
### Changed

- Local network discovery uses built-in mDNS when Avahi is unavailable. The connection editor prefers the advertised hostname and falls back to the IP address if the name cannot be resolved (#31).
- Sort files by rule across local drives with verified copies, interruption notices and checksum-checked undo (#127).
- Undo supported file operations on SFTP, WebDAV, SMB and FTP connections. History shows the connection name and explains when undo is unsafe or unavailable (#123).
- Review copy and move plans, edit target names and select individual rows before starting. Shift+F5 and Shift+F6 always open the review. Rename remains on F2 (#126).
- Check helper programs under Settings → Info & Help and copy distribution-specific install commands there or when RAR support or video thumbnails are missing (#31).
- Convert a GVfs or KIO-FUSE network location into a separate SFTP, FTP, SMB or WebDAV connection and continue in the same folder. The system location stays intact and no password is copied (#31).
### Fixed

- Uploads reviewed through the plan dialog are recorded for undo on SFTP, WebDAV, SMB and FTP connections (#123).
- Dualfile starts even if the desktop does not hand out its GTK window; the system title bar stays in that case (#19).
- Interrupted cross-drive moves also clean up a leftover temporary symlink (#141).

- Sorting now accepts local tmpfs mounts and cleans up interrupted moves after a verified retry or on request (#141).
- On Wayland, Dualfile’s new title bar lets you minimize to the tray without leaving a task bar entry. Automatic mode keeps the system title bar on X11. Choose either title bar in Settings → General → Window and restart to apply the change. System minimization on Wayland still keeps the task bar entry (#19).

## [0.7.2] - 2026-12-18

### Added

- Drag tabs with the mouse to reorder them, or onto the other pane to move them there; the tab context menu also has ‘Move to other pane’ (#135).
- In the ‘Delete permanently’ dialog, Shift+Enter confirms the deletion. Enter still cancels (#136).

### Fixed

- Locked tabs (folder locks) stay locked after you close and reopen Dualfile (#134).

## [0.7.1] - 2026-12-18

### Fixed

- Dragging files out of Dualfile no longer freezes the window when the desktop's file portal does not answer; after two seconds Dualfile continues without it (#131).
- A drag between the two panes can no longer start the copy or move dialog twice (#132).

## [0.7.0] - 2026-12-14

### Added

- Drag local files and folders from Dualfile into other Linux apps on X11 and Wayland (#129).

## [0.6.1] - 2026-12-10

### Fixed

- On exit the session was saved incorrectly when a window only had Trash, server or plugin tabs open. The next start showed the message ‘The settings were repaired’. This no longer happens.

## [0.6.0] - 2026-12-10

### Added

- Sort files into folders by rules (extension, name pattern, file type, date, size) with a review before anything moves; unclear files stay unassigned and are never guessed (#87).
- Template ‘Photos by year/month’ sorts photos by their EXIF capture date (#87).
- Sorting uses same-mount moves on Linux. A concurrently substituted entry can become briefly visible at the destination before validation and rollback. Rollback has its own race and can fail, for example when the original name has been occupied again. The report identifies failed rollbacks (#87).

- Multi-rename, folder sync and duplicate cleanup now show a review dialog before anything changes: one row per item with source and target, rows can be deselected, conflicts are marked and a file preview is always visible (#86).
- Rename targets can be corrected in the review (#86).
- In duplicate cleanup, a file can be kept in addition to the chosen one (#86).

- The file-type filter recognizes fonts, 3D models, data files, and programs. In local folders it checks the extension and the first bytes of a file. On network drives and servers it uses the extension only (#78).
- Disk usage groups sizes by file type (#78).
- Duplicate searches can be limited to one file type (#78).

- Rename, create, pack, and extract dialogs check names as you type. FAT, exFAT, NTFS, SMB, and WebDAV destinations use stricter rules. Transfers to these destinations stop before writing if a name is rejected and list the affected names (#85).

- Shared exclusion rules in Settings let you skip files, folders and project roots in duplicates, disk usage, similar images and folder comparisons. Results show what was skipped and let you include project folders for the current dialog. The native settings window has separate size budgets for current and baseline exclusion rules (#76, #84).

### Changed

- A conflict in multi-rename no longer blocks unrelated rows. Review checks source type, size and millisecond modification time. Detecting a replacement with identical metadata would require file identity captured at listing (#86).
- Folder sync now skips a copy when the source changed after planning (#86).
- Duplicate cleanup only trashes files that were shown and selected in the plan (#86).

- Folder comparison omits excluded items on both sides. Mirror sync skips removal of destination folders containing excluded descendants (#76, #84).
- Undo checks each item and lists which items were restored or skipped and why. It compares size without relying on timestamps on local network mounts. Extracted files are included in the history. Undo removes local folders created by the operation if they still match and are empty (#83).

## [0.5.3] - 2026-12-06

### Added

- Dragging: hovering a dragged selection over a folder, a path segment or a sidebar place for about 1.25 s switches the opposite pane there (Settings: spring-loading and delay, 0.5 to 3 s). Path segments accept drops (copy, Shift moves), and an overlay shows what is dragged and where it would go (#79).
- Filter chips (type, size, modified, extension) above the file list and saved filters, shown in the sidebar and in the command palette (#80).
- Multi-rename: new placeholders for the EXIF capture date (`{exif:date}`) and the ID3 tags artist, album, title and track (`{tag:artist}` and so on, German aliases too). Files without that metadata are flagged (#82).

### Changed

- Find duplicates: a quick sample hash narrows the candidates before the full comparison; only fully confirmed groups can be selected or trashed (#77).

### Fixed

- Multi-rename: the EXIF/ID3 placeholders (including the old `[XY]`) stayed empty in the packaged app because the command was not allowed; an automated test now checks every registered command (#82).
- RAW previews: Canon CR2 files without a photometric tag in the preview IFD now show their embedded JPEG (#105).
- Filter chips: a symbolic link to a folder is classified by its target, not by its name (#80).

## [0.5.2] - 2026-12-06

### Changed

- Settings repair backups: the repair log and the `settings.json.bak-YYYYMMDD` backup are now keyed by the damaged file's content, not only by path and reason. A file that is damaged again (for example restored by hand) is logged and backed up again; a different original on the same day is kept as `settings.json.bak-YYYYMMDD-2` and so on, and nothing is overwritten (#113).

### Fixed

- Ctrl/Cmd+A now selects only the text of the dialog in the About, What's new, error, confirmation and similar text dialogs, not the whole window, as already done for the log and properties dialogs (#115).
- Checking for ffmpeg in the thumbnail settings no longer blocks the application while it searches the PATH (#115).

## [0.5.1] - 2026-12-06

### Added

- Video thumbnails: Settings now show whether ffmpeg was found and how to install it if it is missing (#107).

### Changed

- Thumbnails on remote locations and network mounts are not loaded automatically by default. The setting "On remote locations" is set to "Ask for each connection", and loading is limited to files up to 5 MB and at most 200 per batch. It can be changed to "Never" or "Always" (#112).
- Settings repairs now explain the cause: the message and the log name the original window and tab counts, and the original file is kept as `settings.json.bak-YYYYMMDD` (one backup per UTC day, never overwritten) (#110).
- RAW preview regression coverage expanded (tests only) using synthetic containers; no real camera files were tested, and the parser is unchanged (#105).

### Fixed

- Ctrl/Cmd+A in the log dialog and the file properties dialog selects only their text instead of the whole window (#109).

## [0.5.0] - 2026-12-05

### Added

- Thumbnail view (#43): each pane can now switch between Details and Thumbnails (view menu, command palette). Thumbnails shows a virtualized tile grid with the preview, file name and extension; folders and the parent entry are tiles too. Three sizes (Small, Medium, Large) are available; view and size are remembered per folder (can be switched off with "Remember view per folder"). Previews are cached on disk (longest edge 320 px, user-only permissions) with a configurable limit and a "Clear thumbnail cache" command. New settings: maximum source file size (64, 256 or 1024 MB, `thumbMaxFileMb`), cache limit (128 to 8192 MB, `thumbCacheLimitMb`) and the behaviour on remote locations (ask, never, always; default ask). Remote previews are never loaded automatically, only files up to 5 MB and at most 200 per batch, and network mounts are treated as remote. Unsupported, oversized or damaged files show a symbol or "Can’t be read" instead of a preview.
- Thumbnails support JPG, PNG, WebP, GIF and BMP, bounded SVG previews (without text or resource references) and the first page of TIFF files, including 16-bit, CMYK and RGB float images.
- RAW thumbnails from embedded JPEG previews in CR2, CR3, NEF, ARW, DNG, ORF, RW2, RAF and PEF files, with EXIF orientation and bounded parsing. Sensor data is never developed; files without a readable supported JPEG preview show “Can’t be read”. HEIC/HEIF still use symbol tiles.
- Image thumbnails inside built-in archives (ZIP, TAR including gzip/bzip2/xz, 7Z, RAR), with bounded extraction, cancellation, compression-ratio protection and archive revision cache keys. Plugin archives remain excluded because their API cannot bound extraction.
- Optional local video thumbnails for MP4, MKV, MOV, AVI, WebM and M4V using system ffmpeg, with a ten-second deadline and bounded output. No decoder is bundled; remote and archived videos keep their icons.
- AppImage starts outside `~/Applications` now offer to copy Dualfile there, install its application-menu entry, update managed launchers and restart. Declining asks again next time; existing different files are never overwritten. The menu entry keeps pointing to `~/Applications/Dualfile.AppImage` while that file exists, and expected installation locks during relocation or updates are retried quietly.

### Fixed

- Opening folders from other programs: if Dualfile was already the default for folders when the setting is turned on, turning it off now clears that default instead of leaving Dualfile in place.
- Checking the setting no longer rewrites the start-menu entry and the service file every time; they are only written when they changed.
- When another program owns the `org.freedesktop.FileManager1` name, a failing bus query no longer reports it as taken.
- Requests dropped by the rate limit are now noted in the log.

## [0.4.15] - 2026-12-03

### Added

- New setting to open folders from other programs in Dualfile: it makes Dualfile the default for folders (`inode/directory`) and registers the `org.freedesktop.FileManager1` service, so "Show in folder" in browsers opens Dualfile even when another file manager is installed. The setting is optional and can be undone in the same place. Turning it on also writes a start-menu entry and a D-Bus service file in your user folder; turning it off removes them again.

### Improved

- Folders and files handed over by other programs are checked more strictly: the input size is limited before decoding, file information is read in the background with a time limit, and too many requests in a short time are rate-limited.
- Several folders handed over at once now open one after another in the right order.
- The Flatpak package claims the `org.freedesktop.FileManager1` name itself (`--own-name`).

## [0.4.14] - 2026-11-30

### Added

- Spaceship design: the window corners are now transparent instead of black. The right-hand stripe runs to the edge with a rounded cap. Maximized and full-screen windows and low windows stay square-cornered.
- Dualfile now shows the folders and files it is given. When Dualfile is your default file manager, "Show in folder" in a browser (or `xdg-open <folder>`) opens the folder in a new tab of the active pane; if the folder is already open in a tab, that tab is selected. A file opens its folder with the file selected. `dualfile [--minimized] [PATH or file:// URI …]` accepts up to 20 local targets (relative paths are resolved against the calling program's folder); other schemes such as `trash:` or `smb:` are ignored, and a path that cannot be opened shows a short notice. With a running Dualfile the window is brought to the front as before.
- The start-menu entry (and the Flatpak entry) now declares `inode/directory`, so Dualfile appears in the system's choice of file managers, and passes the given paths on (`%U`). An entry written by an earlier version is rewritten automatically at the next start.
- Dualfile now offers the freedesktop service `org.freedesktop.FileManager1` on the session bus, so programs that use it ("Show in folder" in Chromium and Chrome, Electron apps and others) open folders and files in Dualfile: `ShowFolders` opens each folder in a new tab, `ShowItems` and `ShowItemProperties` open the containing folder with the item selected (a file given to `ShowFolders` is treated the same way). The same limits as for the command line apply (local `file:` URIs only, at most 20, nothing is executed). The name is only claimed when it is free: a running Nautilus, Dolphin or Thunar is never displaced, and Dualfile then simply does not offer the service. The service answers only while Dualfile is running; it does not start Dualfile on demand.
- For "Show in folder" and `xdg-open` to reach Dualfile, set it as the default file manager: `xdg-mime default com.dualfileapp.Dualfile.desktop inode/directory`. The start-menu entry is rewritten after you agree in the start-menu dialog.

## [0.4.13] - 2026-11-29

### Added

- The extract dialog has a new field "Extract into folder (will be created)". The folder is created inside the destination folder and the contents are unpacked into it. When you extract a whole archive ("Extract here" or "Extract …" on an archive file), the field is pre-filled with the archive name without its ending, and leaving it empty uses that name too. When you extract single entries from an open archive (F5), an empty field extracts straight into the destination folder as before.

## [0.4.12] - 2026-11-29

### Added

- Right-click on an archive file now also offers "Extract here", which unpacks the archive contents directly into the folder the archive is in. "Extract …" still unpacks into the other pane. Both work for every archive type Dualfile opens (zip, 7z, tar, tar.gz/tgz, tar.bz2/tbz2, tar.xz/txz, rar).

### Fixed

- "Extract …" on an empty archive now says that the archive is empty instead of silently doing nothing.

## [0.4.11] - 2026-11-29

### Added

- Right-click on an archive file (zip, 7z, tar, tar.gz, tar.bz2, tar.xz, rar) now offers "Extract …". It opens the usual extract dialog and unpacks the top level of the archive into the other pane; the destination can be changed in the dialog.

### Fixed

- Files inside an archive can be opened with their program by double-click, without unpacking first. Dualfile reads the file into a private temporary copy and opens that; the archive itself stays read-only, so changes to the copy are not written back.

## [0.4.10] - 2026-11-28

### Changed

- Code quality release without new features: internal clean-up after a code audit. A lock that a crashed worker thread left behind no longer takes down job handling, connections and trust checks with it. Opening a release link now cleans the AppImage environment like the other places that start the system opener. The very long copy, connect, sync and start-up routines are split into smaller steps, and the unit tests moved into their own files. In the interface, the sidebar, place dialogs and command palette redraw less often, the terminal divider no longer leaves a listener behind when it is closed while dragging, and the browser preview code is no longer shipped inside the program (about 90 kB smaller). Behaviour is unchanged.

## [0.4.9] - 2026-11-27

### Added

- New file: "New file …" in the context menu of the empty area of the file list (below "New folder") and with Shift+F7 asks for a name and creates an empty file in the current folder; it is then focused in the list. An existing name is never overwritten; the file has no execute bit. It is available wherever "New folder" is (local folders, SFTP/FTP/SMB/WebDAV places) and greyed out in archives and read-only places. In local folders the creation is listed in the undo history and can be undone (the file goes to the trash) while it is still empty (#67).

## [0.4.8] - 2026-11-26

### Added

- New design "Spaceship": a console look with a black ground, orange, lilac and light-blue pills, narrow capital lettering (Antonio) and a decorative frame of arcs and stripes at the top and bottom. Choose it in Settings > Appearance. The frame is not drawn in secondary windows or when the window is lower than 700 px.
- New setting "Font weight: Normal / Bold" in Settings > Appearance > Text and rows. It applies to all designs; the terminal stays unchanged.

### Changed

- The connection editor and the settings window now take over the chosen design and font weight.

## [0.4.7] - 2026-11-25

### Added

- RAR: the AppImage now carries its own 7-Zip (`7zz`), so RAR archives open without `unrar` or `7z` installed. An installed `unrar` is still used first, then the shipped `7zz`, then `7zz`/`7z` from the system (#31).

### Changed

- Large folders: the file list now only draws the rows that are visible (virtual list). A folder with about 44,000 entries opens in 0.6 s instead of 30 s, sorting and filtering take about 0.3 s, and the web view needs about 0.6 GiB instead of 4 GiB (#63, measured in #28).
- Settings window: the size can be remembered (ask / always / never) (#62).
- WebDAV (https) and NFS places known to the system are now offered as their own connections; `gio` runs on the host inside Flatpak (#31).

### Notes

- Licenses: the shipped 7-Zip is LGPL with the unRAR restriction; notice and source link are in `THIRD-PARTY-LICENSES.md` and `docs/third-party-7zip.md` (#31).

## [0.4.6] - 2026-11-25

### Security

- Trash view: trash folders on other drives (`.Trash-<uid>`, `.Trash/<uid>`) are only listed, restored from or deleted from when they are real folders that belong to you and that nobody else can write to. A trash folder prepared by another account or on a foreign USB stick (for example with a link into your home folder) is now ignored, so "Delete permanently" and "Restore" can no longer delete or move files outside the trash. Your own trash in the home folder works as before (#56).
- Moving to the trash: on another drive, Dualfile only uses a trash folder there that belongs to you; a prepared or foreign one is never written to, the file goes to the trash in your home folder instead. New trash folders are created readable only by you (mode 700), whatever your umask. Your own trash folders that others could write to (for example created with umask 002) are tightened to 700 and stay visible. On drives without Unix permissions (FAT, exFAT, NTFS mounted for you) the trash is used when the whole drive belongs to you. Restoring an item from a trash on another drive only puts it back onto that drive, and a failed restore no longer leaves empty placeholder files or folders behind (#56).

### Fixed

- WebDAV: folder children with names that cannot be shown (backslash, control characters, invalid UTF-8) or without a size are now listed as failed entries instead of being hidden, and deleting a folder is refused while the server still reports any child. Moving such a folder to a local location no longer deletes the files that were never copied (#59).
- 7z archives: a tiny archive can no longer make the reader allocate gigabytes. Coders that need more than 512 MiB (LZMA/LZMA2 dictionary, PPMd memory) and headers that declare more files than the entry limit are now rejected as too large before anything is allocated (#60, #61).

## [0.4.5] - 2026-11-25

### Fixed

- Connections: when a saved password is outdated and the server key must be trusted first, a login failure after the trust step now opens the password dialog (#52).
- Emptying the trash also reports your own trash folders that cannot be opened (for example mode 000); their contents are left alone (#53).
- WebDAV: a wrong password is now reported as a login failure and an unreachable server as a connection error, instead of the generic "Invalid input"; an empty base path now means the server root. Other WebDAV error messages are unchanged (#55).

### Notes

- Preparation for a Flatpak package is in the code; the package itself is not part of this release and follows separately (#54).

## [0.4.4] - 2026-11-24

### Added

- File list: "Duplicate here" in the context menu creates a copy in the same folder with a free name (`name_copy`, `name_copy2`; `archive.tar.gz` becomes `archive_copy.tar.gz`); F5 with both panes in the same folder copies directly without a dialog (#46).

### Fixed

- WebDAV (and NFS) connections: the file list was empty when the start folder was empty or the path used the `webdav:`/`nfs:` server notation; fixed.
- Connections: a saved password is used without a dialog; the password dialog only appears after a login failure (#48).
- Emptying the trash reports folders that were skipped because of missing permissions (#47).
- More stable automated tests (#39, #42, #49).

## [0.4.3] - 2026-11-22

### Changed

- Settings: the "Modified" markers, counter and per-row reset now refer to the state at program start and only cover the current session; a restart clears them (#36).
- Light themes (White, Paper): body text is heavier (weight 500, emphasis 600) and the muted grey in White is darker for better readability (#37).

## [0.4.2] - 2026-11-21

### Added

- File list: separators, width and order of the Permissions, UID and GID columns are adjustable; reorder by mouse or Alt+Left/Right, reset with Alt+Home (#34).
- Context menus completed and grouped (flat layout, shortcuts on the right, reason shown for disabled entries); duplicate entries and terms unified, Tools menu grouped (#35).

### Fixed

- Light themes: the accent colour now tints selection, cursor row and folders; presets are judged against the displayed accent (#33).

## [0.4.1] - 2026-11-21

### Changed

- Linux application ID is now `com.dualfileapp.Dualfile` in preparation for Flatpak (#29). Existing window state, managed autostart modes and start-menu entries are migrated without overwriting newer state or removing foreign files. A legacy D-Bus endpoint prevents old and new versions from running together.

### Fixed

- Autostart help now points to Settings → General / Einstellungen → Allgemein (#32).

## [0.4.0] - 2026-11-20

### Changed

- Settings reorganised into eight sections with a sidebar, search, a Modified filter, per-setting reset and a live file-list preview (#27).

### Added

- Link to the manual (wiki) under Info & Help, following the effective interface language.

### Fixed

- Missing terminal-shell values now show `login`, the same fallback the backend uses; the settings dialog's defaults match the backend's.
- Unset pane colours show an empty swatch; tint opacity is disabled until a colour is selected.
- Accent hex input accepts values without a leading `#`.
- Sidebar width is constrained to 160–400 px with a slider, and restoring hidden entries reports when nothing is hidden.

## [0.3.10] - 2026-11-20

### Changed

- Pane colour only tints the file list (#25).
- Permissions, uid and gid columns can be shown individually (#26).

## [0.3.9] - 2026-11-20

### Added

- Pure white design with its own blue accent and light terminal palette. (#21)
- Optional sortable permissions, uid and gid columns in both file-list layouts; local owner/group names are cached, while SFTP and NFS show numeric IDs. (#23)

### Changed

- Pane colours default to full opacity, with a live 80–100% slider and automatically contrasting text, selection and cursor colours. (#22)

## [0.3.8] - 2026-11-18

### Added

- Sidebar: network locations the desktop already knows (Dolphin places and network folders, GNOME Files bookmarks) appear directly under Connections, marked as system location and "not connected". Opening one saves it as a connection (as "Import from system …" does) and connects like any saved connection; the context menu offers "Save as connection" and "Hide entry". A location that is already saved or mounted is listed only once, changes to the bookmark files show up within seconds, and only title and protocol are shown, never address, account name or password. (#10)

### Fixed

- Sidebar: mounts, plugged-in devices, changed desktop bookmarks and discovered network services now show up within about a second instead of only after up to a minute (or a restart). The app window dropped the backend's "places changed" and "discovery changed" notifications, so only the slow fallback refresh updated the list.
- Sidebar: the background watcher no longer reacts to its own reads of `/etc/fstab` and the bookmark files, which made it rescan about twice a second while idle.
- Connections: the password prompt when connecting now labels its field "Password" instead of the generic "Answer".
- Sidebar: mounted targets the user may not read or enter (for example `/root` on its own btrfs subvolume) are no longer listed under Devices, where a click could only report "permission denied". Only mounted local filesystems are checked, with a deadline; network, automount and FUSE mounts are not probed, and unmounted devices and fstab entries stay listed. (#20)

## [0.3.7] - 2026-11-18

### Added

- Start with the system: Off (default), Start minimized, or Start and show the window. Dualfile asks once at startup (after the other startup questions; "Not now" means off and is not asked again), and the choice can be changed at any time under Settings → System. It writes a per-user XDG autostart entry (`~/.config/autostart/de.thebexxs.dualfile.desktop`, respecting `XDG_CONFIG_HOME`) that points to the AppImage file itself and follows it when the AppImage is moved; "Off" removes the entry, and an entry of another application is never replaced or removed. A minimized start (`--minimized`) does not flash the window: it stays in the tray when the tray icon is enabled and a panel actually shows it (StatusNotifier host), otherwise it starts minimized in the task bar. Write errors are shown next to the setting.

### Fixed

- X11: the main window opened in the top-left corner of the screen instead of where it was left. The stored position could come from a session that does not know it: a Wayland session writes 0/0 into the window-state file, and so did a start that never showed the window (minimized to the tray). Dualfile now keeps the position in a file of its own (`window-position.json` in the configuration folder) and only stores what a shown, non-maximized X11 window reported; a position whose title bar would lie outside every monitor is not applied, and the window manager places the window instead. The first start after the update is placed by the window manager once, because the old stored position is not trusted. Wayland is unchanged: the compositor places the window. (#18)

### Changed

- Tray help text and README: on Wayland (KDE Plasma, GNOME) only closing hides the window in the tray; minimizing keeps the task bar entry, because the compositor does not tell the app that the window was minimized. On X11 minimizing still hides to the tray. (#19)

## [0.3.6] - 2026-11-17

### Added

- The Trash opens inside Dualfile (as a tab in the active pane) instead of the system file manager: list with original location, deletion date and size; restore, delete permanently (always confirmed) and empty. A context-menu entry on the sidebar Trash still opens the system file manager. Writing into the Trash view (copy, move, rename, new folder) is refused.
- Right-click a folder in the file list and choose "Add to Places" (or "Remove from Places") to pin it to the sidebar. Requested by a tester.
- Drop files from outside (Dolphin, the desktop) onto a Dualfile pane or onto a folder row: the target is highlighted and the copy dialog opens with the dropped paths. Dropping always copies (the native drop carries no Shift modifier); read-only, archive and unmounted destinations are refused as usual. Requested by a tester.

### Fixed

- The cursor row is now clearly marked: an accent outline and tint in the active pane (muted outline in the inactive pane), while the mouse-hover highlight is much fainter, so a hovered row is no longer mistaken for the row Delete acts on. Reported by a tester.
- Delete and F8 (and the context menu entry) always ask before moving files to the Trash; the confirmation is focused on "Yes, move to Trash" so Enter confirms and Esc cancels. This cannot be switched off. Requested by a tester.
- Sidebar: an Ubuntu installer stick (hybrid ISO) no longer shows up a second time as "not mounted"; opening that entry failed with "mounting is not allowed". A whole disk with partitions no longer counts as a drive itself.

## [0.3.5] - 2026-11-17

### Added

- Opt-in LAN service discovery through Avahi over D-Bus. The sidebar shows up to 64 discovered SMB, NFS, SFTP and WebDAV endpoints; clicking opens a validated, prefilled connection editor without connecting or sending credentials. The setting defaults off and synchronizes with the settings window. Browsing is isolated, bounded and cancelled when disabled; unavailable Avahi stays silent, and removed/restarted services clear stale results.

- Removable-device sidebar actions: bounded `lsblk` discovery and live device watches show unmounted USB/hotplug media, with udisks mounting, unmounting and whole-drive safe removal. All partitions and bind aliases participate in job protection and tab confirmation. Local non-user fstab entries use polkit; encrypted media point to the system file manager. Safe helper errors include cancelled authentication, and timeout results are checked against fresh state. Optical media eject through the `eject` helper; USB Eject deliberately unmounts and powers off. Safe removal locks unlocked LUKS containers first. Concurrent discovery and device operations wait within bounded deadlines; internal SATA/NVMe hotplug flags do not enable removal. Device watches rearm only after loss.

- Places sidebar interactions: drop files onto destinations to open the transfer dialog, confirm trash drops, pin folders between bookmarks and reorder bookmarks. Context menus open places in the other pane or a new tab, manage connections, save network mounts, show properties and empty the trash. Eligible fstab mounts and GVfs mounts can be unmounted with queued/running job protection and confirmation before affected tabs return home. Helper timeouts recheck mount state and retain protection until the helper exits. Mount admission isolates stalled paths, trash purging skips network/automount filesystems and reserves only actual trash locations, and mount dialogs prevent navigation during mounting. fstab ownership checks, symlink-aware tab checks and normalized system-profile matching protect mount actions. Trash purging accepts standard owned 0755 directories, uses a progress watchdog instead of a total deadline, supports additional local filesystems and invalidates size caches. Large selections share parent resolution and show at most 20 confirmation paths; URL account removal preserves at-signs in paths. Admission leaf checks tolerate steady progress on slow mounts; concurrent requests on the same healthy mount wait within a bounded budget instead of immediately reporting busy. Trash discovery resolves symlinked home/data directories; deletion handles deep trees iteratively and refuses device boundaries encountered during traversal.

- Places sidebar with live mounts, XDG folders, bookmarks, connections, local free space, icon rail, keyboard navigation and synchronized sidebar settings. F9 shows/hides it; Shift+F9 switches icons/full without replacing existing bindings. Floating windows grow with the sidebar where the compositor permits. GVfs/KIO mounts whose local paths contain sign-in information appear with redacted labels but cannot be navigated until opaque-key navigation is available. Their supported context actions use opaque backend keys.

- **What’s new after an update:** a German or English dialog shows bundled release notes once, with skipped versions grouped newest first. Close it to acknowledge, or reopen the current notes through Tools or the command palette. Fresh installations stay quiet; downgrades preserve the last acknowledged version.

- **Dualfile remembers the size and position of its main window.** The next start opens the window as you left it, including the maximized state. On Wayland desktops only the size and the maximized state are restored: applications cannot read or set their window position there, so the compositor places the window (KDE can remember it with a window rule). On X11 the position is restored too. Other windows (such as the connection editor) are not remembered.

- **Drag files onto a folder in the same pane.** Folder rows are drop targets in both panes: the row is highlighted, the hint names the folder, and releasing opens the copy dialog (Shift: move) with that folder as destination. A dragged folder cannot be dropped onto itself; dropping on free space still targets the other pane's current folder. Requested by a tester.

### Changed

- **The embedded terminal closes when its shell ends.** Ctrl+D (or `exit`) at the shell prompt now closes the terminal panel, as in Konsole; programs inside the terminal such as `python3` keep their own Ctrl+D. If the shell fails right at the start (non-zero exit within 2 seconds, e.g. a wrong shell path), the panel stays open so the message remains readable.

- Settings open in a separate, resizable OS window. Main remains the only settings writer; appearance, language, shortcuts and system status stay synchronized. Closing waits for pending changes to be applied and saved, and read-only settings and save failures are shown in the window. The browser preview keeps the inline dialog.

## [0.3.4] - 2026-11-16

### Changed

- **The connection menu is more compact.** Each connection is now a single row (status, name, protocol and state); its actions *Connect*/*Disconnect* and *Edit …* open in a side submenu next to the menu. The submenu opens with a click, Enter, Space or the right arrow key, closes with the left arrow key or Escape, and flips to the left side when there is no room on the right.
- **Creating and editing a connection opens its own window.** The connection form is no longer a dialog inside the main window but a separate window that you can move and resize freely, also outside the main window. It stays on top of the main window without blocking it; the connection list refreshes as soon as you save. Only one editor window is open at a time (asking for another brings the open one forward). If a profile's host, user or port changes while a password or host-key question for it is open, that question is closed and connecting refuses the outdated target.
- **The window title shows the version** (e.g. "Dualfile 0.3.4").
- **The embedded terminal now starts your own shell by default** (`$SHELL` with your configuration, functions and prompt), so your own commands and abbreviations work there too. Existing installations keep the shell they had; switch under Settings → System → Terminal shell.

### Removed

- **The "Link panes" toggle was removed.** Opening a bookmark now always changes the active pane only; the other pane no longer follows. An old `mirror` entry in an existing settings file is ignored and dropped on the next save.

## [0.3.3] - 2026-11-16

### Fixed

- **After an update from within the app, links and other programs did not open, and on newer systems Dualfile did not start again at all.** The restart after an update started the new AppImage with the settings of the old one: paths into the old AppImage, which stayed mounted, so its bundled libraries were loaded by everything Dualfile started (browser, terminal, default applications). On newer systems (e.g. Ubuntu 26.04) the new version did not even start. Quitting and starting Dualfile again fixed it. The restart now starts the new version cleanly, and paths of any older AppImage are no longer passed on. **Updating to this version still uses the old restart:** if links do not open or Dualfile does not come back after this update, quit it and start it again once.
- **"Invalid settings: tabs" when a tab showed a server.** A tab opened on a server address (`sftp://…` and the like) made every save of the session fail with this error, for example when switching tabs. Such tabs are now left out of the saved session; tabs of saved connections and local folders are kept.

## [0.3.2] - 2026-11-16

### Fixed

- **Folder views now catch up after the system dropped change notifications.** When too many changes happen at once, Linux discards the queued notifications and only reports that it did; that notice used to get lost, so a view could stay stale until refreshed by hand. All watched folders now reload.
- **Links and files opened with the default application could close again at once.** When `xdg-open` handed over quickly, Dualfile closed the error channel it had passed on, and the started browser or program was killed as soon as it wrote a message there; the click seemed to do nothing. It now stays open for the started program.
- **Opening a link that fails is reported.** *Project on GitHub*, *Report a problem on GitHub* and other links used to fail silently when the system could not open a browser; the reason is now shown and written to the log file.

## [0.3.1] - 2026-11-16

### Fixed

- **Settings were often not saved.** Changes such as the language took effect at once but frequently never reached `settings.json`, without any error message. The folder watcher treated merely opening or listing a folder as a change, so the shown folder reloaded about four times a second, and every reload pushed the pending save back again. Reading a folder no longer counts as a change, a reload no longer postpones a pending save, and a change made while a save is still running is written afterwards. This also ends the constant background reloading of the shown folder.

## [0.3.0] - 2026-11-16

### Added

- **Log file for troubleshooting** (Settings → About → Troubleshooting). Dualfile now writes errors and warnings (failed file jobs, connection and update problems, panics) to `dualfile.log` in `$XDG_STATE_HOME/dualfile/` (default `~/.local/state/dualfile/`), 1 MiB per file with two older files kept. Passwords, keys and file contents are never logged. *View log file…* shows the last 500 lines, optionally anonymized (home folder, user name, computer name, server addresses and e-mail addresses are replaced), and can copy them or save them into the current folder. *Open folder* and *Report a problem on GitHub* (opens a new issue with version and system filled in) sit next to it, and error messages get a *Details in the log file* button. Nothing is ever sent automatically.

### Fixed

- **Tray "Open" brings the window back.** When Dualfile was minimized or behind other windows, *Open* in the tray menu (and starting Dualfile a second time) did nothing on KDE: the window manager refused the focus request (focus-stealing prevention). The window is now re-shown, so it comes to the front.

## [0.2.11] - 2026-11-16

### Added

- **Terminal colours** (Settings → Appearance → Terminal): choose *Like the theme*, *Classic*, *Green on black*, *Amber*, *Light* or *Custom…* (colour picker or `#rrggbb` hex for background and text, with a swap button). A live contrast indicator warns below 4.5 : 1, but the colours are still applied. Cursor and selection follow the text colour, and the ANSI colours of command output adapt to light and dark backgrounds. Changes apply to all open terminals immediately.

### Changed

- The terminal now defaults to *Green on black* (`terminalColors`: `green`), including for existing settings without a saved value. Choose *Like the theme* to get the previous look.

## [0.2.10] - 2026-11-15

### Fixed

- The embedded terminal's cursor is now actually visible. In the packaged build the Content-Security-Policy (`style-src` without `'unsafe-inline'`) blocked the runtime stylesheet xterm injects to draw the cursor, so WebKitGTK dropped it and no cursor appeared — which is why the 0.2.9 cursor change had no effect. `style-src` now allows `'unsafe-inline'` (as the dev build already did); `script-src` stays `'self'`. The cursor is a steady block, visible whether or not the terminal is focused.
- "This computer" no longer lists other AppImages' FUSE self-mounts (`/tmp/.mount_*`) or the KIO-FUSE bridge (`/run/user/*/kio-fuse-*`) as drives. Real FUSE mounts such as sshfs or ntfs are still shown.

## [0.2.9] - 2026-11-15

### Added

- A **Terminal shell** setting (Settings → System) lets you choose which shell the embedded terminal launches: *Automatic* (fish with inline command suggestions when fish is installed, otherwise a plain `bash`/`sh`), *Plain bash*, or *My shell (`$SHELL`)* with your own config, prompt and greeting.

### Changed

- When fish is installed, the embedded terminal now opens it with `--no-config` (so still no custom prompt or greeting), giving inline command suggestions as you type; without fish it falls back to the plain `bash --norc` / `/bin/sh` as before. This is the new *Automatic* default and can be changed in the new Terminal shell setting.

### Fixed

- The embedded terminal's cursor is now a steady block instead of blinking, so it stays visible. The blink animation did not run in the app's webview, which left the cursor invisible.

## [0.2.8] - 2026-11-15

### Changed

- The embedded terminal now opens a plain shell — `bash --norc` (or `/bin/sh`) — instead of your login shell, so it starts clean without a custom prompt, greeting or login banner from your shell configuration.

### Removed

- The optional quick-access bar (added in 0.2.5) has been removed. It was off by default; it did not earn its place and grew awkward at narrow widths. Drives are still reachable through each pane's "This computer" menu.

### Fixed

- The embedded terminal no longer cuts off its last line: the panel now sizes the terminal to the space below the resize grip, so nothing is clipped at the bottom when the window or panel is resized.

## [0.2.7] - 2026-11-15

### Changed

- Each pane now has its own quick-access bar; a click opens the place in that pane. Previously a single shared bar always moved the active pane.
- The quick-access bar shows curated places — your Home folder, your bookmarks and your mounted drives — instead of listing every mounted filesystem. System mounts (`/boot`, `/efi`) are left out.
- Keyboard shortcuts in the command palette and in the keyboard-shortcuts settings are now drawn as raised keycaps, matching the terminal button's hover card, instead of plain text.

## [0.2.6] - 2026-11-15

### Added

- The quick-access bar now lists every real mounted filesystem (the root, extra partitions and btrfs subvolumes, network shares and removable media), like a twin-pane file manager's drive bar, instead of only auto-mounted removable media. Kernel pseudo-filesystems (proc, sysfs, cgroup, tmpfs, snap/loop images, container overlays, …) are left out.
- The terminal toolbar button shows a hover card with its keyboard shortcut drawn as keycaps, using the key legend of the active language (German shows `^` on the top-left key, not `` ` ``) plus a hint that it is the top-left key under Esc. The plain-text tooltip stays as a fallback.

### Changed

- The terminal resize grip and the column-width dividers are easier to see and grab — a taller terminal handle with a visible bar, and a clearer column divider that highlights on hover/focus — in all three themes.

### Fixed

- Opening a file externally no longer fails silently: if no default application is set for the file type, or the launcher exits with an error, the actual reason is now shown instead of nothing happening.

## [0.2.5] - 2026-11-15

### Added

- NFSv3 connections (export, uid/gid) can be created in the connection dialog.
- The height of the embedded terminal can be changed by dragging its top edge (double-click resets); it is remembered.
- Optional quick-access bar above the panes with local drives and bookmarks; one click opens the place in the active pane. Off by default (Settings).

### Security

- Removing a local source tree during a move now uses the hardened directory removal that never follows a directory symlink swapped in during the walk, so a local race cannot redirect the deletion outside the source tree (F3).
- A remote file opened externally is never handed to the desktop as a launchable `.desktop` entry: the private local copy of such a file is renamed so it opens as text instead of being executed (F11).
- A saved password is discarded when a profile is changed to another server (host, port or protocol), so it is never sent to the new server.
- Resetting trust now also closes the open session that still used the forgotten certificate.

### Fixed

- SMB: uploading a file larger than a single transfer chunk no longer fails — the sequential-write check compared the write offset against the server-acknowledged byte count (which lags behind the pipelined writes) instead of the bytes accepted, rejecting the second chunk.
- WebDAV: subfolders on servers that redirect a collection path without a trailing slash (e.g. Apache mod_dav) are now browsable — a PROPFIND that is 301/308-redirected is retried once with a trailing slash (the server's redirect target is still never followed).
- The embedded terminal now starts the shell with a clean environment in the AppImage build: it no longer inherits the bundle's LD_LIBRARY_PATH/PATH, so the shell loads system libraries (e.g. fish/libpcre2) and finds system commands instead of the bundled ones.
- Large entries in a plain (uncompressed) tar are no longer wrongly rejected as a possible zip bomb past 100 MiB (the compression-ratio guard was not fed the bytes read).
- The terminal keyboard shortcut (Ctrl+`) now works on keyboard layouts where the backtick is a dead/accent key (e.g. German): the physical top-left key is matched regardless of layout.

## [0.2.4] - 2026-11-15

### Security

- Cancelling a conflict prompt during a folder move no longer deletes the source folder: the job now stops, and a cancelled copy never removes source files in any verify mode.
- The release workflow pins appimagetool to a fixed release and verifies its SHA-256.

### Fixed

- Starting the update replacement re-checks for running file jobs after the download, so a job started meanwhile is not killed by the restart.

## [0.2.3] - 2026-11-15

### Added

- File-list columns can be resized by dragging the header dividers; widths are remembered.

### Fixed

- The file panes no longer flood with "Update installation in progress" during an update download; file operations are only paused for the brief replacement step, not the whole download.

## [0.2.2] - 2026-11-15

### Added

- Only one Dualfile instance runs at a time; launching it again focuses the existing window.
- Toggle a single embedded local shell terminal below the file panes with Ctrl+` or the toolbar button.

### Changed

- Updating is one click: after installing, Dualfile restarts into the new version by itself; the "Restart now" button only appears if the automatic restart fails.
- Settings are split into tabs (Appearance, System, Info, Keyboard) instead of one long list. The Info tab holds the update controls, the version, the license and a GitHub link.

### Fixed

- Adding the start-menu entry no longer fails with "Icon belongs to another application" when an icon from an earlier version is present; the entry's own outdated icon is refreshed.
- The pane color pickers start from the current theme's panel color instead of a fixed dark color.
- Update errors are shown as a toast and no longer grow the update banner or shift the window layout.

## [0.2.1] - 2026-11-15

### Security

- Harden the certificate pin store and the TLS trust lifecycle. A pre-existing concurrency issue
  (affecting FTPS, SFTP and WebDAV) could lose a "trust always" decision when two profiles connected
  at once, and several TLS trust paths bypassed a trust reset. Each connection attempt now owns its
  pending pins; a reconnect or follow-up transport verifies read-only against the persisted and
  just-confirmed pins (a different valid certificate is a pin mismatch); a trust reset reliably
  invalidates earlier confirmations; and WebDAV TLS connections no longer resume sessions, so every
  handshake re-verifies the certificate. FTPS keeps session resumption unchanged.

## [0.2.0] - 2026-11-15

### Added

- Native **WebDAV** connections (read and write) as a first-class protocol. HTTPS verifies the
  certificate against the system root store, and self-signed / internal-CA servers go through the
  same fingerprint-confirmation flow as FTPS/SFTP; the connection form has a base-path field, an
  HTTPS toggle and an explicit confirmation for unencrypted (http) connections.
- **Global content search** across many files, reachable from the command palette; results navigate
  into the containing folder.
- **Rebindable keyboard shortcuts** — an editor in Settings remaps the function keys and Ctrl
  combinations; structural keys stay fixed and reserved shortcuts are protected.
- **Metadata-based batch rename** with EXIF (capture date, camera) and ID3 (artist/title/album/track)
  placeholders.
- **Per-pane window colours** — a subtle, freely chosen tint per pane.
- **Extension column** in the Total-Commander style (name · extension · size · date), off by default.
- Mounted external media (USB) appear as **devices** in the places bar, refreshed when the window
  regains focus.
- **Refresh button per pane**.
- Tab **context menu** (new tab / close / close others), **pin**, and **lock to folder**; tabs are
  restored on start.
- `known_hosts` entries are additionally suggested while connecting.
- Offline updater-manifest generator and tests; the release workflow signs the final AppImage.
- Native updater, tray and user-local start-menu entry; persisted settings and a tested TypeScript
  update flow (update banner, release notes, cancellable download progress, start-menu prompt;
  DE/EN text, DOM tests).
- Distribution: Linux AppImage and tar.gz for x86_64 and arm64 (Raspberry Pi); the draft-release
  workflow builds each architecture on a native runner, signs both AppImages and publishes one
  `latest.json` covering `linux-x86_64` and `linux-aarch64`.
- Offline dependency-license inventory generator and screenshot-capture checklist.
- MIT license, English project overview and contribution/security documentation; GitHub issue and
  pull-request templates; Linux CI and draft-release workflows.

### Changed

- The default UI font is now **Inter** (self-hosted, CSP-compliant); the monospace font stays
  IBM Plex Mono.
- SSH-config import follows **relative and nested `Include`** directives like OpenSSH, so hosts from
  included files are found.
- Remote servers are distinguishable in tabs (host/icon); job names are localized.

### Fixed

- Mouse-wheel scrolling in large folders no longer snaps the selection back into view.
- Opening a remote file now downloads it to a private temporary copy and opens it, instead of
  reporting a misleading "unknown error".
- Connecting now refreshes the pane to the remote location.
- Core hardening: a copy from a remote source can no longer exceed the size the server advertised
  (guard against a lying server over-filling the staging file).

## [0.1.0] - Development baseline

### Added

- Two-pane Linux file manager with tabs, bookmarks, themes and English/German UI.
- File operations, trash, undo/history, background job queues, pause/resume and SHA-256 transfer verification.
- Viewer and quick view, search, batch rename, archives, directory synchronization and text comparison.
- FTP/FTPS, SFTP and native SMB profiles; Dolphin/GNOME system-place import.
- Duplicate search, disk usage and similar-image search.
- Command palette and AppImage build/repack script.

### Changed

- Revised toolbar, connection indicators, pane headers, file lists, function-key bar and status rows.
- Remote paths display protocol/profile context, disconnected state and navigation back to local or remote locations.
- Clearer connection dialogs, job counters, comparison feedback and rename previews.

### Fixed

- Return-to-connection navigation resolves current session IDs and reconnects disconnected profiles.
- Modal keyboard handling and Escape after focus leaves a dialog.
- Selection retention across filters, context-menu behavior and light-theme contrast.
- ZIP local timestamps, session saving on close and trash actions during cancellation.
- AppImage environment leakage to external applications and graphics-library bundling compatibility.

Evidence: local history through `52ebc3d`. No release dates have been invented.
