# Drag-out im Flatpak (Paket P3, Forgejo #129)

Stand: 14.12.2026, Branch `release/0.7.0` (HEAD 8232b09), Dualfile 0.6.1 (Versionsstring der App).
Nicht committet; der Orchestrator committet.

## Kurzfazit

Mit der aktuellen GNOME-50-Runtime (WebKitGTK 2.54.4) kommt im Flatpak NICHTS Brauchbares an: Nautilus bekommt nur
Text und legt eine Textdatei mit der URI als Inhalt und Namen an (`file:---home-tester-quelle-test1..txt`), also eine
falsche Datei statt der echten. Ursache ist NICHT das Flatpak-Portal und nicht die Sandbox, sondern die WebKitGTK-Version:
dieselbe Binärdatei im Flatpak mit den Runtimes GNOME 48 (WebKitGTK 2.50.6) und GNOME 49 (2.54.1) funktioniert vollständig;
mit GNOME 50 und 51 (beide 2.54.4) fehlen `text/uri-list` und die Portal-Ziele schon in der Zielliste des Drags. Betroffen
wären damit auch native Pakete jeder Distribution, sobald sie WebKitGTK 2.54.4 oder neuer ausliefern.

## Methode

Echtes Dualfile-Flatpak dieses Stands, aber NICHT mit flatpak-builder gebaut (in der VM nicht installiert; ein Voll-Build
war unnötig). Stattdessen: Roh-Binary von HEAD 8232b09 (Ubuntu-24.04-Container, `cargo build --offline --locked
--features tauri/custom-protocol`, Debug-Profil, danach `strip`) in ein von Hand angelegtes Flatpak-Verzeichnis gelegt
(`flatpak build-finish` mit allen `finish-args` aus `packaging/flatpak/com.dualfileapp.Dualfile.yml`, ohne das
automatisch hinzugefügte `x11`-Socket), per `flatpak build-export` in ein lokales Repo und `flatpak --user install`
in der VM `ubuntu-gnome` (Ubuntu 24.04, GNOME 46, Nautilus 46.4, Wayland-Sitzung). Rechte laut `flatpak info --show-permissions`:
`filesystems=host`, `sockets=wayland;fallback-x11;ssh-auth`, `devices=dri`, `shared=network;ipc`, `--own-name=org.freedesktop.FileManager1`,
`--talk-name` für Flatpak, secrets, StatusNotifierWatcher. `ldd` in der Sandbox: keine fehlende Bibliothek. In der Sandbox
gesetzt: `FLATPAK_ID=com.dualfileapp.Dualfile`, `/.flatpak-info` vorhanden. Abweichung zum Manifest: Binary aus Ubuntu-Build
statt Flatpak-SDK-Build, Debug statt Release. Das Frontend (`dist`) ist aus dem Stand `npm run build`.

Eingabe wie im Spike: uinput-Zeiger (Wayland), Quelle Dualfile im Flatpak, Ziel Nautilus (nativ, Host). Belege: Ergebnis
mit `ls`, `busctl --user monitor --match interface=org.freedesktop.portal.FileTransfer` und `WAYLAND_DEBUG=1` an Nautilus
(zeigt, welche MIME-Typen die Quelle anbietet). Screenshots: `shots` der VM bzw. Scratchpad der Sitzung.

## Ergebnisse

### Runtime GNOME 50 (WebKitGTK 2.54.4), das ist, was das Manifest baut

| Fall | Ziel | Ergebnis | Beleg |
| --- | --- | --- | --- |
| 1 Datei (`~/quelle/test1.txt`, über `host` freigegeben) | Nautilus | FEHLER: falsche Datei | `~/ziel`: `file:---home-tester-quelle-test1..txt` (36 B, Inhalt = URI); kein StartTransfer/AddFiles im Bus |
| 3 Dateien (Shift-Auswahl) | Nautilus | FEHLER: falsche Datei | `~/ziel`: `file:---home-tester-quelle-test1.tx.txt` (110 B = 3 URIs); Bus leer |
| 1 Ordner (`ordner1`) | Nautilus | FEHLER: falsche Datei | `~/ziel`: `file:---home-tester-quelle-.txt` |
| Pfad außerhalb der Freigabe | nicht sinnvoll prüfbar, Fehler tritt vorher auf | siehe GNOME 48 unten | |

Auch mit `WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS=1` unverändert (Wirkung der Variable im Flatpak nicht belegt, nur
Gegenprobe). Kein `drag-out:`-Fehler im Log der App: der Handler läuft, die Gegenstelle fragt aber nur Text ab.

Angebotene Ziele der Quelle (Wayland-Protokoll an Nautilus):

- GNOME 50 und 51 (WebKitGTK 2.54.4): `text/plain`, `text/plain;charset=utf-8`, `UTF8_STRING`, `STRING`, `TEXT`, `COMPOUND_TEXT`,
  `org.webkitgtk.WebKit.custom-pasteboard-data`. FEHLEN: `text/uri-list`, `_NETSCAPE_URL`, `text/html`,
  `application/vnd.portal.filetransfer`, `application/vnd.portal.files`.
- nativ Ubuntu 24.04 (WebKitGTK 2.52.6), GNOME 48 (2.50.6) und GNOME 49 (2.54.1): zusätzlich genau diese fünf Ziele;
  Nautilus holt `application/vnd.portal.filetransfer`.

### Gegenprobe mit anderen Runtimes (gleiche Binary, gleiche Rechte)

| Runtime | WebKitGTK | 1 Datei | 3 Dateien | 1 Ordner | Beleg |
| --- | --- | --- | --- | --- | --- |
| nativ (kein Flatpak, Ubuntu 24.04) | 2.52.6 | ok | nicht erneut | nicht erneut | `ls ~/ziel`: test1.txt; Bus: StartTransfer, AddFiles, RetrieveFiles |
| GNOME 48 | 2.50.6 | ok | ok (test1-3, Inhalt gleich) | ok (`ordner1/in.txt`) | `ls -R`; Bus je Fall StartTransfer, AddFiles, RetrieveFiles, StopTransfer |
| GNOME 49 | 2.54.1 | ok | nicht getestet | nicht getestet | `ls ~/ziel`: test1.txt |
| GNOME 50 | 2.54.4 | FEHLER | FEHLER | FEHLER | s. o. |
| GNOME 51 | 2.54.4 | FEHLER | nicht getestet | nicht getestet | `ls ~/ziel`: `file:---home-tester-quelle-test1..txt` |

Die Regression liegt also zwischen WebKitGTK 2.54.1 und 2.54.4. Die genaue WebKit-Änderung wurde nicht nachgeschlagen; Hypothese:
Härtung, die `file:`-URIs in `text/uri-list` aus Webinhalten nicht mehr in die GTK-Zielliste übernimmt. Das ist nicht belegt.

### Pfade innerhalb und außerhalb der Freigabe (Portal, mit funktionierender Runtime GNOME 48)

| Pfad | Ergebnis | Beleg |
| --- | --- | --- |
| `~/quelle/test1.txt` und `~/quelle/ordner1` (von `--filesystem=host` abgedeckt) | ok | Nautilus-Ablage kopiert; zusätzlich direkter Portal-Test aus der Sandbox (`AddFiles`), danach `RetrieveFiles` vom Host liefert `/home/tester/quelle/test1.txt` bzw. `.../ordner1` |
| `~/.var/app/com.dualfileapp.Dualfile/config/dualfile/settings.json` | `AddFiles` ok (direkter Portal-Test) | KEY zurückgegeben |
| Datei nur in der Sandbox: `/usr/share/zoneinfo/EST` (Runtime-/usr, im Dateibaum sichtbar), `/tmp/sbx-only.txt` | FEHLER: nichts kommt an, stumm | App-Log: `drag-out: portal transfer failed: org.freedesktop.portal.Error.NotAllowed: Can't export file`; `~/ziel` unverändert; Direkttest: `NotAllowed: Can't export file (36)` |

Wegen `--filesystem=host` ist praktisch alles unter dem Home und den eingehängten Laufwerken exportierbar. Nur die
Sandbox-eigenen Bereiche (`/usr`, `/app`, `/tmp`, `/run/...`), die Dualfile im Dateibaum ebenfalls zeigt, gehen nicht;
dort bleibt der Drag ohne Rückmeldung (bei nicht abgeholtem Portal-Ziel fällt Nautilus auf den von WebKit gelieferten
URI-String als Schlüssel und meldet wie im Spike "Invalid transfer").

## Ursache

1. Hauptursache: WebKitGTK 2.54.4 (GNOME 50/51 Runtime) bietet für den Drag nur Text an. `text/uri-list` und die Portal-Ziele
   fehlen schon in der Zielliste; der `drag-data-get`-Handler in `drag_out.rs` wird für sie nie aufgerufen (kein Fehler im Log,
   kein Portal-Verkehr).
2. Nebenwirkung: Das Frontend setzt `text/plain` auf die URI (`src/components/entryInteraction.ts`, Zeilen 32 und 40). Ohne
   `text/uri-list` nimmt Nautilus diesen Text und legt daraus eine Datei an. Das ist ein sichtbarer Fehler, schlimmer als
   "tut nichts".
3. Eigenständig, kleiner: Pfade, die nur in der Sandbox existieren, lehnt das Portal ab (`Can't export file`).

## Empfehlung

Nicht "unterstützt" und nicht nur "teilweise": mit der Runtime, die das Manifest heute baut (GNOME 50), ist Drag-out im
Flatpak kaputt. Als Sofortmaßnahme im Flatpak abschalten ist nötig, reicht aber allein nicht, weil die falsche Textdatei aus
dem Frontend kommt (`text/plain` mit URI), nicht aus dem Rust-Handler. Und: das Problem ist nicht Flatpak-spezifisch. Native
Pakete mit WebKitGTK >= 2.54.4 (Arch, Fedora, bald Ubuntu/Debian-Updates) sind betroffen; das gehört vor die Release-Entscheidung
zu #129. Eine echte Lösung wäre, den Drag nicht über `DataTransfer` laufen zu lassen, sondern die Zielliste selbst in GTK zu
setzen (eigene Quelle `gtk_drag_source_set` mit `text/uri-list` und Portal-Typ) oder die Quelle als eigenen GTK-Drag zu
starten. Das ist eine Architekturentscheidung und hier nicht entschieden.

Optionen für den Orchestrator:

1. Drag-out im Flatpak abschalten (Mini-Patch unten) plus im Frontend `text/plain` mit URI nur setzen, wenn Drag-out verfügbar
   ist. Dazu muss das Frontend wissen, ob Drag-out aktiv ist (z. B. Paketart aus `system_status`, die es seit Stufe 2 gibt).
2. Drag-out wegen der WebKit-Regression für ALLE Linux-Builds erst nach einer eigenen Ziel-Liste-Lösung ausliefern.
3. Auf WebKitGTK-Fix warten bzw. Ursache in den WebKit-Release-Notes (2.54.2 bis 2.54.4) prüfen und ggf. melden.

### Mini-Patch (nicht eingebaut)

In `src-tauri/src/drag_out.rs`, `linux::install`, vor dem `INSTALLED`-Test:

```rust
if dualfile_core::packaging::packaging() == dualfile_core::packaging::Packaging::Flatpak {
    return; // WebKitGTK 2.54.4 bietet im Flatpak kein text/uri-list an; siehe docs/plans/drag-out-flatpak.md
}
```

(Funktion: `crates/dualfile-platform/src/lib.rs:39`, in der App als `dualfile_core::packaging` erreichbar; sie prüft `FLATPAK_ID` und `/.flatpak-info`. Alternativ
`std::env::var_os("FLATPAK_ID").is_some() || std::path::Path::new("/.flatpak-info").exists()`.) Das schaltet nur den Rust-Handler
ab. Damit Nautilus keine Textdatei mehr bekommt, muss zusätzlich das Frontend in `entryInteraction.ts` im Flatpak weder
`text/uri-list` noch `text/plain` mit URI setzen (nur den Dateinamen wie vor dem Spike), was ein paar Zeilen Frontend-Code
mit der Paketart aus dem Status braucht.

## Nicht getestet

- KDE/Dolphin (Kubuntu-VM gehört P4, nicht angefasst). Da der Fehler auf der Quellenseite liegt (Zielliste), ist das gleiche
  Ergebnis wahrscheinlich, aber nicht gemessen.
- X11-Sitzung (nur Wayland-Sitzung getestet; Wayland-Protokoll-Log ist der Beleg). Der Befund (Zielliste der Quelle) ist
  anzeigeprotokoll-unabhängig, aber nicht gemessen.
- Echter `flatpak-builder`-Build mit SDK; Release-Profil; GNOME 49 mit 3 Dateien/Ordner; GNOME 51 mit 3 Dateien/Ordner.
- Firefox/Kate/Telegram, Remote-/Archiv-Pfade im Flatpak.
- Handbedienung durch einen Menschen.
- WebKit-Änderungsliste 2.54.1 bis 2.54.4 (Hypothese zur Ursache nicht geprüft).

## Zustand nach dem Test

Alle selbst installierten Flatpak-Branches (`p3test`, `p3t48/49/51`), Runtimes 48/49/51 und das lokale Repo in der VM entfernt;
der vorherige Stand der VM (Dualfile 0.4.1 `master` und GNOME 50) ist wieder wie vorher. Die Datei
`dist/` im Worktree entstand durch `npm run build` (Build-Artefakt, nicht committen).
