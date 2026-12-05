# Thumbnails / Miniaturen

## English

Switch a pane from Details to Thumbnails in the view menu. Supported images: JPEG, PNG, WebP, GIF and BMP, including entries in ZIP, TAR, TAR.GZ/TGZ, TAR.BZ2, TAR.XZ, 7Z and RAR archives supported by the archive view. RAR still needs its existing archive helper. Unsafe entries and links are never followed. Plugin archives do not provide previews because their extraction API cannot enforce the required limits.

Extraction is limited to 64 MiB and the configured maximum source size; compressed TAR and solid archives also count data skipped before the selected entry. A very late entry may therefore have no preview. Archive changes invalidate cached previews. Archive files on network mounts follow the normal permission prompt, 5 MiB limit and 200-file batch limit. Server archives (SFTP/WebDAV) remain unsupported by the archive view.

Local MP4, MKV, MOV, AVI, WebM and M4V files can show a frame at one second when **ffmpeg is installed in your PATH**. Nothing is bundled or installed automatically. Video previews never access remote locations, network mounts or archive entries. If ffmpeg is absent, files keep their icons without per-file error messages; the thumbnail settings contain one explanatory hint. In Flatpak, ffmpeg must be available inside the sandbox PATH; a host installation alone does not enable it.

Video decoding stops after ten seconds, and previews are at most 320 pixels. Input is restricted to the opened file descriptor, so videos that require seeking or external resources may not yield a preview. Damaged files show “Can’t be read”. SVG, HEIC, RAW, TIFF and other unsupported formats retain their symbols.

## Deutsch

Im Ansichtsmenü eines Fensters von Details auf Miniaturen wechseln. Unterstützte Bilder: JPEG, PNG, WebP, GIF und BMP, auch als Einträge in ZIP, TAR, TAR.GZ/TGZ, TAR.BZ2, TAR.XZ, 7Z und RAR, soweit die Archivansicht sie unterstützt. RAR braucht weiterhin seinen vorhandenen Archivhelfer. Unsichere Einträge und Verknüpfungen werden nie verfolgt. Plugin-Archive erhalten keine Vorschau, weil deren Extraktionsschnittstelle die nötigen Grenzen nicht durchsetzen kann.

Pro Lesen werden höchstens 64 MiB sowie die eingestellte maximale Dateigröße entpackt. Bei komprimierten TAR- und Solid-Archiven zählen auch vor dem Eintrag übersprungene Daten. Spät liegende Einträge können deshalb ohne Vorschau bleiben. Änderungen am Archiv machen zwischengespeicherte Vorschauen ungültig. Archive auf Netzwerk-Mounts unterliegen der normalen Erlaubnisabfrage, 5 MiB und höchstens 200 Dateien je Stapel. Server-Archive (SFTP/WebDAV) unterstützt die Archivansicht weiterhin nicht.

Lokale MP4-, MKV-, MOV-, AVI-, WebM- und M4V-Dateien zeigen optional ein Standbild bei einer Sekunde, wenn **ffmpeg im PATH installiert ist**. Es wird nichts mitgeliefert oder automatisch installiert. Videos auf Fernzielen, Netzwerk-Mounts und in Archiven bleiben Symbolkacheln. Fehlt ffmpeg, erscheinen keine Fehlermeldungen je Datei; ein einzelner Hinweis in den Miniatur-Einstellungen erklärt die Voraussetzung. Im Flatpak muss ffmpeg im Sandbox-PATH vorhanden sein; eine Installation auf dem Host allein genügt nicht.

Die Video-Dekodierung endet nach höchstens zehn Sekunden; Vorschauen sind höchstens 320 Pixel groß. Die Eingabe ist auf den geöffneten Dateideskriptor beschränkt. Videos, die wahlfreien Zugriff oder externe Ressourcen brauchen, können ohne Vorschau bleiben. Defekte Dateien zeigen „Nicht lesbar“. SVG, HEIC, RAW, TIFF und andere nicht unterstützte Formate behalten ihre Symbole.
