
## Paket B — #105 RAW / #104 HEIC (2026-12-05, Codex; unabhängige Prüfung ausstehend)

Auftrag: eingefrorenes PLAN-B.md, SHA256 `02958b4ac67193e9bdd7e7bf76d5fdfbd0123004780f35055e73d6e976b197cb`, mit COMMON.md. Ausschließlich dieser Checkout wurde geändert; keine Commits, Pushes, Veröffentlichungen oder externen Issue-Änderungen. Dieser Bericht ist beratend, keine Freigabe.

### #105: implementiert, mit begrenzter Layout-Abdeckung

Eigener reiner-Rust-Parser, keine neue Bibliothek, keine Lockdatei-Änderung. JPEG-Dekodierung weiterhin mit dem vorhandenen `image`-Crate (MIT/Apache-2.0), denselben Grenzen und demselben Cache-/Abbruch-/Gate-/Fernziel-Vertrag. Cache-Revision 3 → 4. Keine Sensordaten-Entwicklung, keine externen Ressourcen, keine Suche nach zufälligen JPEG-Signaturen in Sensordaten.

- TIFF (beide Byte-Reihenfolgen): JPEGInterchangeFormat/Length, SubIFDs, ExifIFD, verkettete IFDs und einzelne JPEG-Strips mit RGB/YCbCr-Photometrie. ORF-/RW2-Header, RW2-JpgFromRaw, Olympus-/Pentax-/Nikon-MakerNote-Vorschauen; RAF-Vorschauzeiger im Header.
- CR3: begrenzte ISOBMFF-Boxen (auch 64-Bit-Längen/Offsets), bekannte Canon-UUIDs, PRVW, THMB Version 0, JPEG-markierte Einzelbild-Tracks mit stsz und stco/co64; Orientierung aus CMT1. HEVC-THMBs werden nicht dekodiert.
- Auswahl nach tatsächlicher JPEG-SOF-Pixelzahl, bei Gleichstand nach komprimierter Länge. Nur übliche verlustbehaftete JPEG-SOF0/1/2; lossless Sensor-JPEG und CFA-/Linear-RAW-Strips werden ausgeschlossen. Äußere EXIF-Orientierung hat Vorrang, ansonsten JPEG-EXIF; genau eine Transformation.
- Alle gelesenen Bereiche gegen Dateigröße bzw. Box-Ende geprüft. Höchstens 12 Rekursionsebenen, 512 Einträge je IFD, 64 SubIFD-Zeiger je Tag, 128 JPEG-Kandidaten, 512 JPEG-Segmente je Kandidat, 16.384 Metadaten-Leseoperationen (maximal 256 KiB). Nur das ausgewählte JPEG wird gepuffert, höchstens 64 MiB. Danach bestehende Grenzen: 16.384 Pixel je Achse, 256 MiB dekodierte Daten. Lokale RAW-Sensordaten werden nicht vollständig eingelesen. Nichtlokale Dateien behalten die bestehende 64-MiB-Puffergrenze bzw. 5-MB-Fernzielgrenze.
- Backend-Endungen/MIME-Erkennung, Frontend-Kandidaten, Symbol-/Fehler-Fallback, Umfangsdokument und DE/EN-Wiki aktualisiert. Keine neuen UI-Texte nötig.

**Abdeckung / Einschränkung gegenüber einer universellen Auslegung des Auftrags:** Die Format-Endungen sind unterstützt, nicht jede proprietäre Kamera-Variante. Nicht unterstützt sind u. a. BigTIFF, verteilte JPEG-Strips, CR3-Burst-Tracks mit mehreren Samples sowie unbekannte MakerNotes. Die größte Vorschau ist die größte in den erkannten Strukturen, nicht eine Garantie über unbekannte Strukturen. Vorschlag für den Folgeumfang: konkrete betroffene Kameradateien zunächst als Regression aufnehmen, dann gezielt weitere Layouts ergänzen. Unbekannte oder über den Parsergrenzen liegende Dateien liefern `unreadable`, sofern keine unterstützte Vorschau vorliegt; fehlerhafte erkannte Strukturen verwerfen die Datei. Diese Einschränkung ist ausdrücklich kein Anspruch auf universelle RAW-Unterstützung.

Tests verwenden kleine erzeugte Fixtures (<50 KB), keine fremden Fotodateien: Erfolg/Defekt/fehlende Vorschau/Pixelbombe für jede der neun Endungen, Big-Endian, MakerNotes, JPEG-Strips/SubIFD, CR3-JPEG-Track versus PRVW, Orientierung 1–8 und Doppelrotationsschutz, größte Pixelzahl statt Dateilänge, ungültige Offsets/Längen, zyklische IFDs, Rekursion, Trunkierungen, Ausschluss von Sensor-JPEG, Fernziel-Erlaubnis/5 MB, Cache und Abbruch. Frontend prüft alle Endungen und die tatsächlichen RAW-/HEIC-/HEIF-Fallback-Kacheln.

Formatreferenzen (nur für Strukturverständnis, kein übernommener Parsercode): [Canon CR3-Struktur](https://github.com/lclevy/canon_cr3), [ExifTool PanasonicRaw](https://github.com/exiftool/exiftool/blob/master/lib/Image/ExifTool/PanasonicRaw.pm), [Olympus](https://github.com/exiftool/exiftool/blob/master/lib/Image/ExifTool/Olympus.pm), [Nikon](https://github.com/exiftool/exiftool/blob/master/lib/Image/ExifTool/Nikon.pm), [Pentax](https://github.com/exiftool/exiftool/blob/master/lib/Image/ExifTool/Pentax.pm).

### #104: offen — passende Lizenzkandidaten gefunden, Integration blockiert

**Nicht behaupten, es gebe keine permissive reine-Rust-HEVC-Lösung.** Die Recherche über Web-Primärquellen ergab:

| Kandidat | Befund | Entscheidung in diesem Checkout |
|---|---|---|
| [heic-rs](https://github.com/tbraun96/heic-rs), Manifest im recherchierten main: 0.1.5 | Eigenständiger HEIF-Container + HEVC-Stillbilddekoder, MIT ODER Apache-2.0, kein C/unsafe; optional Rayon. Öffentliche Pixelgrenze, Containertransformationen, gepflegte Tests/Fuzzing laut Projekt. | Plausibler Kandidat. Kein lokal verfügbarer Quell-/Crate-Cache; Bezug und Integrationsprüfung blockiert. |
| [Heifer](https://github.com/HarpeLm/Heifer) | Reines Rust, MIT ODER Apache-2.0, HEIF+HEVC, aktuell dokumentierte Decoder-only-Option und Pixelgrenzen; veröffentlichte und main-Dokumentation unterscheiden sich im Versionsstand. | Ebenfalls Kandidat; genaue veröffentlichte Version samt transitiven Abhängigkeiten und Ressourcen-/Abbruchverhalten lokal noch zu prüfen. |
| [imazen/heic](https://github.com/imazen/heic) | Reiner Rust-HEVC-Dekoder, aber AGPL-3.0 oder kommerziell. | Nicht durch die erlaubten permissiven Lizenzen gedeckt. |
| [rust_h265](https://github.com/roticv/rust_h265) | Reiner Rust-HEVC-Videodekoder, MIT/Apache-2.0; allein keine fertige HEIF-Vorschau-Pipeline. | Zusätzlich Container-/Transformationsintegration nötig; keine Aufnahme. |
| [libheif](https://github.com/strukturag/libheif) / libde265 und Rust-Bindings | C/C++, LGPL-Bibliotheken; Rust-Bindings beseitigen diese Abhängigkeiten nicht. | Vom Auftrag ausdrücklich ausgeschlossen. |

Der Shell-Versuch, Primärquellen von `raw.githubusercontent.com` zu laden, und `cargo search heic-rs --limit 3` scheiterten beide mit DNS-Fehler (`Could not resolve host`). Es gibt keinen lokalen Cache für heic-rs oder Heifer. Keine Berechtigungserweiterung versucht. Eine nicht kompilier- und prüfbare neue Dekoder-Abhängigkeit wurde nicht eingetragen. **Abweichung/Vorschlag:** #104 trotz vorhandener Lizenzkandidaten offenlassen und nach verfügbarem Crate-Zugriff einen Kandidaten mit präziser Versionsbindung, Grenzen vor jeder Dekodierung/Allokation, Abbruchprüfung und kleinen echten HEVC-Fixtures integrieren. Die strikte Eignung im Sinne von COMMON.md ist noch nicht erwiesen.

Die Copyright-Lizenz beantwortet die Patentfrage nicht: [heic-rs weist ausdrücklich darauf hin](https://github.com/tbraun96/heic-rs#license), dass seine Lizenz keine Rechte an HEVC-Standardpatenten gewährt; [Imazen dokumentiert dieselbe Trennung](https://github.com/imazen/heic#patents). Keine Aussage über Patentfreiheit oder eine konkrete Lizenzpflicht dieser Distribution.

Der im Auftrag erlaubte alternative Weg bleibt möglich: ausschließlich tatsächlich JPEG-kodierte eingebettete Thumbnails aus HEIC extrahieren, ohne HEVC. Nicht jede HEIC-Datei enthält so ein JPEG; ein HEVC-Thumbnail darf dabei nicht als JPEG behandelt werden. Dieser optionale Extraktor wurde nicht eingebaut. HEIC/HEIF bleiben unverändert `unsupported`/Symbol, mit Backend- und Frontend-Regressionstests.

### Prüfungen / Umgebung

- Erste vereinbarte Prüfkette stoppte bei `npm run typecheck`: `tsc: not found` (node_modules fehlte).
- Behebung ohne Netz und ohne Änderung eines anderen Checkouts: vorhandene node_modules aus `dualfile-wt-043-build` als eigenständige Kopie in diesen Checkout übernommen; package-lock.json in beiden Checkouts SHA256 `415f863e2d706a8ec849bf06999235046a849019c85a8a38fdef568d6882823f`; keine Symlinks nach außen.
- Tauri ist **nicht** Mitglied des Root-Cargo-Workspaces. `pkg-config` fehlt hier; keine GTK/Tauri-Kompilation oder Tauri-Tests. `cargo fmt --manifest-path src-tauri/Cargo.toml --check` erfolgreich. Tauri-Tests bleiben ausdrücklich beim Auftraggeber.
- Vereinbarte Prüfkette exakt ausgeführt:

```sh
npm run typecheck && npm test && npm run build && cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```

Ergebnis: **Exit 101**, nicht vollständig grün. Vollausgabe in `/tmp/dualfile-b-proof.log`.

| Schritt | Ergebnis |
|---|---|
| `npm run typecheck` | erfolgreich |
| `npm test` | 97 Testdateien bestanden, 1 übersprungen; 1.875 Tests bestanden, 1 übersprungen |
| `npm run build` | erfolgreich; Warnungen zu Chunks >500 kB und `INEFFECTIVE_DYNAMIC_IMPORT` von Tauri `window.js` |
| `cargo fmt --check` | erfolgreich |
| `cargo clippy --workspace --all-targets -- -D warnings` | erfolgreich |
| `cargo test --workspace` | Core: 614 bestanden, 1 fehlgeschlagen; Abbruch vor weiteren Targets |

Der fehlgeschlagene bestehende Test `lister::tests::a_unix_socket_is_refused` scheitert beim Anlegen seines Unix-Sockets (`PermissionDenied`, `Operation not permitted`, `lister.rs:547`). Der Test wurde nicht geändert, übersprungen oder als bestanden umgedeutet. Alle **neun neuen Backend-Tests** (#105 und HEIC-Fallback) bestanden in diesem Lauf. Der ergänzende fokussierte Frontend-Lauf bestand mit 73 Tests in zwei Dateien (`/tmp/dualfile-b-ui-targeted.log`). Ein parallel gestarteter Rust-Lauf meldete denselben Core-Socketfehler (`/tmp/dualfile-b-rust.log`); keine Wiederholung zur Erzeugung eines scheinbar grünen Ergebnisses.

Die durch den Core-Abbruch noch nicht ausgeführten Targets wurden separat geprüft:

```sh
cargo test -p dualfile-platform -p dualfile-plugin -p dualfile-remote --no-fail-fast
cargo test -p dualfile-core --test flatpak --test perf_listing --test trash_mounts --no-fail-fast
cargo test -p dualfile-core --doc
```

- Platform: 5 bestanden.
- Plugin: Unit-Tests 24 bestanden; Integration host 22 bestanden, 1 fehlgeschlagen, 1 ignoriert; package 13, packer 3, vfs 13 bestanden. Der bestehende Host-Test `unsandboxed_needs_the_explicit_flag_in_the_pinned_state_and_is_logged` erwartet einen Zugriff ohne Plugin-Sandbox, wird aber von der äußeren Ausführungs-Sandbox mit `Operation not permitted` gestoppt.
- Remote: 198 bestanden, 34 fehlgeschlagen, 5 ignoriert. 32 Fehler melden verweigerte Socket-Zugriffe (`Operation not permitted`); zwei Askpass-Tests melden `Read-only file system` beim Aufbau des Laufzeitverzeichnisses. Vollständige Testnamen und Fehler in `/tmp/dualfile-b-rest.log` (Exit 101).
- Core-Integration: Flatpak und Trash-Mounts bestanden (2 Tests); 3 vorhandene Lastmessungen regulär ignoriert. Doc-Tests erfolgreich, keine Fälle. Ausgabe `/tmp/dualfile-b-core-integration.log`.
- `git diff --check` und abschließendes `cargo fmt --check` erfolgreich. Nach der Prüfkette nur Kommentar-/Whitespace- und Berichtsänderungen.

**Verweigerte/blockierte Aktionen:** DNS zu GitHub/crates.io; Socket-Anlage und Askpass-Laufzeitverzeichnis durch die Sandbox; Tauri-Bau mangels GTK/pkg-config nicht ausgeführt. Keine Eskalation, kein Sandbox-Umgehen, keine Änderung der betroffenen Bestandstests. Kein Commit/Push/Publish. Vollständiger grüner Rust-/Tauri-Nachweis muss in einer geeigneten Umgebung nachgeholt werden.

### Geänderte Dateien

| Datei | Änderung |
|---|---|
| `crates/dualfile-core/src/thumbs/raw.rs` (neu) | Begrenzter RAW-JPEG-Extraktor |
| `crates/dualfile-core/src/thumbs.rs` | RAW-Routing innerhalb bestehender Grenzen, Cache-Revision |
| `crates/dualfile-core/src/similar.rs` | Optionale äußere Orientierung im gemeinsamen JPEG-Pfad; bestehende Aufrufer unverändert |
| `crates/dualfile-core/src/lister.rs` | RAW-Signaturen/Endungen als Bild-MIME erkennen |
| `crates/dualfile-core/src/thumbs/tests.rs` | RAW- und HEIC-Fallback-Regressionen |
| `src/state/thumbs.ts` | Neun RAW-Endungen für Vorschauanfragen |
| `src/state/thumbs.test.ts` | Endungen und Fehler-/Symbolzustände |
| `src/app.thumbs.test.tsx` | Gerenderte RAW-/HEIC-/HEIF-Fallbacks und Anfrageauswahl |
| `docs/plans/043-thumbnails.md` | Aktualisierter Umfang |
| `docs/wiki/thumbnails.md` (neu) | Formatliste und Grenzen EN+DE |
| `CHANGELOG.md` | Unreleased-Eintrag auf Englisch |
| `docs/plans/043-vorschau-folgepakete.md` (neu in dieser Basis) | Dieser angehängte beratende Übergabebericht |

Keine Abhängigkeits-/Cargo.lock-Änderungen. `node_modules`, `dist` und `target` sind ignorierte lokale Prüfartefakte. Keine Validierung mit realen Kameradateien oder einer grafischen Tauri-Sitzung: die Fixtures prüfen die dokumentierten Strukturen, nicht die gesamte Kamera-Modellpalette.

## Korrekturrunde B2 — 2026-12-05 (Codex; beratend, unabhängige Prüfung ausstehend)

Verbindlicher Auftrag: PLAN-B2.md, SHA256 `9d96d73ec24aab09e8ac0184a21933d16a1aaca1f4a697067423176c238b3666` (verifiziert), COMMON.md und PLAN-B.md. Dieser Nachtrag korrigiert die oben dokumentierten Aussagen zu CR3, Auswahl und Fehlerbehandlung. Nur dieser Checkout wurde geändert; kein Commit, Push, Publish oder Aufruf eines anderen Providers.

### Umsetzung der vier Befunde

1. **CR3-UUID:** Die Canon-Vorschau-UUID enthält nach ihren 16 Bytes zwei u32-Werte (0, 1). Die PRVW-Box beginnt bei UUID-Nutzdaten +24, das JPEG bei +0x30. Parser und erzeugte Testvorlage sind korrigiert. PRVW liest die JPEG-Länge aus Nutzdatenbytes 12..16, THMB v0 aus 8..12; beide beginnen das JPEG bei +16. Der neue CR3-Regressionstest prüft diese Struktur sowie THMB v0. Mit temporär wieder eingesetztem altem Offset `+20` scheitert genau dieser Test (Exit 101, `/tmp/dualfile-b2-old-offset.log`); der korrigierte Stand wurde anschließend wiederhergestellt.
2. **Fehlerbehandlung:** Fehler werden an Kandidaten-/Zweiggrenzen abgefangen: defekte oder wiederbesuchte Kind-IFDs, MakerNotes, Pentax-Byte-Reihenfolge, SubIFD-Zeigerlisten, übergroße Kandidaten sowie ungültige Box-Inhalte verlieren nur den betroffenen Zweig. Bereits erkannte Kandidaten bleiben erhalten; nachfolgende Geschwister werden verarbeitet, soweit ihre Grenzen bekannt sind. Bei unlesbarer Box-Länge kann der restliche betroffene Container nicht sicher durchlaufen werden; es gibt keine Signatursuche zur vermeintlichen Wiederherstellung. Unbekannte UUIDs werden übersprungen. Nur Abbruch und erschöpftes gemeinsames Lesebudget propagieren durch sämtliche Parser-Erholungsgrenzen. Ohne gültigen Kandidaten bleibt das Ergebnis `unreadable`. Grenzen bleiben unverändert: Tiefe 12, 512 Einträge/IFD, 64 SubIFD-Zeiger/Tag, 128 gespeicherte Kandidaten, 512 JPEG-Segmente/Kandidat, 16.384 Metadaten-Lesezugriffe, höchstens 64 MiB pro ausgewähltem JPEG. Kein Zurücksetzen des Lesebudgets je Zweig.
3. **Auswahl:** Kleinste Pixelzahl unter den Vorschauen mit mindestens 320 px an der kürzeren Seite; falls keine genügt, größte Pixelzahl. Die Abmessungen stammen ausschließlich aus JPEG-SOF, ohne vorherige Bilddekodierung. Gleichstand: bei kleinster Vorschau kleinere komprimierte Länge, beim Größen-Fallback bisherige größere Länge. Nur das ausgewählte JPEG wird dekodiert. Cache-Revision 4 → 5 verhindert die Weiterverwendung der alten Auswahl. Tests prüfen Reihenfolge-Unabhängigkeit, exakt 320 gegenüber 319 px, verschiedene Seitenverhältnisse und den Fallback.
4. **Dokumentation:** Umfang, Wiki EN/DE und Changelog aktualisiert; dieser Bericht angehängt. **Bekannte Lücke:** Weiterhin keine echten Kameradateien. Insbesondere CR3-trak-Erkennung über `stsd`/`CRAW` ist nur gegen die Spezifikationen und synthetische Fixtures geprüft, nicht gegen reale Kamera-Ausgaben. Die frühere CR3-Erfolgsaussage belegt keine universelle Kamera-Kompatibilität.

#105: B2-Korrekturen umgesetzt. #104: unverändert offen mit dem oben dokumentierten Recherche-/Integrationsbefund; kein neuer HEIC-Dekoder. Keine neuen Abhängigkeiten oder Lizenzänderungen; JPEG-Dekodierung weiterhin mit `image` (MIT/Apache-2.0).

### Geänderte Dateien in B2

- `crates/dualfile-core/src/thumbs/raw.rs`: UUID-Offset, Fehlergrenzen, SOF-Auswahl, Grenz-/Abbruchtest.
- `crates/dualfile-core/src/thumbs/tests.rs`: echtes CR3-Fixture, Regressionen für optionale Fehler und Auswahl; Zyklus mit vorhandener Vorschau nun ausdrücklich erlaubt und separat geprüft.
- `crates/dualfile-core/src/thumbs.rs`: Cache-Revision 5.
- `docs/plans/043-thumbnails.md`: Auswahlregel im Umfang.
- `docs/wiki/thumbnails.md`: Auswahl und Fehlerbehandlung EN/DE.
- `CHANGELOG.md`: B2-Korrekturen unter Unreleased.
- `docs/plans/043-vorschau-folgepakete.md`: dieser Nachtrag.

### Prüfungen B2

Gezielter Lauf `cargo test -p dualfile-core --offline raw_`: **13 bestanden**, keine Fehler (`/tmp/dualfile-b2-targeted.log`). Vier neue Tests; vorhandene RAW-Tests einschließlich Abbruchstatus, Orientierung, Bomben und Fernzielgrenzen bleiben enthalten. Der Test der Erholungsgrenzen prüft zusätzlich Lesebudget, Tiefe, Kandidatenzahl und >64 MiB ohne große Allokation.

Keine funktionale Abweichung vom eingefrorenen B2-Auftrag. Die neue Auswahl ist die ausdrücklich beauftragte Abweichung von PLAN-B. Ungültige Containergrenzen werden nicht erraten; der betroffene Restzweig entfällt. Tauri-Formatprüfung `cargo fmt --manifest-path src-tauri/Cargo.toml --check` erfolgreich. `pkg-config` fehlt weiterhin; keine GTK/Tauri-Kompilation oder Tauri-Tests. Diese verbleiben beim Auftraggeber.

Vereinbarte Prüfkette exakt ausgeführt:

```sh
npm run typecheck && npm test && npm run build && cargo fmt --check && cargo clippy --workspace --all-targets --offline -- -D warnings && cargo test --workspace --offline
```

**Gesamtergebnis: Exit 101, kein vollständiger grüner Nachweis.** Ausgabe: `/tmp/dualfile-b2-proof.log`.

| Schritt | Ergebnis B2 |
|---|---|
| `npm run typecheck` | erfolgreich |
| `npm test` | 97 Dateien bestanden, 1 übersprungen; 1.875 Tests bestanden, 1 übersprungen |
| `npm run build` | erfolgreich; bestehende Warnungen zu Chunks >500 kB und `INEFFECTIVE_DYNAMIC_IMPORT` von Tauri `window.js` |
| `cargo fmt --check` | erfolgreich |
| `cargo clippy --workspace --all-targets --offline -- -D warnings` | erfolgreich |
| `cargo test --workspace --offline` | Core: 618 bestanden, 1 fehlgeschlagen; weitere Targets durch Abbruch nicht ausgeführt |

Der unveränderte Bestandstest `lister::tests::a_unix_socket_is_refused` scheitert beim Anlegen eines Unix-Sockets in `lister.rs:547`: `PermissionDenied`, `Operation not permitted`. Alle RAW-Tests bestehen auch in diesem Gesamtlauf. Keine Tests geändert oder übersprungen, um diesen Umgebungsfehler zu verdecken. Weitere Workspace-Targets wurden in B2 nach dem Core-Abbruch nicht separat wiederholt; frühere Ergebnisse oben sind ausdrücklich Ergebnisse von Paket B. Abschließendes `git diff --check` erfolgreich.

**Verweigerte/blockierte Aktionen B2:** Unix-Socket-Anlage durch die Ausführungs-Sandbox verweigert; Tauri-Bau/-Tests mangels `pkg-config`/GTK nicht ausgeführt. Kein Netzwerkzugriff oder Berechtigungsausweichen versucht. Kein Commit, Push oder Publish. Vollständiger Workspace-/Tauri-Nachweis und reale Kameradateien bleiben für eine geeignete Prüfumgebung offen. Der Bericht ist beratend und ersetzt keine unabhängige Freigabe.
