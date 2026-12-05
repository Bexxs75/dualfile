# Miniaturansicht – Folgepakete


## Paket C – #108 und #107 (2026-12-05, Codex; beratender Übergabebericht)

Auftrag: PLAN-C.md, SHA256 `060d655f8f036cd3f232a7a170de2048361b80430d1b4954c4d45a3a71e239ab`, COMMON.md gelesen. Alle Quellpfade wurden auf diesen Checkout bezogen. Keine Änderungen am ursprünglichen Checkout, kein Commit, Push oder Veröffentlichen. Unabhängige Prüfung und Freigabe bleiben beim Auftraggeber/anderen Provider.

### #108: umgesetzt mit ausdrücklich aufgeführten Einschränkungen

- Unterstützte Bilder (JPEG/PNG/WebP/GIF/BMP) in eingebauten Archiven nutzen die vorhandene Thumbnail-Pipeline. Die Frontend-Sperre für Archivbilder ist entfernt; andere Formate und Archivvideos bleiben Symbole.
- `Vfs::open_thumbnail` erlaubt eine eigene begrenzte Extraktion; `ArchiveVfs` nutzt einen eigenen Budget-/Abbruchrahmen statt des gemeinsam verbrauchten Lese-Budgets. Eintragsausgabe bleibt auf angekündigte Größe plus ein Kontrollbyte und 64 MiB begrenzt; `thumbMaxFileMb` und bei Netzwerk-Mounts 5 MiB gelten zusätzlich. Übersprungene TAR-/Solid-Daten zählen zum Dekompressionsbudget. ZIP/TAR/7Z prüfen das Verhältnis ab 1 MiB gegen 1000:1. Vorhandene Pfad-/Link-Prüfungen bleiben wirksam; es wird nichts auf die Platte extrahiert.
- Cache-Identität umfasst den vollständigen Archiveintragspfad und die Revision des äußersten Archivs (Größe, hochauflösende Änderungszeit, unter Unix Gerät/Inode). Revision wird gegen den geöffneten Index, vor Rückgabe eines Cache-Treffers und nach dem Lesen geprüft. Auch Einträge ohne eigenes Änderungsdatum können sicher gecacht werden.
- Tauri löst das Archiv erst nach Erlaubnis, Stapelquote und Gate auf; bei Netzwerk-Mounts liegt auch die Auflösung innerhalb des bestehenden überwachten Remote-Workers. Die Quote bleibt 200, die Frist 30 Sekunden.

Abweichungen/offene Grenzen:

1. SFTP-/WebDAV-Archive sind im vorhandenen `VPath`-Modell ausdrücklich verboten. Diese Aufgabe erweitert keine Archivnavigation auf Server. Netzwerk-Mounts werden unterstützt und benötigen Erlaubnis.
2. Plugin-Archive sind von Vorschauen ausgeschlossen: `ExternalPacker::read` liefert einen vollständigen `Vec`, bevor Budget/Abbruch eingreifen können. Eine sichere Umsetzung benötigt zuerst eine begrenzte Streaming-Schnittstelle. Der aktuelle Versuch liefert `unreadable`; keine unbeschränkte Extraktion wird gestartet.
3. Beim bestehenden externen RAR-Helfer sind komprimierte Bytezahlen nicht sichtbar. Dort schützen harte Ausgabe-/Dekompressionsgrenzen und die bestehenden Helfergrenzen; eine exakte Kompressionsverhältnisprüfung ist nicht möglich. Abbruch ist kooperativ zwischen Reads; ein blockierter Helfer-Read unterliegt weiterhin der vorhandenen Helferfrist.
4. 64 MiB sind eine bewusst harte Entpackgrenze, auch wenn `thumbMaxFileMb` höher steht. Späte Einträge in komprimierten TAR-/Solid-Archiven können das Budget schon durch übersprungene Daten verbrauchen. Archivindex-Aufbau bleibt unter den bestehenden Archivindex-Grenzen; dessen Parser bekam keinen neuen JobHandle-Abbruchmechanismus.

Damit ist #108 für die eingebauten Formate umgesetzt, aber kein uneingeschränktes Erfüllen von „alle Archiv-Ansichten“ behauptet. Für Plugin-Streaming bzw. einen feineren RAR-Abbruch ist ein separater Auftrag nötig.

### #107: umgesetzt

- Endungen MP4/MKV/MOV/AVI/WebM/M4V im Frontend und Backend; nur normale lokale Dateien. Fernziele, Netzwerk-Mounts und Archivvideos bleiben gesperrt.
- Ausschließlich systemseitiges `ffmpeg` aus PATH, kein gebündelter oder eingebauter Video-Dekoder. Fehlendes ffmpeg liefert `unsupported`, auch vor Cache-Zugriff. Ein einzelner dezenter DE/EN-Hinweis in den Miniatur-Einstellungen erklärt die Voraussetzung; dieser allgemeine Hinweis steht auch bei installiertem ffmpeg dort (keine neue IPC-Fähigkeitsabfrage, unveränderter Vertrag).
- Feste Argumentliste ohne Shell, `-nostdin`, Standbild bei 1 s (zulässige Alternative zu 10 %), längste Kante 320 px, 10 s Gesamtfrist mit Kill/Wait, 1 MiB maximale PNG-Ausgabe, begrenzter Pipe-Kanal. PNG-Abmessungen werden vor der Bilddekodierung auf 320 px begrenzt.
- Die bereits geöffnete normale Quelldatei wird über stdin als `pipe:0` übergeben; der Dateiname gelangt nie in ffmpeg-Argumente. Erzwungener Container-Demuxer und Protokoll-Whitelist ausschließlich `pipe` verhindern externe Datei-/Netzressourcen. Unterschied zur vorgeschlagenen absoluten Pfadübergabe: kein Quellpfad wird übergeben. Nicht seekbare Eingabe kann einzelne Videos ausschließen; sie liefern `unreadable`. Eine erzeugte normale MP4 mit echtem ffmpeg funktionierte.
- Flatpak: Ohne ffmpeg im Sandbox-PATH bleibt das Symbol, selbst wenn der Host ffmpeg hat. Keine Installation oder Paketänderung.

Bibliotheken/Lizenzen: keine neuen Abhängigkeiten, kein Cargo.lock-Änderungsbedarf. Vorhandene Rust-Bild-/Archivdecoder und Standardbibliothek wiederverwendet; `image` ist MIT/Apache-2.0. ffmpeg wird nicht verteilt; Lizenz/Ausstattung hängen vom vorhandenen Benutzer-Build ab.

### Tests und Beweis

Exakt ausgeführt (vollständige Ausgabe: `/tmp/vorschau-c-proof-final.log`):

```sh
npm run typecheck && npm test && npm run build && cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```

Auszug des abschließenden Ergebnisses:

```text
Typecheck: exit 0
Test Files  97 passed | 1 skipped (98)
Tests       1866 passed | 1 skipped (1867)
Vite:       built in 979ms
cargo fmt --check: exit 0
Clippy:     Finished dev profile ... (2.87s), exit 0
cargo test --workspace:
  FAILED. 613 passed; 1 failed
  lister::tests::a_unix_socket_is_refused
  Os { code: 1, kind: PermissionDenied, message: "Operation not permitted" }
Gesamtkette: exit 101
```

Die Sandbox verbietet das Anlegen des Unix-Sockets im bestehenden Lister-Test. Kein Test wurde dafür geändert, entfernt oder in der Beweiskette übersprungen. Die nachfolgenden Workspace-Testprogramme wurden wegen dieses Abbruchs nicht ausgeführt; ein uneingeschränkt grüner Workspace-Nachweis steht aus.

Zusätzlich:

- `cargo test -p dualfile-core thumbs`: 40 bestanden, 0 Fehler (`/tmp/vorschau-c-targeted.log`). ZIP-/TAR.GZ-Erfolg, geändertes Archiv, Größe, kooperativer Abbruch, Dekompressionsbudget, ZIP-Verhältnisbombe, Remote-Video ohne Quellzugriff; Fake-ffmpeg mit kindprozesslokaler PATH-Injektion für Erfolg, defekte Ausgabe, fehlenden Helfer, übergroße Ausgabe und Hänger mit Kill/Wait.
- Frontend: Archivbild wird tatsächlich gerendert, SVG/Archivvideo bleiben Symbole; lokales Video fragt die Pipeline an, fehlender Helfer bleibt Symbol; Remote-Video fragt auch bei „always“ keine Vorschau an.
- `cd src-tauri && cargo fmt --check`: exit 0.
- Isolierter Rust-Harness `/tmp/vorschau-c-service.rs` kompiliert die echte `src-tauri/src/thumbnails.rs` mit dem aus `similar_space.rs` entnommenen Gate (nur UiError/gone als Platzhalter). 16 Service-Tests bestanden, einschließlich neuer Prüfung Erlaubnis/200er-Quote vor Archivauflösung (`/tmp/vorschau-c-service.log`). Dies ersetzt keinen Tauri-Integrationsbuild.
- Echter ffmpeg-7.0.2-Test mit erzeugter MP4: exit 0, PNG-Signatur gültig, 692 Ausgabe-Bytes. Keine Testmedien eingecheckt.
- `git diff --check`: exit 0.

Blockierte/abgewiesene Aktionen:

- `docker info --format '{{.ServerVersion}}'`: `permission denied ... /var/run/docker.sock`.
- `pkg-config` fehlt. Keine lokale GTK-Prüfumgebung; Tauri-Build und vollständige Tauri-Tests bleiben ausdrücklich dem Auftraggeber überlassen.
- Unix-Socket-Anlage im Workspace-Test: `Operation not permitted` wie oben.
- Keine Eskalation, kein sudo, keine externe Veröffentlichung. npm-Abhängigkeiten wurden mit `npm ci --offline` innerhalb des Checkouts installiert; keine neuen Dependencies eingetragen.

### Geänderte Dateien

Backend:
- `crates/dualfile-core/src/vfs.rs`
- `crates/dualfile-core/src/archive/budget.rs`
- `crates/dualfile-core/src/archive/mod.rs`
- `crates/dualfile-core/src/thumbs.rs`
- `crates/dualfile-core/src/thumbs/video.rs` (neu)
- `crates/dualfile-core/src/thumbs/tests.rs`
- `src-tauri/src/state/thumbs_impl.rs`
- `src-tauri/src/thumbnails.rs`

Frontend:
- `src/state/thumbs.ts`
- `src/state/thumbs.test.ts`
- `src/components/ThumbGrid.tsx`
- `src/components/dialogs/SettingsDialog.tsx`
- `src/app.thumbs.test.tsx`
- `src/i18n/en.ts`
- `src/i18n/de.ts`

Dokumentation:
- `CHANGELOG.md`
- `docs/plans/043-thumbnails.md`
- `docs/plans/043-vorschau-folgepakete.md` (dieser angehängte Bericht)
- `docs/wiki/thumbnails.md` (neu, DE+EN)
