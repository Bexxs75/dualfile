# Dualfile integration / Dualfile-Integration

Source: local Cargo registry source `trash-5.3.0`, copied without network access.
Quelle: lokale Cargo-Registry-Quelle `trash-5.3.0`, ohne Netzwerkzugriff kopiert.

The checkout did not contain the vendor directory named in the frozen order.
This path dependency is shared by the core and the separate Tauri workspace.
Der Checkout enthielt das im Auftrag genannte Vendor-Verzeichnis nicht.
Core und separater Tauri-Workspace verwenden diese Pfadabhängigkeit.

Changes / Änderungen:

- `freedesktop.rs::home_trash()`: the added `packaging() == Flatpak` branch
  resolves the home trash through the shared host data directory.
  Der ergänzte Flatpak-Zweig löst den Home-Papierkorb über den Host-Datenpfad auf.
- `freedesktop.rs::get_mount_points()` (Linux): the added `packaging() == Flatpak`
  branch reads and parses the host mount table through `dualfile-platform`.
  Der ergänzte Flatpak-Zweig liest und parst die Host-Mountliste über
  `dualfile-platform`. Beide Ergänzungen gelten ausschließlich für Flatpak.
- `freedesktop.rs` (#56, marked `dualfile patch:`): `eval_trash_folders()` lists a
  per-mount trash only if `dualfile_platform::trash_dir::owned_trash_dir` trusts it
  (no symlink, owned by the effective user, not group/other-writable, also for
  `files/` and `info/`); `purge_all()`/`restore_all()` reopen the item's trash through
  `open_item_trash()` and remove/rename/unlink only via those handles without
  following symlinks. The home trash stays trusted as it is.
  Review follow-up: listing/restore/purge use `owned_trash_dir_fixed` (own parts that
  are group/other-writable are set to 0700 via fchmod; on fixed-permission file systems
  accepted only when the drive root is ours); delete uses `prepare_trash_dir` and
  falls back to the home trash on any refusal, moving through `/proc/self/fd/N` of the
  checked folder; `.Trash-$uid`, `files/`, `info/` are created with 0700; restore of a
  per-drive item only below its topdir, placeholder and created parents removed on failure.
  Pro-Mount-Papierkörbe werden nur nach der gemeinsamen Eigentümer-/Modusprüfung
  gelistet; Löschen/Wiederherstellen laufen nur über geprüfte Verzeichnis-Handles.
- `freedesktop.rs`/`lib.rs` (#153, marked `dualfile patch (#153)`): the crate no longer copies and
  deletes over a file system boundary (`copy_dir_all` is gone). `delete_with()` and
  `restore_all_with()` hand such an item to a mover of the caller (dualfile-core:
  `trash_move.rs`, the checked move of the app); plain `delete()`/`restore_all()` report
  `CrossesDevices` and leave the item where it is. A placeholder left by a failed rename is
  removed. If the per-drive trash lies on another file system than the item, the home trash
  is used.
  Die Crate kopiert und löscht nicht mehr selbst über Dateisystemgrenzen; das übernimmt der
  geprüfte Verschiebeweg der App, auch beim Wiederherstellen.
- `Cargo.toml`: local dependency on `dualfile-platform`.
  Lokale Abhängigkeit von `dualfile-platform`.
- The default `freedesktop` feature remains enabled. The separate portal feature
  cannot list/restore/purge trash and is not enabled or altered.
  Das Standardfeature `freedesktop` bleibt aktiv. Das separate Portalfeature kann
  nicht auflisten/wiederherstellen/leeren und wird weder aktiviert noch geändert.

MIT license retained in `LICENSE.txt`; already listed in `THIRD-PARTY-LICENSES.md`.
MIT-Lizenz in `LICENSE.txt`; bereits in `THIRD-PARTY-LICENSES.md` aufgeführt.
