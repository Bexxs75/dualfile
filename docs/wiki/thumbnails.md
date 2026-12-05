# Miniaturen / Thumbnails

## Deutsch

Die Miniaturansicht unterstützt JPG/JPEG, PNG, WebP, GIF, BMP, SVG und TIF/TIFF.
TIFF zeigt die erste Seite; 16-Bit-, CMYK- und RGB-Float-Bilder werden für die Vorschau
konvertiert. Beschädigte oder übergroße Bilder zeigen „Nicht lesbar“.

SVG wird als Vektorgrafik mit höchstens 320 Pixeln Kantenlänge gerastert. Text wird
nicht gezeichnet. Ressourcenverweise (auch eingebettete Bilder und lokale Verweise),
Skripte, CSS-Stylesheets, Filter, Muster, Masken und wiederverwendete Elemente werden
abgewiesen. Einfache Pfade und Formen mit direkten Farben und Inline-Stilen werden
unterstützt. Sicherheitsgrenzen: 256 KiB Dokument, 2048 XML-Knoten, Tiefe 32,
32 KiB Attributwerte insgesamt und Zahlenbeträge höchstens 16384. Entities und
CSS-Escapes sind nicht erlaubt. Solche Einschränkungen zeigen „Nicht lesbar“.
SVG-Aufträge haben auch lokal eine Frist von 30 Sekunden; verspätete Ergebnisse
werden verworfen. Ein laufender Renderer kann bis zu seiner Rückkehr weiterarbeiten.

SVGZ, HEIC, RAW und Videos behalten ihre Symbolkachel. Dateien in Archiven behalten
vorerst ebenfalls Symbole. Fernziele werden nur mit Erlaubnis geladen: höchstens
5 MiB je Datei und 200 Dateien je Stapel. Die Einstellungen für Dateigröße und Cache
gelten auch für die neuen Formate.

## English

Thumbnail view supports JPG/JPEG, PNG, WebP, GIF, BMP, SVG and TIF/TIFF.
TIFF previews show the first page; 16-bit, CMYK and RGB float images are converted
for display. Damaged or oversized images show “Can’t be read”.

SVG is rasterized to a maximum edge of 320 pixels. Text is omitted. Resource
references (including embedded images and local references), scripts, CSS style
sheets, filters, patterns, masks and reused elements are rejected. Simple paths
and shapes with direct colors and inline styles are supported. Safety limits:
256 KiB per document, 2048 XML nodes, depth 32, 32 KiB of attribute values in total,
and numeric magnitudes at most 16384. Entities and CSS escapes are rejected.
Documents exceeding this subset show “Can’t be read”. SVG requests have a
30-second deadline even locally; late results are discarded. An active renderer
may continue until it returns.

SVGZ, HEIC, RAW and video files keep their icon tiles. Files inside archives also
keep icons for now. Remote previews require permission and are limited to 5 MiB
per file and 200 files per batch. File-size and cache settings also apply to the
new formats.
