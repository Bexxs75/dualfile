# Miniaturansicht – Folgepakete

## Paket A: #103 SVG / #106 TIFF – früher blockiert (2026-12-05; Abhängigkeitsblockade durch A2 überholt)

Beratender Arbeitsbericht für die unabhängige Prüfung, keine Abnahme.

- Auftrag: `PLAN-A.md`, SHA256
  `67be70dd9dfb8be8b854e7103de336bb52520fe626d6ac24cee4db9c7ee97621`
  (mit `sha256sum` bestätigt); `COMMON.md` zuerst gelesen.
- Ausschließlich im übergebenen Checkout gearbeitet. Keine Änderungen an einem
  Original-Checkout, kein Commit, Push oder Veröffentlichen.
- **#103 nicht implementiert. #106 nicht implementiert.** Beide behalten die
  bisherige Symbolkachel. Keine Decoder-, API-, Cache-, Frontend- oder Lockfile-Änderung.
  Die Implementierung ist nicht abgeschlossen.

### Abhängigkeiten und Blockade

Die lokalen Cargo-Quellen und beide Lockfiles enthalten weder `resvg`/`usvg`
noch `tiff`. Das vorhandene `image` 0.25.10 enthält den TIFF-Adapter als Quelltext,
aber das Feature ist deaktiviert und dessen Decoder-Abhängigkeit fehlt.
`cargo search resvg --limit 1` und `cargo search tiff --limit 1` endeten jeweils
mit Exit 101:

```text
error: failed to retrieve search results from the registry at https://crates.io
[6] Could not resolve hostname (Could not resolve host: crates.io)
```

Über das separate Web-Recherchewerkzeug waren Dokumentationsseiten lesbar.
Das stellt Cargo keine heruntergeladenen, überprüfbaren Abhängigkeiten bereit.
Geprüfte Kandidaten, **keine eingebauten Bibliotheken**:

- [resvg/usvg](https://github.com/linebender/resvg): MIT/Apache-2.0;
  [resvg 0.50.0](https://docs.rs/crate/resvg/0.50.0) ist ein aktueller Kandidat.
  Vorgeschlagene Fortsetzung: ohne Default-Features, ohne Text/Systemfonts,
  externe und eingebettete Ressourcen vollständig sperren; Dokument-, Knoten-,
  Tiefen-, Geometrie- und Arbeitsgrenzen vor dem Rendern prüfen. Die Durchsetzung
  einer Zeitgrenze während des synchronen Renderns ist noch zu lösen und zu
  testen; ein bloßer Zeitvergleich danach wäre keine harte Laufzeitgrenze.
- [tiff 0.11.3](https://docs.rs/crate/tiff/0.11.3/source/Cargo.toml): MIT,
  Rust-Decoder. Keine Aktivierung des optionalen nativen ZSTD-Pfads vorsehen.
  [Decoder-Limits](https://docs.rs/tiff/0.11.3/tiff/decoder/struct.Limits.html)
  bieten Grenzen für Ausgabepuffer, IFD-Werte und Zwischenpuffer. Vorgeschlagene
  Fortsetzung: erste Seite, Vorabprüfung von Pixeln und Speicher sowie explizite
  Strip-/Tile-Grenzen, Tests für 16-Bit/CMYK/Float und beschädigte Daten.

**Abweichung:** Umgebungsblockade statt Umsetzung. Dies ist ausdrücklich kein
Nachweis, dass keine geeignete permissive Rust-Bibliothek existiert. Keine
selbstgeschriebenen Ersatzdecoder oder ungeprüften Abhängigkeiten eingebaut.
Fortsetzung benötigt verfügbare Crates einschließlich transitiver Abhängigkeiten
(Registry-Zugriff oder bereitgestellter Offline-Cache), dann Implementierung,
Fixtures, Lockfiles, Lizenzinventar und vollständige Abnahme.

Die geplanten Formatlisten in Umfang, Changelog und Wiki wurden nicht als
implementiert aktualisiert. Tests für die neuen Formate fehlen folglich ebenfalls.

### Prüfung

Der exakt vereinbarte Befehl wurde ausgeführt:

```sh
npm run typecheck && npm test && npm run build && cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```

Erster Versuch: Exit 127 bei `sh: 1: tsc: not found` (kein `node_modules`).
Offline-Installation mit leerem temporärem Cache: `ENOTCACHED` für `xmlchars`.
Danach erfolgreiche Installation aus dem vorhandenen npm-Cache mit
`npm ci --offline --cache /home/thebexxs/.npm --logs-dir /tmp/dualfile-vorschau-a-npm-logs --ignore-scripts`:
`added 117 packages, and audited 124 packages in 5s`, `found 0 vulnerabilities`.
Die exakte Prüfkette wurde anschließend erneut gestartet; Ergebnis folgt unten.

Zusätzlich: `cargo fmt --check` und
`cargo clippy --offline --workspace --all-targets -- -D warnings` erfolgreich;
der anschließende Offline-Testlauf wird unten ausgewiesen.

Tauri-Fallback aus COMMON.md: `cd src-tauri && cargo fmt --check` erfolgreich
(Exit 0). `pkg-config` fehlt. Docker ist installiert, aber
`docker info --format '{{.ServerVersion}}'` endet mit Exit 1:
`permission denied while trying to connect to the docker API at unix:///var/run/docker.sock`.
Keine Eskalation versucht (Sitzungsrichtlinie: keine Genehmigungen).
Tauri-Build und Tauri-Tests bleiben dem Auftraggeber überlassen.

Geänderte versionierbare Datei: ausschließlich dieser Bericht.
Alle Prüfergebnisse betreffen den bestehenden Code, nicht SVG-/TIFF-Unterstützung.

#### Endergebnis der exakten Prüfkette

- Typecheck: erfolgreich.
- Vitest: `97 passed | 1 skipped (98)` Dateien,
  `1864 passed | 1 skipped (1865)` Tests, 68,53 Sekunden.
- Build: erfolgreich, 2237 Module; Warnungen zu Chunks über 500 kB und dem
  zugleich statischen/dynamischen Import von `@tauri-apps/api/window.js`.
  Ein zusätzlich gestarteter separater Build war ebenfalls erfolgreich.
- Workspace-Formatprüfung: erfolgreich.
- Workspace-Clippy mit `-D warnings`: erfolgreich.
- Workspace-Tests: Exit 101; Core `605 passed; 1 failed`.
  `lister::tests::a_unix_socket_is_refused` scheitert in `lister.rs:534` beim
  Anlegen eines Unix-Sockets mit `PermissionDenied: Operation not permitted`.
  Die weiteren Workspace-Testprogramme wurden nach diesem Fehler nicht ausgeführt.
  Der zuvor gestartete Offline-Lauf hatte dasselbe Ergebnis (605/1).

Die Prüfkette ist damit **nicht grün**. Der Socket-Test wurde weder verändert
noch übersprungen; die verweigerte Socket-Operation ist eine weitere
Umgebungsblockade. Formatierung und Typecheck belegen keine Umsetzung der zwei
offenen Issues. Neue Funktionstests können erst nach deren Implementierung folgen.


## Fortsetzung Paket A2 – Implementierung (2026-12-05)

Beratender Bericht für die unabhängige Prüfung, keine Abnahme.
Plan `PLAN-A2.md`, SHA256
`62ff1b2cbb2cd50dfc8906f32c874435f0c01a4b6e850154e218bb8b72f4c469`
mit `sha256sum` bestätigt. COMMON.md und PLAN-A.md gelesen. Alle Quellpfade
relativ zu diesem Checkout aufgelöst. Kein Original-Checkout verändert,
kein Commit, Push, Release oder sonstige Veröffentlichung. Kein Netzzugriff,
keine Cargo-Updates; bereitgestellte Manifeste und beide Lockfiles unverändert.

### Umsetzung und Einschränkungen

- **#103 umgesetzt:** SVG/SVG in Großschreibung wird ausschließlich im Backend
  gerastert, höchstens 320 px. PNG mit korrekt entpremultipliziertem Alpha.
  `resvg`/`usvg` 0.45.1 ohne Text-, Systemfont-, Memmap- oder Rasterbildfeatures;
  beide Ressourcenresolver geben zusätzlich immer `None` zurück.
- SVG-Vorprüfung: 256 KiB Dokument, höchstens 2048 XML-Knoten, Tiefe 32
  (einschließlich Dokument-/Eigenknoten), insgesamt 32 KiB Attributwerte,
  numerische Beträge höchstens 16384; auch riesige viewBox-Werte werden vor
  `usvg` abgefangen. XML-DTDs, Entities, Processing Instructions, CSS-Escapes,
  `@`-Regeln, `href`, `url(...)`, Events sowie nicht freigegebene Elemente
  werden abgewiesen. Fehler/Panics beim Parsen und Rastern → `unreadable`.
- **Explizite Einschränkung gegenüber allgemeinem SVG:** nur einfache Formen,
  Pfade, Gruppen, defs und Titel/Beschreibungen; Text wird weggelassen.
  Keine verschachtelten SVGs, use, Bilder, Gradienten, Filter, Muster, Masken,
  Marker, Clipping oder Stylesheets. Auch interne Ressourcenverweise und
  harmlose XML-Entities werden konservativ abgewiesen. Zahlenlimits gelten
  für alle Attributwerte, also auch numerische Teile von IDs/Farben.
  Diese Einschränkung vermeidet Expansionsgraphen und unbeschränkte
  Zwischenbilder; keine Behauptung vollständiger SVG-Kompatibilität.
- Lokales SVG nutzt nun denselben begrenzten Workerpfad wie Fernziele:
  Frist 30 Sekunden, Batch-Abbruch, maximal 16 noch laufende Worker einschließlich
  abgekoppelter Aufträge. Nach Frist `unreadable`, nach Nutzerabbruch `cancelled`;
  verspätete Ergebnisse und ausstehende Cache-Schreibvorgänge werden verworfen.
  **Kein gewaltsamer Threadabbruch:** der Renderer kann bis zur Rückkehr weiterlaufen,
  behält dabei seinen Workerzähler. Dies entspricht dem A2-Mechanismus; die
  Vorprüfungen begrenzen seine Eingaben. Lokale Rasterdateien bleiben unverändert.
- **#106 umgesetzt:** TIF/TIFF über `image` 0.25.10 / `tiff` 0.11.3, nur erste
  Seite. 16-Bit, CMYK und RGB-Float werden konvertiert; nicht unterstützte Varianten
  ergeben `unreadable`. Bestehender CheckedReader/Decoder-Panic-Schutz bleibt aktiv.
  Vor Pixeldekodierung maximal 16384 je Dimension und 256 MiB Ausgabepuffer;
  `image::TiffDecoder::set_limits` begrenzt TIFF-Dekodier-, Zwischen- und IFD-Puffer.
  `tiff::decoder::image::expand_chunk` prüft komprimierte Strip-/Tile-Bytezahlen
  gegen das Zwischenpufferlimit; Tile-Geometrie und Ausgabepuffer werden ebenfalls
  vor dem Entpacken geprüft. Beim Einlesen der Header gelten zunächst die
  endlichen Standardlimits der TIFF-Bibliothek.
- Formatliste in Backend/Frontend und Mock-Vertragstests ergänzt. Keine neue
  MIME-Ausgabe: weiterhin JPEG oder PNG. Cache-Revision 3 → 4, sonst unveränderte
  IPC-/Einstellungs-/Fernzielverträge (Erlaubnis, 5 MiB, 200 je Stapel).
- Keine Wiki-Miniaturseite im Checkout vorhanden: `docs/wiki/thumbnails.md`
  mit DE- und EN-Abschnitten neu angelegt. Umfang und englisches Changelog ergänzt.

### Lizenz- und Featureprüfung (offline)

Beide Lockfiles gegen `HEAD^` (vor der bereitgestellten Abhängigkeitsvorbereitung)
verglichen; Vereinigungsmenge 25 neue Crates. Metadaten mit
`cargo metadata --offline --format-version 1` für Workspace und src-tauri
sowie Cargo.toml-Dateien im Registry-Cache geprüft. In beiden Featuregraphen:
`resvg: []`, `usvg: []`; TIFF nur `default, deflate, fax, jpeg, lzw`.
Kein ZSTD-/Systembibliothekpfad neu aktiviert. Die neuen Crates sind Rust-Code;
keine zusätzlichen C-/Systembibliotheken benötigt.

| Neue Crate | Version | Lizenz laut Cargo-Metadaten |
|---|---|---|
| arrayref | 0.3.9 | BSD-2-Clause |
| arrayvec | 0.7.9 | MIT OR Apache-2.0 |
| bitflags | 1.3.2 | MIT/Apache-2.0 |
| crunchy | 0.2.4 | MIT |
| data-url | 0.3.2 | MIT OR Apache-2.0 |
| euclid | 0.22.14 | MIT OR Apache-2.0 |
| fax | 0.2.7 | MIT |
| float-cmp | 0.9.0 | MIT |
| half | 2.7.1 | MIT OR Apache-2.0 |
| imagesize | 0.13.0 | MIT |
| kurbo | 0.11.3 | Apache-2.0 OR MIT |
| pico-args | 0.5.0 | MIT |
| png | 0.17.16 | MIT OR Apache-2.0 |
| resvg | 0.45.1 | Apache-2.0 OR MIT |
| rgb | 0.8.53 | MIT |
| roxmltree | 0.20.0 | MIT OR Apache-2.0 |
| simplecss | 0.2.2 | Apache-2.0 OR MIT |
| siphasher | 1.0.4 | MIT OR Apache-2.0 |
| strict-num | 0.1.1 | MIT |
| svgtypes | 0.15.3 | Apache-2.0 OR MIT |
| tiff | 0.11.3 | MIT |
| tiny-skia | 0.11.4 | BSD-3-Clause |
| tiny-skia-path | 0.11.4 | BSD-3-Clause |
| usvg | 0.45.1 | Apache-2.0 OR MIT |
| xmlwriter | 0.1.0 | MIT |

Keine GPL/LGPL/MPL- oder unbekannte Lizenz unter diesen 25 Crates.
`python3 scripts/gen-third-party.py` regeneriert das vollständige Inventar:
941 Pakete, UNKNOWN 0. Dessen zwei GPL/LGPL-Ausdrücke betreffen bereits vorhandene
Pakete (keine neuen resvg/TIFF-Abhängigkeiten). Das zuvor veraltete Inventar
enthielt 859 Pakete; die Regeneration holt auch ältere fehlende Einträge nach.

### Tests

- 37 Core-Miniaturtests bestanden. Neu: SVG-Erfolg, Alpha, Zielgröße, Cache,
  Fernziel ohne Zugriff/mit Erlaubnis, Abbruch, defekte Dokumente, Dokument-/Knoten-/
  Tiefen-/Geometriegrenzen, riesige viewBox, externe/embedded/interne Referenzen,
  Entities, Stylesheets, Scripts, Events, Filter.
- TIFF: 8-/16-Bit, CMYK, RGB-Float, gültige zweite Seite mit anderem Pixelwert
  (nur erste wird angezeigt), ungültige zweite Seite wird nicht traversiert,
  gültige Tiles, Tile-Bombe bei kleinen Bildmaßen, Strip-Bytezahl-Bombe,
  übergroße Dimensionen/Ausgabepuffer, abgeschnittene/defekte Daten.
  Alle Fixtures zur Laufzeit erzeugt, keine großen Binärdateien.
- Frontend: neue Formate inklusive Großschreibung, SVGZ-Symbolfallback,
  Ladeanforderungen im Raster und Mock-Vorschau angepasst.
- Neuer Tauri-Service-Test prüft lokale SVG-Frist und Abbruch mit absichtlich
  zurückgehaltenem Ergebnis: kein verspäteter Cacheeintrag, Worker bleibt bis
  Rückkehr gezählt. Dieser Test benötigt die externe Tauri-Prüfumgebung.

### Prüfkette und Umgebungsgrenzen

Erster Lauf endete bei zwei veralteten SVG-Frontend-Erwartungen; diese korrigiert.
Erneut ausgeführter vereinbarter Befehl, vollständige Ausgabe lokal unter
`/tmp/dualfile-a-proof.log`:

```sh
npm run typecheck && npm test && npm run build && cargo fmt --check && cargo clippy --workspace --all-targets --offline -- -D warnings && cargo test --workspace --offline
```

Zweiter Lauf: Typecheck, Vitest (1867 bestanden, 1 übersprungen), Build und
Formatprüfung bestanden; Clippy fand einen redundanten Struct-Update-Ausdruck
und drei konstante `chunks_exact_mut`-Aufrufe in den neuen Tests. Diese behoben.
Der finale vollständige Lauf steht in `/tmp/dualfile-a-proof-final.log`;
Ergebnis folgt unten.

Tauri-Fallback: `cargo fmt --manifest-path src-tauri/Cargo.toml --check`
erfolgreich. `pkg-config` ist nicht installiert. Docker verweigert den Zugriff:
`permission denied while trying to connect to the docker API at unix:///var/run/docker.sock`.
Keine Eskalation versucht; Sitzungsrichtlinie erlaubt keine Genehmigungen.
**Tauri-Build und Tauri-Service-Tests nicht ausgeführt; dem Auftraggeber überlassen.**
Die neue Frist-/Abbruchprüfung ist daher noch nicht durch einen Tauri-Testlauf belegt.

### Geänderte Dateien

- `crates/dualfile-core/src/thumbs.rs` – neue Formatzweige, begrenztes SVG-Lesen, Cache-Revision.
- `crates/dualfile-core/src/thumbs/svg.rs` – sichere Teilmenge, Vorprüfung und Rasterung.
- `crates/dualfile-core/src/thumbs/tests.rs` – SVG-/TIFF-Fixtures und Regressionstests.
- `crates/dualfile-core/src/lister.rs` – TIFF-MIME-Erkennung mit Tests (Classic/BigTIFF, beide Bytefolgen).
- `src-tauri/src/thumbnails.rs` – lokale SVGs im Frist-Workerpfad, Test für verspätete Ergebnisse.
- `src/state/thumbs.ts`, `src/state/thumbs.test.ts` – Formatliste und Symbolfallbacks.
- `src/app.thumbs.test.tsx`, `src/ipc/thumbMock.test.ts` – Lade- und Mock-Vertragstests.
- `CHANGELOG.md`, `docs/plans/043-thumbnails.md`, `docs/wiki/thumbnails.md` – Umfang/DE+EN-Dokumentation.
- `THIRD-PARTY-LICENSES.md` – vollständiges offline regeneriertes Lizenzinventar.
- `docs/plans/043-vorschau-folgepakete.md` – dieser angehängte Bericht, frühere Blockade als überholt markiert.

### Endergebnis der finalen Prüfkette

- **Gesamtexit: 101, nicht vollständig grün.**
- `npm run typecheck`: Exit 0.
- `npm test`: Exit 0; `97 passed | 1 skipped (98)` Dateien,
  `1867 passed | 1 skipped (1868)` Tests.
- `npm run build`: Exit 0. Bestehende Warnungen zu Chunks über 500 kB und
  zugleich statischem/dynamischem Import von `@tauri-apps/api/window.js`.
- `cargo fmt --check`: Exit 0.
- `cargo clippy --workspace --all-targets --offline -- -D warnings`: Exit 0.
- `cargo test --workspace --offline`: Exit 101; Core **611 bestanden, 1 fehlgeschlagen**.
  Alle neuen SVG-, TIFF- und MIME-Tests bestanden. Der vorhandene Test
  `lister::tests::a_unix_socket_is_refused` scheitert beim Anlegen eines Unix-Sockets
  mit `PermissionDenied: Operation not permitted` (`lister.rs:542`). Gleiche
  Umgebungsblockade wie im ersten Paket-A-Lauf; Test nicht geändert oder übersprungen.
  Weitere Workspace-Testprogramme wurden nach diesem Fehler nicht ausgeführt.
- Zusätzlich Tauri-Formatprüfung und `git diff --check`: erfolgreich.
- Vollständige finale Ausgabe: `/tmp/dualfile-a-proof-final.log`;
  gezielter Core-Lauf (37 Miniaturtests): `/tmp/dualfile-a-focused-final.log`.

Offen für die unabhängige Prüfung: vollständiger Workspace-Testlauf in einer
Umgebung mit Unix-Sockets sowie Tauri-Build/-Tests mit GTK. Keine Freigabe,
kein Commit, Push oder Veröffentlichung durch diesen Bericht.

## Korrekturrunde Paket A3 (2026-12-05)

Beratender Bericht für die unabhängige Prüfung, keine Abnahme.
`PLAN-A3.md`, SHA256
`6829f77c3d06d6388a410338c670dbb4b00564e3a79259b6c3b1e7c1fcb1ec6e`
bestätigt; COMMON, A, A2 und der bestehende Bericht gelesen. Ausschließlich dieser
Checkout wurde bearbeitet. Kein Commit, Push, Veröffentlichen oder Netzzugriff.
Keine neuen Abhängigkeiten oder Lockfile-Änderungen. TIFF bleibt unverändert.

### Umsetzung der fünf Befunde

1. SVG-Attribute sind jetzt ausschließlich per Erlaubnisliste zulässig. Auch
   namensraumqualifizierte Attribute und fremde Namensraumdeklarationen werden
   abgewiesen. `filter`, `mask`, `clip-path`, alle Marker, `style`, `class` und
   unbekannte Attribute erreichen den Renderer nicht. Zusätzlich gelten insgesamt
   4096 Bytes für `d`/`points`, maximal acht Transformationsebenen und acht Funktionen
   je Transformationsattribut. Die aufgelösten Transformationsmatrizen müssen endlich
   und je Komponente höchstens 16384 sein. Dash-Listen: höchstens 256 Bytes/32 Zahlen,
   strikt positive Segmente. Nach dem begrenzten usvg-Parsing, vor dem Rendern,
   wird über alle gestrichelten Pfade die obere Längenschranke ihrer Kontrollpolygone
   durch das kleinste Dash-Segment geteilt; Gesamtbudget 4096 Schritte. Das gilt
   auch für geerbte Striche und in Pfade umgewandelte Formen.
2. SVG-Worker haben einen eigenen atomaren Zähler, Grenze vier einschließlich
   abgekoppelter Threads. Andere Fernziel-Worker behalten unabhängig ihre Grenze 16.
   Cache merkt SVG-Versuche vor dem Rendern für die Sitzung. Erst die rechtzeitige
   Veröffentlichung hebt den Eintrag auf; Fristüberschreitung, Abbruch, Fehler oder
   verworfene Veröffentlichung lassen ihn bestehen. Auch Cache-Leeren hebt diese
   Sperre nicht auf. Neue Revisionen (Änderungszeit/Größe) dürfen starten.
   Gleichzeitige Versuche derselben Revision werden ebenfalls unterdrückt.
3. Kleine SVGs werden auf längste Kante 320 hochskaliert; Pixmap höchstens 320×320.
   Cache-Format 4 → 5 verhindert die Nutzung alter, kleiner oder inzwischen
   unzulässiger SVG-Vorschauen.
4. Lizenzinventar auf `main` zurückgeführt und nur um die 23 gegenüber dessen
   Lockfiles neuen Pakete ergänzt (859 → 882). Alle übrigen Zeilen von `main`
   unverändert. Die in A2 genannten `bitflags 1.3.2` und `siphasher 1.0.4` sind
   gegenüber dem heutigen `main` bereits vorhanden. Bibliotheken/Lizenzen wie A2;
   keine neue Bibliothek in A3.
5. Wiki DE+EN, Umfang und englisches Changelog aktualisiert. Die Teilmenge ist
   ausdrücklich dokumentiert: keine fremden Namensräume, kein `&`, `@`, `<style>`,
   Inline-Stile, Verläufe, `<use>`, Filter oder Ressourcenverweise. Inkscape- und
   Illustrator-Dateien erhalten deshalb häufig nur das Symbol („Nicht lesbar“).

### Grenzen und konkretisierte Entscheidungen

- Kein gewaltsamer Threadabbruch: resvg bietet ihn nicht. Zeitgrenze verwirft
  Ergebnisse; maximal vier SVG-Threads dürfen bis zur Rückkehr weiterlaufen.
- Ohne Änderungszeit ist keine zuverlässige Revision erkennbar. Fehlgeschlagene
  SVGs werden deshalb konservativ nach Ort/Größe gesperrt. Erfolgreiche Vorschauen
  ohne Zeitstempel bleiben ungespeichert und können erneut erzeugt werden; ein
  späterer Fristablauf des zugehörigen Jobs sperrt auch diesen Versuch.
- Die Sitzung merkt maximal 8192 Versuche. Danach werden neue SVG-Revisionen
  abgewiesen, statt alte Fristüberschreiter zu vergessen und erneut zu starten.
  Diese zusätzliche Speichergrenze sowie die strengeren Dash-/Transformations-
  Grenzen sind im Wiki ausgewiesen. Keine Aufweichung des gefrorenen Auftrags.

### Tests und geänderte Dateien

- `crates/dualfile-core/src/thumbs/svg.rs`: Erlaubnisliste, Rechenbudgets, Skalierung.
- `crates/dualfile-core/src/thumbs.rs`: revisionsbezogene Sitzungssperre, Cache-Version.
- `crates/dualfile-core/src/thumbs/tests.rs`: zwölf Bomben aus dem bereitgestellten
  Ordner jeweils `unreadable` unter einer Sekunde; normales Beispiel bleibt OK.
  Zusätzlich verbotene Attribute/Namensräume, Dash-Nullsegmente/kleinste Segmente,
  Hochskalierung, verworfene Veröffentlichung, Cache-Leeren, neue Revision und
  fehlender Zeitstempel.
- `crates/dualfile-core/src/thumbs/fixtures/svg/`: alle 13 bereitgestellten SVGs
  unverändert übernommen (ein normales, zwölf Bomben), jedes unter 50 KB.
- `src-tauri/src/thumbnails.rs`: eigener SVG-Zähler; bestehender Frist-/Abbruchtest
  angepasst; neuer Test hält vier erfolgreiche Renderer künstlich zurück, prüft
  Ablehnung des fünften, freien Fernzielzugriff und unterdrückten Wiederholungsversuch
  nach Freigabe der alten Worker.
- `THIRD-PARTY-LICENSES.md`, `CHANGELOG.md`, `docs/plans/043-thumbnails.md`,
  `docs/wiki/thumbnails.md`, `docs/plans/043-vorschau-folgepakete.md`.

### Prüfergebnisse und blockierte Aktionen

Gezielter Zwischenlauf: `cargo test --offline -p dualfile-core thumbs:: --lib`,
40 bestanden, 0 fehlgeschlagen (1,71 s), inklusive aller Bomben-Fixtures.
Danach wurde der Test für SVGs ohne Zeitstempel ergänzt; Endnachweis unten.

Tauri-Fallback aus COMMON: `cargo fmt --manifest-path src-tauri/Cargo.toml --check`
erfolgreich. `pkg-config` fehlt; `docker info --format '{{.ServerVersion}}'` endet
mit Exit 1: `permission denied while trying to connect to the docker API at
unix:///var/run/docker.sock`. Keine Eskalation versucht (Genehmigungen nicht erlaubt).
**Tauri-Build und Tauri-Service-Tests nicht ausgeführt; dem Auftraggeber überlassen.**
Der neue Worker-Test ist daher noch nicht durch einen Tauri-Testlauf belegt.

Die vereinbarte vollständige Prüfkette wurde unverändert gestartet:

```sh
npm run typecheck && npm test && npm run build && cargo fmt --check && cargo clippy --workspace --all-targets --offline -- -D warnings && cargo test --workspace --offline
```

#### Endergebnis der vollständigen Prüfkette

- **Gesamtexit 101, nicht vollständig grün.** Vollständige Ausgabe:
  `/tmp/dualfile-a3-proof.log`.
- Typecheck: Exit 0.
- Vitest: Exit 0; `97 passed | 1 skipped (98)` Dateien,
  `1867 passed | 1 skipped (1868)` Tests, 115,63 s.
- Build: Exit 0; 2237 Module. Bestehende Warnungen zum zugleich statischen/
  dynamischen Tauri-window-Import und zu Chunks über 500 kB.
- Workspace-Formatprüfung: Exit 0.
- Workspace-Clippy, offline mit `-D warnings`: Exit 0.
- Workspace-Tests, offline: Exit 101; Core **615 bestanden, 1 fehlgeschlagen**.
  Alle neuen SVG-Tests bestanden. Vorhandener Test
  `lister::tests::a_unix_socket_is_refused` scheitert in `lister.rs:542` beim
  Anlegen eines Unix-Sockets: `PermissionDenied: Operation not permitted`.
  Derselbe Umgebungsbefund wie A/A2. Test unverändert und nicht übersprungen;
  nach dem Fehler wurden weitere Workspace-Testprogramme nicht ausgeführt.
- Finaler gezielter Core-Lauf: **41 Miniaturtests bestanden**, 0 fehlgeschlagen,
  2,30 s; Ausgabe `/tmp/dualfile-a3-focused-final.log`. Beinhaltet den nachträglich
  ergänzten Test für fehlenden Zeitstempel.
- `cargo fmt --manifest-path src-tauri/Cargo.toml --check` und `git diff --check`:
  Exit 0. Alle 13 SVG-Fixtures bytegleich mit den bereitgestellten Originalen
  geprüft; jedes unter 50 KB.

Offen für den unabhängigen Prüfer: Tauri-Build/-Tests mit GTK und vollständiger
Workspace-Testlauf mit erlaubten Unix-Sockets. Keine Freigabe durch diesen Bericht.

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
