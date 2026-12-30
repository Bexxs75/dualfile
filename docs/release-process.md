# Release-Prozess Dualfile

Gilt für jede Version (Fix und Funktion). Ergänzt `docs/release-checklist.md` (Texte, Tests, Freigabe). Ein Release wird nur veröffentlicht, wenn jeder Schritt unten belegt ist (Befehl plus Ausgabe), nicht nur behauptet.

## Ablauf

1. **Vorbereiten** auf dem Release-Zweig: Version in `src-tauri/tauri.conf.json`, `Cargo.toml` (`[workspace.package]`), `src-tauri/Cargo.toml` und beiden Lock-Dateien (`Cargo.lock`, `src-tauri/Cargo.lock`) setzen; `CHANGELOG.md`-Abschnitt `## [X.Y.Z] - Datum` und `src/release-notes.ts` (Datum, `de`, `en`) schreiben. `package.json` bleibt bewusst auf `0.0.0`, beide npm-Dateien müssen nur zueinander passen.
2. **Pushen und CI abwarten:** Der Commit muss auf GitHub liegen und der Workflow `CI` (`ci.yml`) muss auf genau diesem Commit grün sein.
3. **Preflight `pre`:** `scripts/release-preflight.sh pre X.Y.Z` im Release-Worktree. Jede Zeile OK, sonst Exit 1 und kein Tag.
4. **Tag `vX.Y.Z` pushen.** Der Workflow `release.yml` startet.
5. **Gate (Job `verify`)** bricht vor dem Bauen ab, wenn eines fehlt: erfolgreicher CI-Lauf auf `github.sha`; Version in `tauri.conf.json`, `Cargo.toml`, `src-tauri/Cargo.toml`, `Cargo.lock`, `src-tauri/Cargo.lock` gleich dem Tag; `package.json` und `package-lock.json` zueinander passend; nicht leerer CHANGELOG-Abschnitt ohne Platzhalter (TODO, TBD, FIXME, XXX, VERSION, `<...>`); `release-notes.ts` mit Datum sowie nicht leeren, platzhalterfreien `de`/`en`-Texten (das Wort „version“ ist erlaubt). CHANGELOG und Texte prüft dasselbe Skript wie der Preflight: `scripts/check-release-notes.py X.Y.Z`. Danach baut `build` (x86_64, aarch64, signiert), `assemble` legt nur einen **Entwurf** an (nie ein veröffentlichtes Release).
6. **Preflight `draft`:** `scripts/release-preflight.sh draft X.Y.Z` prüft Entwurf, dass der Tag auf origin genau auf den geprüften Commit zeigt, den erfolgreichen Release-Lauf für diesen Tag und Commit, beide AppImages, Signaturen, Tarballs, `latest.json`, `SHA256SUMS`.
7. **Kurz-VM-Test** (unten) auf KDE und GNOME am AppImage aus dem Entwurf.
8. **Zweiter Blick** (Codex oder Sonnet) auf Diff, Texte und Testergebnis; dann erst veröffentlichen: `gh release edit vX.Y.Z --draft=false`.
9. **Preflight `post`:** `scripts/release-preflight.sh post X.Y.Z` (Tag = geprüfter Commit, Release-Lauf grün, veröffentlicht, `latest.json` lesbar und gleich X.Y.Z, bei stabilen Releases auch unter `releases/latest`; sonst FAIL); danach Homepage/Wiki-Version und die Forgejo-Issues des Releases automatisch schließen (erst nach grünem `post`, nie vorher; Claude ruft `scripts/close-release-issues.sh dualfile vX.Y.Z <Nr>…` auf). Für einen Test ohne Netz und Token dient `scripts/close-release-issues.sh --dry-run dualfile vX.Y.Z <Nr>…`. Der echte Lauf benötigt `curl`, `jq` und genau einen offenen Meilenstein mit Titel `vX.Y.Z` oder `X.Y.Z`.

## Kurz-VM-Test

Das AppImage kommt **aus dem Entwurf** (`gh release download vX.Y.Z --repo Bexxs75/dualfile --pattern '*x86_64.AppImage'`), nie lokal gebaut (glibc der VM). Die Linux-Test-VMs laufen auf Ahsoka (`/mnt/nvme2/vms/linux`); Datei in `/mnt/nvme2/vms/austausch/` ablegen und dort je VM ausführen (ein VM zur Zeit, die Fremdshell ist fish, daher `bash datei`):

    bash /mnt/nvme2/vms/austausch/vmtest-dualfile.sh kubuntu-kde  /mnt/nvme2/vms/austausch/Dualfile-X.Y.Z-x86_64.AppImage
    bash /mnt/nvme2/vms/austausch/vmtest-dualfile.sh ubuntu-gnome /mnt/nvme2/vms/austausch/Dualfile-X.Y.Z-x86_64.AppImage

(`scripts/vmtest-dualfile.sh` aus dem Repo vorher dorthin kopieren.) Das Skript startet die VM, kopiert das AppImage, startet es mit leerem XDG-Ordner und prüft: genau ein Prozess `dualfile`; Screenshot des Fensters; zweiter Start endet mit Exit 0 und es bleibt bei einem Prozess (Single-Instance); Alt+F4 schließt das Fenster (Screenshot) und beendet den Prozess, sonst FAIL (die Sandbox hat das Tray-Symbol aus; nur mit eingeschaltetem Tray-Symbol und einer Leiste, die es zeigt, läuft Dualfile nach dem Schließen gewollt im Tray weiter, siehe #40); zuletzt fährt es die VM herunter und belegt das (`vm.sh <vm> status` = gestoppt). Pro VM Exit 0 und Screenshots ansehen: Fenster zeigt zwei Datei-Panes, nach Alt+F4 ist es weg.

Das Gast-Skript setzt die Sitzungsumgebung selbst: unter GNOME/Wayland `DISPLAY=:0`, `XAUTHORITY=/run/user/1000/.mutter-Xwaylandauth.*`, `XDG_SESSION_TYPE=wayland`, `XDG_CURRENT_DESKTOP=ubuntu:GNOME` und den Benutzer-D-Bus; unter KDE `DISPLAY=:1` mit `xauth_*`. Vor dem Test beendet es ein altes Flatpak-Dualfile (`flatpak kill com.dualfileapp.Dualfile`; ein Autostart-Flatpak hält sonst die Single-Instance) und legt dessen Autostart-Dateien nach `~/.config/autostart.vmtest-aus/`. Ein Schlüsselbund-Dialog („Authentication required“, `gcr-prompter`, bei Autologin) wird per VNC abgebrochen; bleibt er offen, meldet das Skript WARN und der Screenshot zeigt es. Das Skript prüft, dass das Fenster erscheint, nur per Screenshot von Hand. Stand: Skriptänderung (Issue #58) war bei der Abgabe noch nicht in einer VM gelaufen; beim ersten echten Lauf Screenshots genau ansehen.

Bei Änderungen an Updater, Datenformat, Remote-Protokollen oder Terminal reicht das nicht: zusätzlich von Hand testen (Update von der Vorversion, betroffene Funktion; Hinweise in `docs/release-checklist.md`). KDE nutzt Wayland; X11- und Autostart-Fälle sind nicht Teil des Kurztests. Stolpersteine: der Prozess heißt klein `dualfile`; eine noch laufende Instanz lässt neue Starts mit Exit 0 enden.

### Fedora COSMIC Atomic (bei jedem Release)

Zusätzlich zu KDE und GNOME, auf Ahsoka (VM in `/mnt/hdd/vms/fedora-cosmic`):

    VMSH=$PWD/scripts/vmtest-fedora-cosmic-vm.sh bash scripts/vmtest-dualfile.sh fedora-cosmic Dualfile-X.Y.Z-x86_64.AppImage

Wie der Kurztest, dazu wird im Home ein Ordner angelegt (`/home` ist dort ein Verweis auf `/var/home`, `/` ist schreibgeschützt; GH #36). Screenshots ansehen.

### Discord-Ankündigung (nach jeder Veröffentlichung)

Direkt nach dem Veröffentlichen und grünem Preflight `post` postet der „Dualfile Bot“ die Ankündigung in `#announcements` des Servers „Dualfile App“ und veröffentlicht sie dort (Ankündigungskanal). Ohne Rückfrage, **nur auf Englisch**, nie für Entwürfe oder Release Candidates. Inhalt: Titel `Dualfile X.Y.Z is out`, die Punkte aus dem CHANGELOG-Abschnitt (New/Changed/Fixed, in Nutzersprache) und der Link zum GitHub-Release; höchstens 2000 Zeichen. Danach die Nachricht einmal zurücklesen.

## Drag-out-Test

Für Releases, die den nativen Datei-Drag aus Dualfile in andere Programme berühren (Forgejo #129, `src-tauri/src/drag_out.rs`, `src/components/entryInteraction.ts`), und vor jedem Release, das ihn enthält: `scripts/vmtest-dragout.sh` auf dem Host der Test-VMs (Ahsoka, `/mnt/nvme2/vms/linux`; anderer Ort über `VMSH=<pfad>/vm.sh`). Das Binary ist das AppImage aus dem Entwurf (oder ein Roh-Build mit `--features tauri/custom-protocol`). Eine VM zur Zeit, Aufruf mit `bash` (Fremdshell kann fish sein):

    bash scripts/vmtest-dragout.sh kubuntu-kde  Dualfile-X.Y.Z-x86_64.AppImage x11     ./austausch/drag-kde-x11
    bash scripts/vmtest-dragout.sh kubuntu-kde  Dualfile-X.Y.Z-x86_64.AppImage wayland  ./austausch/drag-kde-wl
    bash scripts/vmtest-dragout.sh ubuntu-gnome Dualfile-X.Y.Z-x86_64.AppImage wayland  ./austausch/drag-gnome-wl
    bash scripts/vmtest-dragout.sh ubuntu-gnome Dualfile-X.Y.Z-x86_64.AppImage x11      ./austausch/drag-gnome-xorg

Das Skript startet die VM, wechselt die Sitzung (`vm.sh <vm> session wayland|x11`), kopiert Binary und die Gast-Helfer aus `scripts/vmtest-dragout/` (uinput-Dienst `uind.py`, Client `uin.py`, `guest.sh`), startet Dualfile mit leerem XDG-Ordner und dem Testbaum `~/quelle` (`test1-4.txt`, `ordner1/in.txt`) und Nautilus (GNOME) bzw. Dolphin (KDE) auf `~/ziel`. Geprüft wird mit Soll/Ist-Vergleich im Gast (Dateiliste per `find`, Inhalt per `cmp` gegen die Quelle), je Fall ein Screenshot im Ergebnisordner:

- Drag-out nach Nautilus/Dolphin: 1 Datei, 1 Ordner (mit Inhalt), 3 Dateien, Mischauswahl (Ordner + 4 Dateien), 2 Einzeldateien hintereinander in dasselbe Fenster; danach ist die Quelle unverändert (nur kopiert). Zusätzlich je Fall die Portal-Aufrufe (`StartTransfer`, `AddFiles`, `RetrieveFiles`) aus `busctl --user monitor`.
- Drag in eine Sandbox (von Hand, KDE oder GNOME): 1 und 2 Dateien in Flatpak-Firefox **ohne** Dateizugriff; der Inhalt muss lesbar sein. Schlägt das fehl, ist der Export von `gtk_drag_begin_with_coordinates` (Forgejo #186) wirkungslos.\n- Regression interner Drag: Datei auf einen Ordner der anderen Pane; der Kopierdialog wird bestätigt, danach muss die Datei im Zielordner liegen (maschinell). Dass der Dialog sichtbar war und die Fenster richtig liegen, ist nur **Sichtprüfung** per Screenshot (Zeilen mit `SICHT`); schlagen Fälle fehl, zuerst `*-0-layout.png` ansehen.

Exit 0 = alle `OK`-Zeilen, `== 0 FAIL`; zuletzt fährt das Skript die VM herunter und belegt das (`KEEP_VM=1` lässt sie für die Fehlersuche an). Voraussetzungen: Test-VMs wie beim Kurz-VM-Test, `sudo` in der VM ohne Passwort (ACL auf `/dev/uinput`), `xdotool` in der VM; pro Lauf rund 5 Minuten.

Bekannte Artefakte (kein Dualfile-Fehler, siehe `docs/plans/spike-drag-out.md`): VNC-Drags sind für Drag-Tests unbrauchbar (Dolphin: „Invalid transfer“), darum Maus per uinput (Wayland) bzw. `xdotool` (X11; uinput löst in WebKit unter X11 keinen Drag aus); Dolphin nimmt in einem leeren Zielordner nichts an (Platzhalterdatei `_platzhalter.txt`); ein uinput-Klick auf „Copy Here“ im Dolphin-Menü wirkt nur beim ersten Mal (Taste `c` per VNC); `/tmp/uind.sock` muss für den Testnutzer beschreibbar sein (chmod 666 im Gast-Skript); die Fensteraufteilung unter Wayland kommt von KWin-Regeln (KDE) bzw. der versetzten mutter-Stapelung mit per gsettings vergrößertem Nautilus (GNOME) und ist nicht maschinell belegt; eine noch laufende Dualfile-Instanz im Gast (anderer Name, Flatpak) lässt den Start mit Exit 0 enden und der Lauf meldet „Dualfile-Start“ als FAIL. Nicht geprüft: Telegram, Firefox/Kate, menschliche Handbedienung.

## Werkzeug

- `scripts/release-preflight.sh <pre|draft|post> X.Y.Z` (siehe oben), Voraussetzung `gh` angemeldet; Version nur `X.Y.Z` oder `X.Y.Z-N`, sonst Abbruch. Selbsttest: `scripts/test_release_preflight.sh` (läuft auch in der CI).
- `scripts/check-release-notes.py X.Y.Z` (CHANGELOG-Abschnitt und `src/release-notes.ts`, Test: `scripts/test_check_release_notes.py`).
- `scripts/vmtest-dualfile.sh <vm> <AppImage> [Ordner]`.
- `scripts/vmtest-dragout.sh <vm> <Binary|AppImage> [wayland|x11] [Ordner]` (Drag-out-Test, siehe oben).
