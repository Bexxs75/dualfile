# #43 Miniaturansicht (Thumbnails) – Umsetzungsvorgabe

Stand 05.12.2026. Freigegebenes Mockup: https://claude.ai/artifact/FA5xu4BVdT1N2iyB1Uq8S2
(Quelle: Worktree `dualfile-wt-043-mockup/mock/`, Dateien `mock.js`, `mock.css`; die echte UI-Struktur steht dort als Vorbild.)

## Ziel
Jede Seite (Pane) bekommt einen Ansichtsmodus **Details** (heutige Liste) oder **Thumbnails** (Kachelraster wie Total Commander:
Vorschau, darunter Dateiname, darunter Endung; Ordner und „..“ als Kacheln). Die Fußzeile zählt wie bisher.

## Entscheidungen (User, 05.12.2026)
- Nur zwei Modi: `details` | `thumbs`. Keine dritte „Liste“-Ansicht.
- Ansicht und Größe werden **je Ordner** gemerkt (Ort + Pfad), abschaltbar in den Einstellungen („Remember view per folder“). Speicher: `localStorage`
  Schlüssel `dualfile.viewmodes.v1`, höchstens 500 Einträge (älteste fliegen raus), alles in try/catch. Ohne Eintrag gilt `details` + Standardgröße.
- Größen: `s` (Kachel 104 px, Vorschau 74 px hoch), `m` (152/112), `l` (226/168) – Werte aus dem Mockup, Standard `m`.
- Fernziele (SFTP, WebDAV, SMB, NFS …): Standard **fragen**. Nie automatisch Bilder herunterladen.
- **Umfang:** JPG, PNG, WebP, GIF, BMP sowie seit Paket A SVG (begrenzte Vektorgrafik ohne Text/Ressourcen) und TIFF (erste Seite); seit Paket B RAW (CR2, CR3, NEF, ARW, DNG, ORF, RW2, RAF, PEF) über eingebettete JPEG-Vorschauen; seit Paket C Bilder auch innerhalb der eingebauten Archivformate (ZIP, TAR einschließlich gzip/bzip2/xz, 7Z und RAR mit vorhandenem Archivhelfer) und lokale Videos.
  SVG nutzt `resvg` ohne optionale Features und nur mit einer Attribut-Erlaubnisliste (keine Styles/Filter/Verläufe/fremden Namensräume; Details und Budgets in `docs/wiki/thumbnails.md`); TIFF nutzt den begrenzten `image`-Decoder.
  RAW (Folgepaket B, #105) nutzt ausschließlich eingebettete JPEG-Vorschauen, die kleinste nach Pixelzahl mit mindestens 320 px an der kürzeren Seite in den unterstützten Strukturen (sonst die größte), mit EXIF-Orientierung. Keine RAW-Entwicklung; ohne lesbare JPEG-Vorschau → `unreadable`. Proprietäre, nicht erkannte Varianten werden nicht geraten.
  Archivvorschauen entpacken höchstens 64 MiB pro Lesevorgang, zusätzlich begrenzt durch `thumbMaxFileMb` bzw. 5 MiB auf Netzwerk-Mounts. Bekannte Einschränkung bei TAR.GZ/Solid-7Z: Versatz plus Eintragsgröße zählen gegen `thumbMaxFileMb` und die 64-MiB-Grenze, auf Netzwerk-Mounts gegen 5 MiB; auch kleine späte Einträge können ohne Vorschau bleiben. Plugin-Archive bleiben ohne Vorschau, da deren Schnittstelle keine begrenzte Extraktion erlaubt.
- Lokale MP4, MKV, MOV, AVI, WebM und M4V bekommen optional ein Standbild bei 1 s über **systemseitiges ffmpeg im PATH**, ohne gebündelten Dekoder. 10 s Frist, harter Kill, maximal 1 MiB PNG-Ausgabe, längste Kante 320 px. Die Bildgrößengrenze gilt nicht für Videos. Keine Videos auf Fernzielen, Netzwerk-Mounts oder in Archiven. Fehlt ffmpeg (auch im Flatpak-Sandbox-PATH), bleibt das Symbol. Ein einzelner Hinweis in den Miniatur-Einstellungen erklärt die Voraussetzung (DE/EN).
- SVGZ, HEIC/HEIF und weitere Formate bleiben Symbolkacheln. #104 (HEIC) bleibt offen: permissive reine-Rust-HEVC-Kandidaten existieren, konnten in der eingeschränkten Bauumgebung aber nicht bezogen und integriert geprüft werden; siehe `043-vorschau-folgepakete.md`. SFTP-/WebDAV-Archive bleiben wie in der bestehenden Archivansicht nicht adressierbar.

## Vertrag Backend ⇄ Oberfläche

### Einstellungen (neue Schlüssel, camelCase im Frontend, snake_case in Rust)
| Schlüssel | Typ | Standard | Bereich |
|---|---|---|---|
| `thumbSize` | `"s"\|"m"\|"l"` | `"m"` | |
| `thumbRememberView` | bool | `true` | |
| `thumbMaxFileMb` | number | `256` | nur 64, 256, 1024 |
| `thumbRemote` | `"ask"\|"never"\|"always"` | `"ask"` | |
| `thumbCacheLimitMb` | number | `512` | 128–8192, Schritte 128 |

Einstellungs-Version/Migration nach dem bestehenden Muster in `settings.rs`/`convert.rs` (alte Dateien laden unverändert, Standardwerte).

### Befehle (Tauri) – Vorbild `src-tauri/src/similar_space.rs` (ThumbnailGate) und `crates/dualfile-core/src/similar.rs::render_thumbnail_checked`
Adressierung der Datei wie bei den vorhandenen Lese-Befehlen (Betrachter / `stat`): derselbe Ort+Pfad-Typ, den die Liste benutzt.

```ts
type ThumbStatus = "ok" | "unsupported" | "too_large" | "unreadable" | "remote_off" | "cancelled";
interface ThumbResult { status: ThumbStatus; mime?: "image/jpeg" | "image/png"; bytes?: number[]; width?: number; height?: number }

thumbnailGet(batch: number, location: <Ort+Pfad wie vorhanden>, allowRemote: boolean): Promise<ThumbResult>
thumbnailCancelBatch(batch: number): Promise<void>
thumbnailCacheInfo(): Promise<{ bytes: number; files: number }>
thumbnailCacheClear(): Promise<void>
```
- Ein einziger Cache-Rand: **längste Kante 320 px**, unabhängig von der Anzeigegröße (Frontend skaliert). JPEG (Qualität ~80), PNG nur bei Alphakanal.
- Cache-Schlüssel: Ort + Pfad + Änderungszeit + Größe (+ Cache-Format-Version). Ändert sich die Datei, entsteht eine neue Vorschau; die alte wird beim Aufräumen entfernt.
- Cache-Ordner: im Cache-Verzeichnis der App (nicht im Konfigurationsordner), Dateirechte nur für den Benutzer (0600/0700). Aufräumen nach Obergrenze `thumbCacheLimitMb`, älteste zuerst (Zugriffszeit), beim Start des ersten Auftrags und beim Überschreiten von 105 % der Obergrenze; je Vorschau werden 4 KiB Verwaltungsaufwand mitgezählt.
- Lesbarkeit: Bildquelle größer als `thumbMaxFileMb` → `too_large` (ohne Lesen). Ausreichende Schutzgrenzen gegen Dekompressionsbomben (z. B. `image::Limits`, höchstens ~200 Megapixel, begrenzter Speicher). Defekte Datei → `unreadable`. Anderes Format → `unsupported`.
- Gleichzeitigkeit: begrenzt (z. B. höchstens `min(4, Kerne)` Dekodierungen gleichzeitig, bestehende `ThumbnailGate` nutzen/erweitern). `thumbnailCancelBatch` bricht wartende und laufende Aufträge dieses Stapels ab (Ergebnis `cancelled`).
- **Fernziele:** Ist der Ort nicht lokal und `allowRemote == false` → sofort `remote_off`, ohne Netzzugriff. Mit `allowRemote == true`: nur Dateien bis **5 MB**, höchstens **200** Dateien je Stapel (darüber `remote_off`), nie ganze Ordner, Abbruch über Cancel. Die Frontend-Logik entscheidet über Fragen/Nie/Immer; das Backend erzwingt nur die Grenzen.
- Nur Fernziele und Netzwerk-Mounts: nach 30 Sekunden `unreadable`; `cancelled` ausschließlich bei Stapelabbruch. Lokale Rasterdateien haben keine Frist und werden nicht abgekoppelt. Seit Paket A nutzen auch lokale SVG-Dateien den begrenzten Workerpfad mit 30-Sekunden-Frist; verspätete Ergebnisse werden verworfen.
- Pfade/Namen nur über die vorhandene Pfad-Validierung; keine Shell. Ausnahme für Video: optionales systemseitiges ffmpeg mit festen Argumenten, nur dem geöffneten lokalen Eingabedeskriptor (`-fd 0 -i fd:`, Protokoll-Whitelist `fd`; nur bei ffmpeg < 6 oder fehlschlagendem fd-Protokoll Rückfall auf `pipe:0`/Whitelist `pipe`) und begrenzter Ausgabe.

### Ansicht (reines Frontend)
- Zustand je Pane: `viewMode: "details" | "thumbs"`, `thumbSize`. Wechsel ändert nichts an Auswahl, Cursor, Sortierung, Filter.
- Kachelreihenfolge = bestehende Sortierung/Filter der Liste. „..“-Eintrag nur wenn `showParentEntry` an ist.
- **Virtualisiert:** auch Ordner mit 50 000 Dateien müssen flüssig bleiben (siehe `docs/perf-28-large-folders.md`, vorhandene Virtualisierung in `FileList`/`ListBody`). Spaltenanzahl aus der Breite berechnen, nur sichtbare Zeilen rendern.
- Laden: sichtbare Kacheln zuerst, danach nach Reihenfolge; beim Scrollen/Ordnerwechsel/Moduswechsel `thumbnailCancelBatch` des alten Stapels; neuer Stapel je Ordnerwechsel. Ergebnisse als `Blob`-URL, beim Entfernen `revokeObjectURL`.
- Zustände je Kachel: lädt (ruhiger Platzhalter, bei `prefers-reduced-motion` ohne Schimmern), ok, `unreadable` (Symbol + „Can’t be read“), `too_large` (Symbol + „Larger than N MB“), `unsupported`/Video/Textdatei (Symbol + Endung), Ordner (große Ordnerkachel), „..“.
- Fernziel: Kopfhinweis wie im Mockup (Texte unten). „Load for this folder“ → Stapel mit `allowRemote=true`; „Always for this connection …“ öffnet die Einstellungen (Gruppe Thumbnails). `thumbRemote="never"` → kein Hinweis, nur Symbole; `"always"` → lädt mit Grenzen ohne Nachfrage.
- Bedienung: Pfeiltasten in 2D, Home/End, Leertaste markiert + weiter, Umschalt+Pfeil erweitert, Strg+A, Enter/Doppelklick wie in der Liste (öffnen), Kontextmenü und Ziehen (Drag) wie in der Liste, Auswahl-/Cursorfarben wie in der Liste. Kachel ist ein `gridcell` mit Namen als Label.
- Fußzeile: Zähler wie bisher; zusätzlich im Statusbereich „Thumbnails x of y“ während des Ladens.
- Menüs: Schaltfläche in der Pfadzeile jeder Seite (zwischen Pin und Filter), Menü mit Details / Thumbnails, Größe klein/mittel/groß, „Remember for this folder“, „Reload thumbnails“. Eintrag im Kontextmenü des leeren Listenbereichs („Show as Details / Thumbnails“). Befehlspalette: „View: Thumbnails“, „View: Details“, „Thumbnail size: Small/Medium/Large“, „Reload thumbnails“, „Clear thumbnail cache …“.
- Kürzel (Vorschlag): Strg+Umschalt+1 = Details, Strg+Umschalt+2 = Thumbnails, Strg+Umschalt+- kleiner, Strg+Umschalt+= größer. **Vorher gegen die Kürzel-Tabelle und den Terminal prüfen**; bei Kollision Alternative wählen und im Ergebnis nennen.
- Einstellungen: neue Gruppe „Thumbnails“ auf der Seite „File list“ (nach „Contents“) mit den fünf Schlüsseln, Anzeige „In use: N MB“ (aus `thumbnailCacheInfo`) und Knopf „Clear thumbnail cache …“ (mit Bestätigung). Einstellungen erscheinen auch in der Suche und in „Modified“.
- Alle neuen Texte in `src/i18n/en.ts` **und** `de.ts`.

### Texte (EN → DE)
View mode → Ansichtsmodus · Details → Details · Thumbnails → Miniaturen · Thumbnail size → Miniaturgröße · Small/Medium/Large → Klein/Mittel/Groß ·
Remember for this folder → Für diesen Ordner merken · Remember view per folder → Ansicht je Ordner merken · Reload thumbnails → Miniaturen neu laden ·
Clear thumbnail cache … → Miniatur-Cache leeren … · Load for this folder → Für diesen Ordner laden · Always for this connection … → Immer für diese Verbindung … ·
Thumbnails are off on remote locations. → Miniaturen sind an Fernzielen aus. ·
To save bandwidth nothing is downloaded automatically. Load them for this folder only: images up to 5 MB, at most 200 files. →
Um Datenverkehr zu sparen, wird nichts automatisch geladen. Nur für diesen Ordner laden: Bilder bis 5 MB, höchstens 200 Dateien. ·
Can’t be read → Nicht lesbar · Larger than N MB → Größer als N MB · No preview → Keine Vorschau · Largest image to read → Größtes Bild zum Lesen ·
On remote locations → An Fernzielen (Ask for each connection / Never / Always → Je Verbindung fragen / Nie / Immer) · Cache size limit → Obergrenze des Caches ·
In use: N MB → Belegt: N MB.

## Aufteilung
- **Backend-Worker** (Branch `feat/thumbnails-be`): nur Rust – `crates/dualfile-core` (Cache, Erzeugung, Grenzen), `src-tauri` (Befehle, Registrierung, Einstellungen inkl. `settings_window.rs`/`convert.rs`/Migration), Rust-Tests.
- **Frontend-Worker** (Branch `feat/thumbnails-fe`): nur TypeScript/React/CSS – `src/**`: Typen/`api.ts`/`tauri.ts`/`mock.ts`, Ansicht, Einstellungen-Katalog, i18n, Tests. Das `mock.ts`-Backend muss `thumbnailGet` & Co. mit Platzhalterbildern beantworten, damit Browser-Entwurf und Tests laufen.
- Schnittstelle ist der Vertrag oben. Weicht ein Worker davon ab, muss er es im Ergebnis ausdrücklich nennen.

## Abnahme (jeder Worker für seinen Teil)
- Neue Tests grün; `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` bzw. `npm run typecheck`, `npm test` (Vitest), `npm run build`.
- Keine neuen Abhängigkeiten ohne Rückfrage; falls doch nötig, `THIRD-PARTY-LICENSES.md` per `scripts/gen-third-party.py`.
- Nicht pushen, nichts veröffentlichen, kein Forgejo/GitHub; nur lokal committen (Deutsch, Imperativ, wie die bisherigen Commits, Verweis `(#43)`).
- Tests am besten als Nicht-Root; bei auffälligen Zufallsfehlern (Anakin-RAM) melden statt wiederholen.

## Bekannte Einschränkung des SVG-Panic-Schutzes (Paket A4)

`src-tauri/Cargo.toml` setzt im Release-Profil `panic = "abort"`. Deshalb kann
`catch_unwind` in `thumbs/svg.rs` dort keine Panics abfangen: ein Renderer-Panic
beendet den Prozess. Der Schutz greift nur bei Unwinding-Profilen. Vorprüfungen
und Budgets bleiben aktiv, garantieren aber keine Panic-Isolation. Gemäß A4 kein
Umbau des Release-Profils oder der Renderer-Isolation.

Nur echte SVG-Fristüberschreitungen erzeugen Sitzungssperren; Abbruch, normale
Fehler und fertige Worker-Ergebnisse erzeugen keine. Neue Revisionen räumen alte
Sperren am selben Ort auf; bei 8192 Sperren wird die älteste verdrängt. Zusätzlich
höchstens 256 `opacity`-Attribute je Dokument und nur endliche Skalierungsfaktoren.
