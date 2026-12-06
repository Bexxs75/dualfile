# Miniaturen / Thumbnails

## Deutsch

Fehlt ffmpeg, zeigt „Video-Vorschau“ in den Einstellungen einen Installationshinweis (Paketverwaltung oder ffmpeg.org, danach zum PATH hinzufügen und Dualfile neu starten); Video-Kacheln behalten ohne Fehlermeldung ihr Symbol.

Die Miniaturansicht unterstützt JPG/JPEG, PNG, WebP, GIF, BMP, SVG und TIF/TIFF sowie RAW-Dateien (siehe unten).
TIFF zeigt die erste Seite; 16-Bit-, CMYK- und RGB-Float-Bilder werden für die Vorschau
konvertiert. Beschädigte oder übergroße Bilder zeigen „Nicht lesbar“.

SVG wird als Vektorgrafik auf 320 Pixel längste Kante gerastert, auch bei kleinen
Vorlagen. Nur einfache Pfade, Formen und Gruppen mit freigegebenen Geometrie- und
Präsentationsattributen sind erlaubt; Text wird nicht gezeichnet. Fremde Namensräume,
`&`, `@`, CSS-Escapes, `<style>`, Inline-`style`, `class`, unbekannte Attribute,
Ressourcenverweise, Verläufe, `<use>`, Filter, Masken, Clipping und Marker sind verboten.
Inkscape-/Illustrator-Dateien (etwa mit `style=` oder `xmlns:xlink`) erhalten deshalb häufig nur das Symbol mit „Nicht lesbar“.
Grenzen: 256 KiB Dokument, 2048 XML-Knoten, Tiefe 32, 32 KiB Attributwerte,
4 KiB Pfad-/Punktdaten insgesamt, Zahlenbeträge höchstens 16384, höchstens acht
Transformationsebenen und acht Transformationsfunktionen pro Attribut, höchstens
256 `opacity`-Attribute je Dokument; der Skalierungsfaktor muss endlich sein. Dash-Listen:
maximal 256 Bytes/32 Zahlen, keine Nullsegmente, höchstens 4096 geschätzte
Dash-Schritte insgesamt (Pfadlänge geteilt durch kleinstes Dash-Segment).

SVG-Aufträge haben auch lokal eine Frist von 30 Sekunden. Verspätete Ergebnisse
werden verworfen; ein Renderer kann bis zu seiner Rückkehr weiterarbeiten.
Höchstens vier SVG-Worker laufen unabhängig von den 16 Fernziel-Workern für andere
Formate. Nur echte Fristüberschreitungen sperren die Revision in der Sitzung, auch
nach Cache-Leeren. Abgebrochene, fertige oder normal fehlgeschlagene Versuche dürfen
erneut starten. Eine neue Revision entfernt die alte Sperre desselben Ortes. Ohne
Änderungszeit gilt die Sperre konservativ für Ort und Dateigröße. Höchstens 8192
Sperren werden gemerkt; bei voller Liste wird die älteste verdrängt.

SVGZ, HEIC/HEIF und Videos behalten ihre Symbolkachel. Dateien in Archiven behalten
vorerst ebenfalls Symbole. Fernziele werden nur mit Erlaubnis geladen: höchstens
5 MiB je Datei und 200 Dateien je Stapel. Die Einstellungen für Dateigröße und Cache
gelten auch für die neuen Formate.

RAW: Bei Kamera-Dateien in CR2, CR3, NEF, ARW, DNG, ORF, RW2, RAF und PEF verwendet sie nur eine eingebettete JPEG-Vorschau und beachtet die EXIF-Orientierung. Sie wählt aus den unterstützten Container-Strukturen die nach Pixelzahl kleinste Vorschau mit mindestens 320 Pixeln an der kürzeren Seite, andernfalls die größte; RAW-Sensordaten werden niemals entwickelt. Ohne lesbare, unterstützte JPEG-Vorschau erscheint **Nicht lesbar**. Kameraspezifische Strukturen können abweichen; eine unterstützte Endung garantiert daher keine Vorschau.

Die gespeicherte Vorschau hat eine längste Kante von 320 Pixeln. **Größtes Bild zum Lesen** begrenzt die gesamte Quelldatei. An Fernzielen werden Vorschauen nur mit Erlaubnis geladen, höchstens 5 MB je Datei und 200 Dateien je Stapel. Das gilt auch für RAW-Dateien. Defekte optionale RAW-Strukturen und übermäßige Verschachtelung verwerfen nur den betroffenen Zweig; gültige Vorschauen bleiben verfügbar. Abbruch und das gemeinsame Metadaten-Leselimit beenden die Verarbeitung. Bilder über den Pixel- oder Speichergrenzen werden abgewiesen.

HEIC-Unterstützung ist weiterhin offen; ein HEVC-Dekoder wird nicht mitgeliefert.

Im Ansichtsmenü eines Fensters von Details auf Miniaturen wechseln. Bilder (siehe oben) können auch als Einträge in ZIP, TAR, TAR.GZ/TGZ, TAR.BZ2, TAR.XZ, 7Z und RAR, soweit die Archivansicht sie unterstützt. RAR braucht weiterhin seinen vorhandenen Archivhelfer. Unsichere Einträge und Verknüpfungen werden nie verfolgt. Plugin-Archive erhalten keine Vorschau, weil deren Extraktionsschnittstelle die nötigen Grenzen nicht durchsetzen kann.

Pro Lesen werden höchstens 64 MiB sowie die eingestellte maximale Dateigröße entpackt. Bei komprimierten TAR- und Solid-Archiven zählen auch vor dem Eintrag übersprungene Daten. Bekannte Einschränkung: Versatz plus Eintragsgröße müssen in `thumbMaxFileMb` (und die harte Entpackgrenze von 64 MiB) passen, auf Netzwerk-Mounts in 5 MiB. Auch kleine späte Einträge in TAR.GZ oder Solid-7Z können deshalb ohne Vorschau bleiben. Änderungen am Archiv machen zwischengespeicherte Vorschauen ungültig. Archive auf Netzwerk-Mounts unterliegen der normalen Erlaubnisabfrage, 5 MiB und höchstens 200 Dateien je Stapel. Server-Archive (SFTP/WebDAV) unterstützt die Archivansicht weiterhin nicht.

Lokale MP4-, MKV-, MOV-, AVI-, WebM- und M4V-Dateien zeigen optional ein Standbild bei einer Sekunde, wenn **ffmpeg im PATH installiert ist**. Es wird nichts mitgeliefert oder automatisch installiert. Videos auf Fernzielen, Netzwerk-Mounts und in Archiven bleiben Symbolkacheln. Fehlt ffmpeg, erscheinen keine Fehlermeldungen je Datei; ein einzelner Hinweis in den Miniatur-Einstellungen erklärt die Voraussetzung. Im Flatpak muss ffmpeg im Sandbox-PATH vorhanden sein; eine Installation auf dem Host allein genügt nicht.

Die Video-Dekodierung endet nach höchstens zehn Sekunden; Vorschauen sind höchstens 320 Pixel groß. Die Bildgrößengrenze gilt nicht für lokale Videos. Ab ffmpeg 6 wird ein seekbarer geöffneter Deskriptor verwendet. Ältere Versionen oder Builds mit fehlschlagendem fd-Protokoll nutzen eine nicht seekbare Pipe als Rückfall; MP4/MOV mit Index am Ende können dann ohne Vorschau bleiben. Externe Ressourcen bleiben gesperrt. Defekte Dateien zeigen „Nicht lesbar“. SVGZ, HEIC/HEIF und andere nicht unterstützte Formate behalten ihre Symbole.

## English

If ffmpeg is missing, “Video previews” in Settings shows installation guidance (system package manager or ffmpeg.org, then add it to PATH and restart Dualfile); video tiles keep their icons without an error message.

Thumbnail view supports JPG/JPEG, PNG, WebP, GIF, BMP, SVG and TIF/TIFF, plus RAW files (see below).
TIFF previews show the first page; 16-bit, CMYK and RGB float images are converted
for display. Damaged or oversized images show “Can’t be read”.

SVG is rasterized to a longest edge of 320 pixels, including small originals.
Only simple paths, shapes and groups with explicitly allowed geometry and presentation
attributes are supported; text is omitted. Foreign namespaces, `&`, `@`, CSS escapes,
`<style>`, inline `style`, `class`, unknown attributes, resource references, gradients,
`<use>`, filters, masks, clipping and markers are rejected. Inkscape/Illustrator files
(for example with `style=` or `xmlns:xlink`) therefore often show only an icon with “Can’t be read”. Limits: 256 KiB per document,
2048 XML nodes, depth 32, 32 KiB of attribute values, 4 KiB of path/point data in total,
numeric magnitudes at most 16384, eight transform levels and eight transform functions
per attribute, at most 256 `opacity` attributes per document; the scale factor must
be finite. Dash lists: at most 256 bytes/32 numbers, no zero segments, and at most
4096 estimated dash steps in total (path length divided by the smallest dash segment).

SVG requests have a 30-second deadline even locally. Late results are discarded;
an active renderer may continue until it returns. At most four SVG workers run
independently of the 16 remote workers for other formats. Only actual deadline
expiry blocks a revision during the session, even after clearing the cache.
Cancelled, completed or normally failed attempts may be retried. A new revision
removes the old block for that location. Without a modification time the block
conservatively covers location and file size. At most 8192 blocks are remembered;
the oldest is evicted when the list is full.

SVGZ, HEIC/HEIF and video files keep their icon tiles. Files inside archives also
keep icons for now. Remote previews require permission and are limited to 5 MiB
per file and 200 files per batch. File-size and cache settings also apply to the
new formats.

RAW: for CR2, CR3, NEF, ARW, DNG, ORF, RW2, RAF and PEF camera files it uses only an embedded JPEG preview and respects EXIF orientation. It chooses the smallest preview by pixel count with at least 320 pixels on its shorter side in the supported container structures, or the largest if none qualifies; it never develops RAW sensor data. A file without a readable supported JPEG preview shows **Can’t be read**. Camera-specific layouts can differ, so a supported extension does not guarantee a preview.

The cached preview has a longest edge of 320 pixels. The **Largest image to read** setting applies to the whole source file. On remote locations, previews require permission and are limited to 5 MB per file and 200 files per batch. These rules also apply to RAW files. Malformed optional RAW structures and excessive nesting discard only the affected branch; valid previews remain available. Cancellation and the shared metadata read limit stop parsing. Images beyond the decoder's pixel or memory limits are rejected.

HEIC support is still open; no HEVC decoder is bundled.

Switch a pane from Details to Thumbnails in the view menu. Images (see above) can also be entries in ZIP, TAR, TAR.GZ/TGZ, TAR.BZ2, TAR.XZ, 7Z and RAR archives supported by the archive view. RAR still needs its existing archive helper. Unsafe entries and links are never followed. Plugin archives do not provide previews because their extraction API cannot enforce the required limits.

Extraction is limited to 64 MiB and the configured maximum source size; compressed TAR and solid archives also count data skipped before the selected entry. Known limitation: offset plus entry size must fit within `thumbMaxFileMb` (and the 64 MiB extraction ceiling), or 5 MiB on network mounts. Even a small late entry in TAR.GZ or solid 7Z can therefore have no preview. Archive changes invalidate cached previews. Archive files on network mounts follow the normal permission prompt, 5 MiB limit and 200-file batch limit. Server archives (SFTP/WebDAV) remain unsupported by the archive view.

Local MP4, MKV, MOV, AVI, WebM and M4V files can show a frame at one second when **ffmpeg is installed in your PATH**. Nothing is bundled or installed automatically. Video previews never access remote locations, network mounts or archive entries. If ffmpeg is absent, files keep their icons without per-file error messages; the thumbnail settings contain one explanatory hint. In Flatpak, ffmpeg must be available inside the sandbox PATH; a host installation alone does not enable it.

Video decoding stops after ten seconds, and previews are at most 320 pixels. The image file-size setting does not limit local videos. Input uses a seekable open descriptor with ffmpeg 6 or newer. Older versions, or builds where the fd protocol fails, use a non-seekable pipe fallback; MP4/MOV with a trailing index may then have no preview. External resources remain blocked. Damaged files show “Can’t be read”. SVGZ, HEIC/HEIF and other unsupported formats retain their symbols.
