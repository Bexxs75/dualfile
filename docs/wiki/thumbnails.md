# Miniaturen / Thumbnails

## Deutsch

Die Miniaturansicht unterstützt JPG/JPEG, PNG, WebP, GIF, BMP, SVG und TIF/TIFF sowie RAW-Dateien (siehe unten).
TIFF zeigt die erste Seite; 16-Bit-, CMYK- und RGB-Float-Bilder werden für die Vorschau
konvertiert. Beschädigte oder übergroße Bilder zeigen „Nicht lesbar“.

SVG wird als Vektorgrafik auf 320 Pixel längste Kante gerastert, auch bei kleinen
Vorlagen. Nur einfache Pfade, Formen und Gruppen mit freigegebenen Geometrie- und
Präsentationsattributen sind erlaubt; Text wird nicht gezeichnet. Fremde Namensräume,
`&`, `@`, CSS-Escapes, `<style>`, Inline-`style`, `class`, unbekannte Attribute,
Ressourcenverweise, Verläufe, `<use>`, Filter, Masken, Clipping und Marker sind verboten.
Inkscape-/Illustrator-Dateien erhalten deshalb häufig nur das Symbol mit „Nicht lesbar“.
Grenzen: 256 KiB Dokument, 2048 XML-Knoten, Tiefe 32, 32 KiB Attributwerte,
4 KiB Pfad-/Punktdaten insgesamt, Zahlenbeträge höchstens 16384, höchstens acht
Transformationsebenen und acht Transformationsfunktionen pro Attribut. Dash-Listen:
maximal 256 Bytes/32 Zahlen, keine Nullsegmente, höchstens 4096 geschätzte
Dash-Schritte insgesamt (Pfadlänge geteilt durch kleinstes Dash-Segment).

SVG-Aufträge haben auch lokal eine Frist von 30 Sekunden. Verspätete Ergebnisse
werden verworfen; ein Renderer kann bis zu seiner Rückkehr weiterarbeiten.
Höchstens vier SVG-Worker laufen unabhängig von den 16 Fernziel-Workern für andere
Formate. Fehlgeschlagene oder abgebrochene Render-Versuche werden für diese Revision
in der Sitzung gesperrt, auch nach Cache-Leeren. Eine geänderte Revision darf erneut
versucht werden. Ohne Änderungszeit gilt die Sperre konservativ für Ort und Dateigröße.
Bei 8192 gemerkten Versuchen werden weitere neue SVG-Revisionen in der Sitzung abgewiesen.

SVGZ, HEIC/HEIF und Videos behalten ihre Symbolkachel. Dateien in Archiven behalten
vorerst ebenfalls Symbole. Fernziele werden nur mit Erlaubnis geladen: höchstens
5 MiB je Datei und 200 Dateien je Stapel. Die Einstellungen für Dateigröße und Cache
gelten auch für die neuen Formate.

RAW: Bei Kamera-Dateien in CR2, CR3, NEF, ARW, DNG, ORF, RW2, RAF und PEF verwendet sie nur eine eingebettete JPEG-Vorschau und beachtet die EXIF-Orientierung. Sie wählt aus den unterstützten Container-Strukturen die nach Pixelzahl kleinste Vorschau mit mindestens 320 Pixeln an der kürzeren Seite, andernfalls die größte; RAW-Sensordaten werden niemals entwickelt. Ohne lesbare, unterstützte JPEG-Vorschau erscheint **Nicht lesbar**. Kameraspezifische Strukturen können abweichen; eine unterstützte Endung garantiert daher keine Vorschau.

Die gespeicherte Vorschau hat eine längste Kante von 320 Pixeln. **Größtes Bild zum Lesen** begrenzt die gesamte Quelldatei. An Fernzielen werden Vorschauen nur mit Erlaubnis geladen, höchstens 5 MB je Datei und 200 Dateien je Stapel. Das gilt auch für RAW-Dateien. Defekte optionale RAW-Strukturen und übermäßige Verschachtelung verwerfen nur den betroffenen Zweig; gültige Vorschauen bleiben verfügbar. Abbruch und das gemeinsame Metadaten-Leselimit beenden die Verarbeitung. Bilder über den Pixel- oder Speichergrenzen werden abgewiesen.

HEIC-Unterstützung ist weiterhin offen; ein HEVC-Dekoder wird nicht mitgeliefert.

## English

Thumbnail view supports JPG/JPEG, PNG, WebP, GIF, BMP, SVG and TIF/TIFF, plus RAW files (see below).
TIFF previews show the first page; 16-bit, CMYK and RGB float images are converted
for display. Damaged or oversized images show “Can’t be read”.

SVG is rasterized to a longest edge of 320 pixels, including small originals.
Only simple paths, shapes and groups with explicitly allowed geometry and presentation
attributes are supported; text is omitted. Foreign namespaces, `&`, `@`, CSS escapes,
`<style>`, inline `style`, `class`, unknown attributes, resource references, gradients,
`<use>`, filters, masks, clipping and markers are rejected. Inkscape/Illustrator files
therefore often show only an icon with “Can’t be read”. Limits: 256 KiB per document,
2048 XML nodes, depth 32, 32 KiB of attribute values, 4 KiB of path/point data in total,
numeric magnitudes at most 16384, eight transform levels and eight transform functions
per attribute. Dash lists: at most 256 bytes/32 numbers, no zero segments, and at most
4096 estimated dash steps in total (path length divided by the smallest dash segment).

SVG requests have a 30-second deadline even locally. Late results are discarded;
an active renderer may continue until it returns. At most four SVG workers run
independently of the 16 remote workers for other formats. Failed or cancelled render
attempts are blocked for that revision during the session, even after clearing the
cache. Changed revisions may be retried. Without a modification time the block
conservatively covers location and file size. Once 8192 attempts are remembered,
further new SVG revisions are rejected for the session.

SVGZ, HEIC/HEIF and video files keep their icon tiles. Files inside archives also
keep icons for now. Remote previews require permission and are limited to 5 MiB
per file and 200 files per batch. File-size and cache settings also apply to the
new formats.

RAW: for CR2, CR3, NEF, ARW, DNG, ORF, RW2, RAF and PEF camera files it uses only an embedded JPEG preview and respects EXIF orientation. It chooses the smallest preview by pixel count with at least 320 pixels on its shorter side in the supported container structures, or the largest if none qualifies; it never develops RAW sensor data. A file without a readable supported JPEG preview shows **Can’t be read**. Camera-specific layouts can differ, so a supported extension does not guarantee a preview.

The cached preview has a longest edge of 320 pixels. The **Largest image to read** setting applies to the whole source file. On remote locations, previews require permission and are limited to 5 MB per file and 200 files per batch. These rules also apply to RAW files. Malformed optional RAW structures and excessive nesting discard only the affected branch; valid previews remain available. Cancellation and the shared metadata read limit stop parsing. Images beyond the decoder's pixel or memory limits are rejected.

HEIC support is still open; no HEVC decoder is bundled.
