# Miniaturansicht – Folgepakete

## Paket A: #103 SVG / #106 TIFF – blockiert (2026-12-05)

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
