# Miniaturen / Thumbnails

## Deutsch

Die Miniaturansicht unterstützt JPG/JPEG, PNG, WebP, GIF, BMP, SVG und TIF/TIFF.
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

SVGZ, HEIC, RAW und Videos behalten ihre Symbolkachel. Dateien in Archiven behalten
vorerst ebenfalls Symbole. Fernziele werden nur mit Erlaubnis geladen: höchstens
5 MiB je Datei und 200 Dateien je Stapel. Die Einstellungen für Dateigröße und Cache
gelten auch für die neuen Formate.

## English

Thumbnail view supports JPG/JPEG, PNG, WebP, GIF, BMP, SVG and TIF/TIFF.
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

SVGZ, HEIC, RAW and video files keep their icon tiles. Files inside archives also
keep icons for now. Remote previews require permission and are limited to 5 MiB
per file and 200 files per batch. File-size and cache settings also apply to the
new formats.
