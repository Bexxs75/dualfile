# Thumbnails / Miniaturen

## English

The thumbnail view previews JPG/JPEG, PNG, WebP, GIF and BMP. For CR2, CR3, NEF, ARW, DNG, ORF, RW2, RAF and PEF camera files it uses only an embedded JPEG preview and respects EXIF orientation. It chooses the smallest preview by pixel count with at least 320 pixels on its shorter side in the supported container structures, or the largest if none qualifies; it never develops RAW sensor data. A file without a readable supported JPEG preview shows **Can’t be read**. Camera-specific layouts can differ, so a supported extension does not guarantee a preview.

HEIC/HEIF, SVG, TIFF and videos retain symbol tiles. HEIC support is still open; no HEVC decoder is bundled. Files inside archives also retain symbols.

The cached preview has a longest edge of 320 pixels. The **Largest image to read** setting applies to the whole source file. On remote locations, previews require permission and are limited to 5 MB per file and 200 files per batch. These rules also apply to RAW files. Malformed optional RAW structures and excessive nesting discard only the affected branch; valid previews remain available. Cancellation and the shared metadata read limit stop parsing. Images beyond the decoder's pixel or memory limits are rejected.

## Deutsch

Die Miniaturansicht zeigt JPG/JPEG, PNG, WebP, GIF und BMP. Bei Kamera-Dateien in CR2, CR3, NEF, ARW, DNG, ORF, RW2, RAF und PEF verwendet sie nur eine eingebettete JPEG-Vorschau und beachtet die EXIF-Orientierung. Sie wählt aus den unterstützten Container-Strukturen die nach Pixelzahl kleinste Vorschau mit mindestens 320 Pixeln an der kürzeren Seite, andernfalls die größte; RAW-Sensordaten werden niemals entwickelt. Ohne lesbare, unterstützte JPEG-Vorschau erscheint **Nicht lesbar**. Kameraspezifische Strukturen können abweichen; eine unterstützte Endung garantiert daher keine Vorschau.

HEIC/HEIF, SVG, TIFF und Videos behalten ihre Symbolkachel. HEIC-Unterstützung ist weiterhin offen; ein HEVC-Dekoder wird nicht mitgeliefert. Dateien innerhalb von Archiven behalten ebenfalls Symbole.

Die gespeicherte Vorschau hat eine längste Kante von 320 Pixeln. **Größtes Bild zum Lesen** begrenzt die gesamte Quelldatei. An Fernzielen werden Vorschauen nur mit Erlaubnis geladen, höchstens 5 MB je Datei und 200 Dateien je Stapel. Das gilt auch für RAW-Dateien. Defekte optionale RAW-Strukturen und übermäßige Verschachtelung verwerfen nur den betroffenen Zweig; gültige Vorschauen bleiben verfügbar. Abbruch und das gemeinsame Metadaten-Leselimit beenden die Verarbeitung. Bilder über den Pixel- oder Speichergrenzen werden abgewiesen.
