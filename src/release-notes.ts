import config from "../src-tauri/tauri.conf.json";

export const currentVersion = config.version;
export interface ReleaseText { new: readonly string[]; improved: readonly string[]; fixed: readonly string[] }
export interface ReleaseNote { date: string; de: ReleaseText; en: ReleaseText }
export const releaseNotes: Record<string, ReleaseNote> = {
  "0.12.2": {
    date: "2027-01-01",
    de: {
      new: [
        "Im Kopier- und Verschiebeplan kannst du eine vorhandene Datei überschreiben: in ihrer Zeile „Überschreiben“ wählen. Ohne diese Wahl wird nichts ersetzt.",
      ],
      improved: [
        "Der Verbindungsdialog ist aufgeräumt: eine Zeile je Verbindung, die Knöpfe untereinander ausgerichtet, die Importe unter der Liste.",
      ],
      fixed: [],
    },
    en: {
      new: [
        "The copy and move plan can overwrite an existing file: choose \"Overwrite\" in its row. Nothing is replaced unless you choose it.",
      ],
      improved: [
        "The connections dialog is tidier: one row per connection, buttons aligned, imports below the list.",
      ],
      fixed: [],
    },
  },
  "0.12.1": {
    date: "2027-01-01",
    de: {
      new: [],
      improved: [
        "Das Protokoll nennt jetzt die genaue Ursache, wenn eine Datei nicht kopiert werden konnte, auch beim Überspringen.",
      ],
      fixed: [
        "Smartphones: Vorhandene Dateien lassen sich überschreiben. Dafür muss „Plan vor Kopieren und Verschieben“ auf „Nie“ stehen, der Plan-Dialog bietet kein Überschreiben an.",
        "Smartphones: F8 fragt jetzt, ob endgültig gelöscht werden soll, statt mit „nicht gefunden“ abzubrechen.",
      ],
    },
    en: {
      new: [],
      improved: [
        "The log now names the exact cause when a file could not be copied, also when you skip it.",
      ],
      fixed: [
        "Smartphones: existing files can be overwritten. This needs \"Plan before copying and moving\" set to \"Never\"; the plan dialog offers no overwrite.",
        "Smartphones: F8 now asks whether to delete permanently instead of failing with \"not found\".",
      ],
    },
  },
  "0.12.0": {
    date: "2027-01-01",
    de: {
      new: [
        "Per USB angeschlossene Smartphones stehen jetzt in der Seitenleiste unter „Geräte“. Ein Klick öffnet sie, das Kontextmenü hängt sie aus. Dafür werden die Pakete gvfs und gvfs-mtp gebraucht.",
        "KDE: Hält KDE das Telefon belegt, kann Dualfile es auf Knopfdruck freigeben und öffnen.",
      ],
      improved: [],
      fixed: [],
    },
    en: {
      new: [
        "Smartphones connected by USB now show up under Devices in the sidebar. Click to open one, use the context menu to unmount it. This needs the gvfs and gvfs-mtp packages.",
        "KDE: if KDE is holding the phone, Dualfile can free and open it at the press of a button.",
      ],
      improved: [],
      fixed: [],
    },
  },
  "0.11.4": {
    date: "2026-12-31",
    de: {
      new: [],
      improved: [],
      fixed: [
        "Der Dialog „Plan prüfen“ hat wieder Abstand zum Fensterrand und lässt sich in kleinen Fenstern scrollen.",
        "Der Rückgängig-Hinweis verdeckt nicht mehr die Knöpfe von „Plan prüfen“.",
        "„Plan prüfen“ zeigt Server- und Archivpfade jetzt in lesbarer Form, und die erste Spaltenüberschrift ist lesbar.",
      ],
    },
    en: {
      new: [],
      improved: [],
      fixed: [
        "The plan review dialog has space around its content again and scrolls in small windows.",
        "The undo notice no longer covers the buttons of the plan review dialog.",
        "The plan review dialog now shows server and archive paths in readable form, and the first column heading is readable.",
      ],
    },
  },
  "0.11.3": {
    date: "2026-12-31",
    de: {
      new: [],
      improved: ["Viele Bibliotheken aktualisiert, unter anderem für FTP-, SFTP-, SMB-, NFS- und WebDAV-Verbindungen, 7z-Archive und SVG-Vorschaubilder."],
      fixed: [
        "Beim Ziehen in Browser, Mail- oder Office-Programme wird kein Link auf eine interne Platzhalteradresse mehr mitgegeben.",
        "XFCE: Dateien nach Thunar ziehen kopiert sie jetzt, statt sie zu verschieben. Zum Verschieben Umschalt schon vor dem Ziehen halten.",
        "Ein Ordner öffnet sich nicht mehr von selbst, nachdem du Dateien aus dem Dualfile-Fenster herausgezogen hast.",
      ],
    },
    en: {
      new: [],
      improved: ["Updated many libraries, among them those for FTP, SFTP, SMB, NFS and WebDAV connections, 7z archives and SVG thumbnails."],
      fixed: [
        "Dragging into browsers, mail or office programs no longer offers a link to an internal placeholder address.",
        "XFCE: dragging files into Thunar now copies them instead of moving them. To move, hold Shift before you start dragging.",
        "A folder no longer opens by itself after you drag files out of the Dualfile window.",
      ],
    },
  },
  "0.11.2": {
    date: "2026-12-30",
    de: {
      new: [],
      improved: [],
      fixed: [
        "Programme in einer Sandbox (Flatpak, Snap) können aus Dualfile gezogene Dateien jetzt lesen, auch ohne Zugriff auf den Ordner.",
        "Mehrere Dateien nach Caja oder Nemo ziehen kopiert jetzt alle. Vorher kam in Caja nur die erste an, und Nemo legte eine Verknüpfung an.",
      ],
    },
    en: {
      new: [],
      improved: [],
      fixed: [
        "Sandboxed programs (Flatpak, Snap) can now read files dragged out of Dualfile, even without access to the folder.",
        "Dragging several files to Caja or Nemo now copies all of them. Before, Caja received only the first and Nemo created a link.",
      ],
    },
  },
  "0.11.1": {
    date: "2026-12-30",
    de: {
      new: [],
      improved: [
        "Bibliotheken mit veröffentlichten Sicherheitshinweisen sind aktualisiert, unter anderem für WebDAV und SSH.",
      ],
      fixed: [
        "Shift vor dem Ziehen gedrückt halten verschiebt jetzt. Vorher startete kein Zug.",
        "Ein gesperrter Schlüsselbund hält den Start nicht mehr auf. Gefragt wird erst beim Verbinden.",
        "Dualfile warnt, wenn ein Passwort trotz „Speichern“ nur für diese Sitzung behalten werden kann.",
        "Aus anderen Programmen gezogene Dateien zeigen ihre Größe, und die Leertaste misst einen angeklickten Ordner.",
        "Die Zwischenablage für Dateien verhält sich nach Fehlern richtig, und der Ablagerahmen bleibt nicht mehr stehen.",
      ],
    },
    en: {
      new: [],
      improved: [
        "Libraries with published security advisories are updated, including parts used for WebDAV and SSH.",
      ],
      fixed: [
        "Holding Shift before you start dragging now moves. Before, no drag started.",
        "A locked keychain no longer holds up the start. You are only asked when you connect.",
        "Dualfile warns you when a password you asked to save can only be kept for the current session.",
        "Files dragged in from other apps show their size, and Space measures a folder you clicked.",
        "The file clipboard behaves correctly after errors, and the drop frame no longer stays behind.",
      ],
    },
  },
  "0.11.0": {
    date: "2026-12-29",
    de: {
      new: [
        "Dateien innerhalb von Dualfile mit Strg+C, Strg+X und Strg+V oder über das Kontextmenü kopieren, ausschneiden und einfügen.",
        "Lokale Suchtreffer lassen sich umbenennen, verschieben, in den Papierkorb legen, endgültig löschen und in andere Programme ziehen. Dualfile erkennt ausgetauschte Dateien und markiert geänderte Treffer.",
      ],
      improved: [],
      fixed: [
        "Unter Wayland blieb jedes zweite Ziehen innerhalb von Dualfile wirkungslos.",
        "In Suchtreffern markiert die rechte Maustaste jetzt, wenn das so eingestellt ist.",
        "Die Ordnergröße (Leertaste) überspringt eingehängte Laufwerke darunter und zeigt dann einen Mindestwert, sodass ein nicht erreichbares Netzlaufwerk die Messung nicht mehr blockiert.",
        "Eine gemessene Ordnergröße wird entfernt, wenn Dualfile selbst etwas tief darin ändert.",
      ],
    },
    en: {
      new: [
        "Copy, cut and paste files within Dualfile using Ctrl+C, Ctrl+X and Ctrl+V or the context menu.",
        "Local search results can be renamed, moved, trashed, permanently deleted and dragged to other applications. Dualfile detects replaced files and marks changed results.",
      ],
      improved: [],
      fixed: [
        "On Wayland, every second drag and drop inside Dualfile had no effect.",
        "In search results, the right mouse button now selects files if you set it to do so.",
        "Folder size (Space) skips drives mounted below the folder and then shows a lower bound, so an unreachable share no longer blocks the measurement.",
        "A measured folder size is cleared when Dualfile itself changes something deep inside.",
      ],
    },
  },
  "0.10.2": {
    date: "2026-12-29",
    de: {
      new: [],
      improved: [
        "Beim ersten Start nimmt Dualfile das helle Design „Weiß“, wenn dein System nicht auf dunkel steht. Ein bereits genutztes Design bleibt.",
        "Das AppImage enthält Update-Informationen, damit AppImageUpdate und ähnliche Werkzeuge es aktualisieren können.",
      ],
      fixed: [],
    },
    en: {
      new: [],
      improved: [
        "On the first start, Dualfile uses the light theme \"White\" if your system is not set to dark. A theme you already use stays as it is.",
        "The AppImage contains update information, so AppImageUpdate and similar tools can update it.",
      ],
      fixed: [],
    },
  },
  "0.10.1": {
    date: "2026-12-29",
    de: {
      new: [],
      improved: [
        "Dauert das Verschieben in den Papierkorb länger, erscheint es in der Auftragsliste und lässt sich abbrechen. Bereits verschobene Einträge bleiben im Papierkorb.",
        "Bricht ein Auftrag wegen eines internen Fehlers ab, bleibt Dualfile jetzt offen und meldet den unterbrochenen Auftrag, statt sich zu beenden. Hilfsdateien können dabei liegen bleiben.",
        "Bei Verbindungen über SMB oder NFS kann nach jedem abgebrochenen oder fehlgeschlagenen Kopieren oder Verschieben auf den Server eine Datei *.dualfile-tmp-* liegen bleiben, bei SFTP nach einem abgebrochenen oder fehlgeschlagenen Ersetzen. Dualfile löscht sie nicht mehr, weil nicht sicher ist, dass sie von Dualfile stammt. Du kannst sie selbst löschen.",
      ],
      fixed: [
        "Nach dem Markieren mit Umschalt konnte Ziehen Dateien verschieben statt kopieren (beobachtet unter GNOME mit X11).",
        "Ein Lesezeichen auf einem Serverordner oder ein offener Reiter auf einer NFS-Verbindung verhinderte das Speichern der Einstellungen. Ordner gespeicherter Verbindungen lassen sich jetzt anheften; ist der Server getrennt, öffnet das Lesezeichen den Verbindungsdialog.",
        "Hinweisfelder bei Serververbindungen sind in allen Designs lesbar, der Papierkorb in der Seitenleiste gilt nicht mehr als leer, wenn der Papierkorb eines Laufwerks Einträge hat, und neben Dialogen erscheint kein Browser-Menü mehr.",
      ],
    },
    en: {
      new: [],
      improved: [
        "Moving to the Trash that takes longer now appears in the job list and can be cancelled. Items already moved stay in the Trash.",
        "If an internal error interrupts a job, Dualfile now stays open and reports the interrupted job instead of closing. Temporary files may be left behind.",
        "On SMB and NFS connections, any cancelled or failed copy or move to the server can leave a *.dualfile-tmp-* file behind; on SFTP, a cancelled or failed replace can. Dualfile no longer deletes it because it cannot be sure the file is its own. You can delete it yourself.",
      ],
      fixed: [
        "After selecting with Shift, dragging could move files instead of copying them (seen on GNOME with X11).",
        "A bookmark on a server folder, or an open tab on an NFS connection, stopped settings from being saved. Folders of saved connections can now be pinned; if the server is disconnected, the bookmark opens the connection dialog.",
        "Notice boxes for server connections are readable in all themes, the Trash in the sidebar no longer shows as empty when a drive's trash holds items, and the browser menu no longer appears next to dialogs.",
      ],
    },
  },
  "0.10.0": {
    date: "2026-12-28",
    de: {
      new: [
        "Sechs neue Designs: Graphit, Silber, Komet, Creme, Mokka und Nebula.",
        "Ordnergröße: Markierst du einen Ordner mit der Leertaste, berechnet Dualfile seine Größe im Hintergrund und zeigt sie in der Größenspalte (nur auf lokalen Laufwerken). Dabei zählt alles im Ordner, auch was die Speicherbelegung ausschließt.",
        "Rechte Maustaste: In den Einstellungen kannst du wählen, dass sie markiert, auch durch Ziehen. Langes Halten öffnet dann das Kontextmenü.",
        "Suchergebnisse lassen sich kopieren, mit F5 oder durch Ziehen ins andere Fenster.",
      ],
      improved: [
        "Der Übertragungsdialog zeigt vollständige Pfade statt Namen, bis zu 100 Einträge.",
      ],
      fixed: [
        "Auf Fedora Atomic und ähnlichen Systemen meldete Dualfile im Home-Verzeichnis „Bitte zuerst einhängen“. Dateiaktionen funktionieren dort jetzt.",
      ],
    },
    en: {
      new: [
        "Six new themes: Graphite, Silver, Comet, Cream, Mocha and Nebula.",
        "Folder size: mark a folder with Space and Dualfile calculates its size in the background and shows it in the size column (local drives only). Everything in the folder counts, including what disk usage excludes.",
        "Right mouse button: in the settings you can let it select entries, also by dragging. A long press then opens the context menu.",
        "Search results can be copied, with F5 or by dragging them to the other pane.",
      ],
      improved: [
        "The transfer dialog shows full paths instead of names, up to 100 entries.",
      ],
      fixed: [
        "On Fedora Atomic and similar systems, Dualfile said the drive had to be mounted first in your home folder. File actions work there now.",
      ],
    },
  },
  "0.9.2": {
    date: "2026-12-24",
    de: {
      new: [
        "Diese Version bringt keine neuen Funktionen, sondern Korrekturen. Bitte aktualisiere.",
      ],
      improved: [
        "Kopien behalten die Rechte der Quelle und sind nie offener als diese, lokal und auf SFTP- und NFS-Servern, auch schon während des Kopierens. Neue Dateien richten sich nach deiner umask. SMB, FTP und WebDAV kennen solche Rechte nicht.",
        "Programmverknüpfungen (.desktop) gibt Dualfile nicht mehr an das Standardprogramm weiter, weder mit Enter, Doppelklick oder Öffnen noch mit F4, weil dabei ihr Befehl ohne Rückfrage starten könnte. Eine Meldung erklärt das, F3 zeigt den Inhalt. Eigene Werkzeuge, die eine solche Datei direkt an das Standardprogramm geben würden, starten dafür nicht.",
        "Änderst du bei einem gespeicherten Server den Benutzer, die Anmeldeart oder eine andere Verbindungsangabe, wird die laufende Verbindung getrennt. Bei anderem Konto oder anderer Anmeldeart wird das gespeicherte Passwort entfernt und neu abgefragt.",
      ],
      fixed: [
        "Ein auf einen Serverordner gesperrter Tab funktioniert auch nach dem Neuverbinden mit demselben Server und Benutzer.",
        "Papierkorb bei Laufwerken ohne eigenen Papierkorb: Dualfile kopiert, prüft die Kopie und löscht erst dann. Vorher konnte ein Ordner halb verschoben zurückbleiben, eine Verknüpfung auf einen Ordner kopierte dessen ganzen Inhalt, und Wiederherstellen scheiterte.",
        "Ist derselbe Ort auf zwei Wegen geöffnet, etwa als Serververbindung und als eingehängter Ordner, stoppt Dualfile das Kopieren oder Verschieben eines Ordners in sich selbst und entfernt nichts. Eine Teilkopie kann im Ziel zurückbleiben.",
        "Scheitert das Verschieben in den Papierkorb ganz oder teilweise, erscheint jetzt eine Fehlermeldung. Vorher meldete Dualfile trotzdem Erfolg.",
        "Rückgängig stellt jetzt auch dann die richtige Version wieder her, wenn schon Einträge mit demselben Ursprungspfad im Papierkorb liegen, sofern sie sich eindeutig zuordnen lässt. Sonst wird Strg+Z nicht angeboten.",
        "Zwei Abstürze behoben: bei einer zu langen Antwort eines SMB-Servers und bei bestimmten Update- oder Plugin-Daten.",
      ],
    },
    en: {
      new: [
        "This release has no new features, only fixes. Please update.",
      ],
      improved: [
        "Copies keep the permissions of their source and are never more open than it, locally and on SFTP and NFS servers, also while the copy is still running. New files follow your umask. SMB, FTP and WebDAV have no such permissions.",
        "Dualfile no longer passes program shortcuts (.desktop files) to the default application, neither with Enter, double click or Open nor with F4, because their command could start without asking. A message explains it, F3 shows the content. Your own tools that would pass such a file straight to the default application are not started on it.",
        "If you change the user, the sign-in method or another connection setting of a saved server, the running connection is closed. With a different account or sign-in method, the stored password is removed and asked for again.",
      ],
      fixed: [
        "A tab locked to a server folder keeps working after you reconnect to the same server with the same user.",
        "Trash for drives without their own trash: Dualfile copies, verifies the copy and only then deletes. Before, a folder could be left half moved, a link to a folder copied everything behind it, and restoring failed.",
        "When the same place is open in two ways, for example as a server connection and as a mounted folder, Dualfile stops copying or moving a folder into itself and removes nothing. A partial copy may remain in the destination.",
        "If moving to the Trash fails completely or partly, an error is now shown. Before, Dualfile reported success anyway.",
        "Undo now also restores the right version when the Trash already holds items from the same path, as long as it can be told apart. Otherwise Ctrl+Z is not offered.",
        "Two crashes fixed: on an oversized answer from an SMB server and on certain update or plugin data.",
      ],
    },
  },
  "0.9.1": {
    date: "2026-12-23",
    de: {
      new: [
        "Programme, AppImages und Skripte mit Ausführen-Recht starten jetzt per Doppelklick oder Enter. Dualfile fragt vorher nach; abschalten lässt sich das unter Einstellungen → Dateiliste. Fehlt einem heruntergeladenen Programm oder AppImage das Ausführen-Recht, bietet Dualfile an, es zu ergänzen und die Datei zu starten.",
        "Eigene Werkzeuge: Die Platzhalter %ml, %mr und %mc stehen für alles Markierte links, rechts oder im aktiven Fenster, Dateien und Ordner zusammen.",
        "Volle Breite: Ein Knopf in der Werkzeugleiste zieht das aktive Fenster auf die ganze Breite, praktisch bei langen Pfaden in Suchtreffern. Befehle wie Kopieren holen das andere Fenster zurück.",
      ],
      improved: [
        "Überschreiben dauert mit Servern und eingehängten Netzwerkordnern länger: Dualfile prüft vorher jedes Mal, ob Quelle und Ziel derselbe Ordner sind. Dafür liegt kurz eine kleine Datei „dualfile-probe-…“ im Zielordner.",
        "Lässt sich das nicht ausschließen und ist der Inhalt gleich, wird nichts überschrieben, und beim Verschieben bleibt die Quelle erhalten.",
      ],
      fixed: [
        "Datenverlust (auch in 0.9.0): War derselbe Ordner auf zwei Wegen geöffnet, etwa als SFTP-Verbindung und als eingehängter Ordner, konnte Verschieben mit „Überschreiben“ die einzige Fassung einer Datei löschen. Auch leere Ordner waren betroffen. Jetzt erkennt Dualfile das und ändert nichts.",
        "Eigene Werkzeuge nehmen keine unsichtbare Auswahl mehr: Verdeckt die Schnellansicht das andere Fenster, wird es zuerst wieder gezeigt.",
        "Das Datum in Suchtreffern wird nicht mehr abgeschnitten.",
      ],
    },
    en: {
      new: [
        "Programs, AppImages and scripts with the execute permission now start with a double click or Enter. Dualfile asks first; you can switch that off under Settings → File list. If a downloaded program or AppImage lacks the execute permission, Dualfile offers to add it and start the file.",
        "Your own tools: the placeholders %ml, %mr and %mc stand for everything selected on the left, on the right or in the active pane, files and folders together.",
        "Full width: a toolbar button stretches the active pane across the window, handy for long paths in search results. Commands such as copying bring the other pane back.",
      ],
      improved: [
        "Overwriting takes longer with servers and mounted network folders: each time, Dualfile first checks whether source and destination are the same folder. For this a small file named “dualfile-probe-…” briefly appears in the destination folder.",
        "If that cannot be ruled out and the content is the same, nothing is overwritten, and a move keeps the source.",
      ],
      fixed: [
        "Data loss (also in 0.9.0): if the same folder was open in two ways, for example as an SFTP connection and as a mounted folder, moving with “Overwrite” could delete the only copy of a file. Empty folders were affected as well. Dualfile now recognizes this and changes nothing.",
        "Your own tools no longer use a selection you cannot see: if quick view covers the other pane, it is shown again first.",
        "The date in search results is no longer cut off.",
      ],
    },
  },
  "0.9.0": {
    date: "2026-12-23",
    de: {
      new: [
        "Eigene Werkzeuge: Starte externe Programme mit Dateien und Ordnern aus beiden Fenstern, auch per Taste. Anlegen kannst du sie unter Einstellungen → Werkzeuge. In der Flatpak-Fassung starten sie noch nicht.",
        "Eigene Knöpfe: Ein Rechtsklick auf die Werkzeugleiste legt Knöpfe mit Symbol und Text für beliebige Befehle an, auch für deine Werkzeuge.",
        "Dateien suchen: jetzt im Menü Werkzeuge und mit Strg+Umschalt+S. Die Treffer stehen in einem eigenen Tab, in dem du sie sortieren, filtern, öffnen und vergleichen kannst. Kopieren, Verschieben und Löschen aus den Treffern kommt später.",
        "Gesperrte Tabs: Die Pfadleiste markiert den gesperrten Ordner; ein Klick darauf springt zurück.",
      ],
      improved: [
        "Verschieben zwischen Laufwerken und mit Servern liest jede Kopie zurück und vergleicht sie, bevor die Quelle gelöscht wird, auch bei Prüfung „Nie“. Das dauert länger, vor allem auf FAT, exFAT und Netzlaufwerken; bei FTP und WebDAV wird die Datei dafür erneut heruntergeladen.",
        "Im Zweifel bleibt die Quelle erhalten, und Dualfile sagt, was an beiden Orten liegt. Beim Verschieben von WebDAV bleiben leere Quellordner auf dem Server, ohne sicheren Nachweis des Servers auch die Datei.",
        "Hochladen rückgängig machen: Bei SFTP und SMB geht das nur noch, wenn die Datei nach dem Hochladen geprüft wurde (nicht bei „Nie“). Bei FTP, NFS und WebDAV geht es nicht mehr. Umbenennen und Verschieben innerhalb eines Servers bleibt rücknehmbar, außer bei WebDAV-Ordnern, deren leere Quellordner stehen bleiben.",
        "Duplizieren folgt der Prüfeinstellung. Die Platzprüfung zählt nur die ausgewählten Zeilen.",
        "Tasten: Wer seine Taste durch „Ersetzen“ verliert, hat danach keine mehr. Strg+Umschalt+Z und Umschalt+F10 sind fest vergeben.",
      ],
      fixed: [
        "Datenverlust (auch in 0.8.0): Dateien, die sich während des Verschiebens auf ein anderes Laufwerk oder einen Server änderten, konnten samt Änderung gelöscht werden.",
        "Datenverlust (auch in 0.8.0): War in einem verschobenen Ordner ein weiteres Laufwerk eingehängt, wurde es mit verschoben und dort geleert. Jetzt bleibt es unberührt.",
        "Datenverlust (auch in 0.8.0): Beim Verschieben von Servern, beim Rückgängigmachen von Uploads und beim Aufräumen nach unterbrochenem Einsortieren konnte eine inzwischen ausgetauschte, fremde Datei gelöscht werden.",
        "Rückgängig holt Verschobenes jetzt auch von einem anderen Laufwerk zurück.",
        "„Zurück“ und „Vor“ verlassen einen gesperrten Ordner nicht mehr.",
        "Gehaltenes Enter bestätigt keinen Dialog mehr, der sich gerade erst öffnet.",
        "Ein Leerzeichen am Ende des Zielpfads bleibt erhalten; bisher konnten Dateien im falschen Ordner landen. Die Dateiliste zeigt Leerzeichen in Namen vollständig.",
        "Auf schreibgeschützten oder nicht eingehängten Laufwerken sind Schreibaktionen und Packen gesperrt.",
        "Neu angelegte Ordner beim Einsortieren und Zurücknehmen behalten ihre Zugriffsrechte.",
      ],
    },
    en: {
      new: [
        "Your own tools: start external programs with files and folders from both panes, also with a key. Create them under Settings → Tools. They do not start in the Flatpak version yet.",
        "Your own buttons: right-click the toolbar to add buttons with an icon and a text for any command, including your tools.",
        "Find files: now in the Tools menu and on Ctrl+Shift+S. Results open in their own tab where you can sort, filter, open and compare them. Copying, moving and deleting from the results will come later.",
        "Locked tabs: the path bar marks the locked folder; click it to jump back.",
      ],
      improved: [
        "Moving between drives and to or from servers reads every copy back and compares it before the source is deleted, even with verification set to “Never”. This takes longer, most of all on FAT, exFAT and network drives; on FTP and WebDAV the file is downloaded again for the check.",
        "If in doubt, the source is kept and Dualfile says what is now in both places. Moving from WebDAV leaves empty source folders on the server, and the file too if the server gives no safe proof.",
        "Undoing uploads: on SFTP and SMB this now only works if the file was verified after the upload (not with “Never”). On FTP, NFS and WebDAV it is no longer possible. Renaming and moving within a server can still be undone, except for WebDAV folders whose empty source folders stay behind.",
        "Duplicating follows the verification setting. The free space check counts only the selected rows.",
        "Keys: a command that loses its key through “Replace” has none afterwards. Ctrl+Shift+Z and Shift+F10 are reserved.",
      ],
      fixed: [
        "Data loss (also in 0.8.0): files that changed while being moved to another drive or server could be deleted together with the change.",
        "Data loss (also in 0.8.0): if another drive was mounted inside a moved folder, it was moved along and emptied. It now stays untouched.",
        "Data loss (also in 0.8.0): moving from servers, undoing uploads and cleaning up after an interrupted sort could delete a file that someone else had put in its place.",
        "Undo now also brings files back from another drive after a move.",
        "Back and Forward no longer leave a locked folder.",
        "Holding Enter no longer confirms a dialog that has only just opened.",
        "A space at the end of the destination path is kept; files could end up in the wrong folder before. The file list shows all spaces in names.",
        "Write actions and packing are blocked on read-only or unmounted drives.",
        "Folders recreated by sorting and undo keep their access permissions.",
      ],
    },
  },
  "0.8.0": {
    date: "2026-12-19",
    de: {
      new: [
        "Plan prüfen: Vor dem Kopieren und Verschieben zeigt Dualfile den Plan mit einer Zeile je ausgewähltem Eintrag. Du kannst Zeilen abwählen, Zielnamen ändern und Konflikte erkennen. Standardmäßig erscheint der Plan bei Konflikten (Einstellungen → Plan vor Kopieren und Verschieben); Umschalt+F5 und Umschalt+F6 zeigen ihn immer.",
        "Dateien nach Regeln einsortieren funktioniert jetzt auch über Laufwerksgrenzen: mit geprüfter Kopie, Hinweis bei Unterbrechungen und Rückgängig mit Prüfsumme.",
        "Rückgängig funktioniert jetzt auch auf SFTP-, FTP-, SMB- und WebDAV-Verbindungen. Der Verlauf nennt die Verbindung und erklärt, wann Rückgängig nicht sicher möglich ist.",
        "Netzwerkorte deines Systems (GVfs, KIO-FUSE) lassen sich in eine eigene Verbindung umwandeln. Der Ort bleibt unverändert, ein Passwort wird nicht übernommen.",
        "Unter Info & Hilfe prüft eine Systemprüfung die Hilfsprogramme und zeigt Installationsbefehle je Distribution.",
        "Die Eigenschaften zeigen die Dateiart; auf Wunsch prüft Dualfile sie am Inhalt.",
      ],
      improved: [
        "Netzwerkgeräte werden auch ohne Avahi gefunden (eingebautes mDNS). Beim Verbinden nutzt Dualfile den Namen und fällt auf die IP-Adresse zurück.",
      ],
      fixed: [
        "Unter Wayland (KDE Plasma, GNOME) hat Dualfile eine eigene Titelleiste. Minimieren in den Tray entfernt jetzt auch den Taskleisten-Eintrag. Unter X11 bleibt die Systemleiste. Die Wahl findest du unter Einstellungen → Allgemein → Fenster.",
      ],
    },
    en: {
      new: [
        "Review the plan: before copying or moving, Dualfile shows the plan with one row per selected item. You can deselect rows, edit target names and spot conflicts. By default the plan appears on conflicts (Settings → Plan before copying and moving); Shift+F5 and Shift+F6 always show it.",
        "Sorting files by rule now works across drives, with verified copies, interruption notices and checksum-checked undo.",
        "Undo now works on SFTP, FTP, SMB and WebDAV connections. The history shows the connection and explains when undo is not safe.",
        "Convert network places from your system (GVfs, KIO-FUSE) into your own connection. The original place stays and no password is copied.",
        "Settings → Info & Help has a system check for helper programs with install commands for your distribution.",
        "File properties show the kind of file; on request Dualfile checks it against the file's content.",
      ],
      improved: [
        "Network devices are found even without Avahi (built-in mDNS). When connecting, Dualfile uses the name and falls back to the IP address.",
      ],
      fixed: [
        "On Wayland (KDE Plasma, GNOME) Dualfile has its own title bar. Minimizing to the tray now also removes the task bar entry. X11 keeps the system title bar. Choose it under Settings → General → Window.",
      ],
    },
  },
  "0.7.2": {
    date: "2026-12-18",
    de: {
      new: ["Ziehe Tabs mit der Maus, um sie umzuordnen, oder auf das andere Pane, um sie dorthin zu verschieben. Das Tab-Menü hat dafür auch „In das andere Pane verschieben“.", "Im Dialog „Endgültig löschen“ bestätigt Umschalt+Enter das Löschen. Enter allein bricht weiter ab."],
      improved: [],
      fixed: ["Gesperrte Tabs (Ordnersperren) bleiben gesperrt, wenn du Dualfile schließt und wieder öffnest."],
    },
    en: {
      new: ["Drag tabs with the mouse to reorder them, or onto the other pane to move them there. The tab menu also has “Move to other pane”.", "In the “Delete permanently” dialog, Shift+Enter confirms the deletion. Enter alone still cancels."],
      improved: [],
      fixed: ["Locked tabs (folder locks) stay locked when you close and reopen Dualfile."],
    },
  },
  "0.7.1": {
    date: "2026-12-18",
    de: {
      new: [],
      improved: [],
      fixed: ["Beim Herausziehen von Dateien friert das Fenster nicht mehr ein, wenn das Datei-Portal des Desktops nicht antwortet. Nach zwei Sekunden macht Dualfile ohne das Portal weiter.", "Ein Ziehen zwischen den beiden Fenstern öffnet den Kopieren- oder Verschieben-Dialog nicht mehr doppelt."],
    },
    en: {
      new: [],
      improved: [],
      fixed: ["Dragging files out no longer freezes the window when the desktop's file portal does not answer. After two seconds Dualfile carries on without it.", "Dragging between the two panes no longer opens the copy or move dialog twice."],
    },
  },
  "0.7.0": {
    date: "2026-12-14",
    de: {
      new: ["Ziehe eine oder mehrere lokale Dateien und Ordner aus einem Dualfile-Fenster in Programme wie Nautilus, Dolphin, Firefox oder Kate. Das geht unter Linux auf KDE und GNOME mit X11 und Wayland. Das Zielprogramm erhält die Dateien und Ordner. Ein Textfeld erhält die Dateiadresse (file://…) anstelle des Dateinamens. Einträge in Archiven, auf Servern (SFTP, WebDAV, FTP, SMB) und im Papierkorb lassen sich nicht herausziehen."],
      improved: [],
      fixed: [],
    },
    en: {
      new: ["Drag one or more local files and folders from a Dualfile window into apps like Nautilus, Dolphin, Firefox or Kate. This works on Linux with KDE and GNOME on X11 and Wayland. The receiving app gets the files and folders. A text field receives the file address (file://…) in place of the file name. Entries in archives, on servers (SFTP, WebDAV, FTP, SMB) and in the trash cannot be dragged out."],
      improved: [],
      fixed: [],
    },
  },
  "0.6.1": {
    date: "2026-12-10",
    de: {
      new: [],
      improved: [],
      fixed: ["Beim Beenden wurde die Sitzung falsch gespeichert, wenn in einem Fenster nur Papierkorb-, Server- oder Plugin-Reiter offen waren. Beim nächsten Start erschien die Meldung „Die Einstellungen wurden repariert“. Das passiert jetzt nicht mehr."],
    },
    en: {
      new: [],
      improved: [],
      fixed: ["On exit the session was saved incorrectly when a window only had Trash, server or plugin tabs open. The next start showed the message ‘The settings were repaired’. This no longer happens."],
    },
  },
  "0.6.0": {
    date: "2026-12-10",
    de: {
      new: ["Einsortieren nach Regeln: Dateien eines Ordners nach Endung, Namensmuster, Dateiart, Datum oder Größe in Unterordner verschieben, mit Vorschau vor jeder Änderung. Unklare Dateien bleiben unzugeordnet, es wird nichts geraten. Die Vorlage „Fotos nach Jahr/Monat“ nutzt das EXIF-Aufnahmedatum. Nur unter Linux und nur innerhalb eines Laufwerks.", "Plan prüfen: Mehrfach-Umbenennen, Ordnerabgleich und Duplikate-Aufräumen zeigen vor jeder Änderung eine Tabelle mit Quelle und Ziel. Zeilen lassen sich abwählen, Konflikte sind markiert, eine Vorschau ist immer sichtbar.", "Ausschlussregeln in den Einstellungen: Dateien, Ordner und Projektordner werden bei Duplikaten, Speicherplatz, Ähnlichen Bildern und Ordnervergleich übersprungen. Die Ergebnisse zeigen, was übersprungen wurde.", "Der Dateiart-Filter erkennt jetzt Schriften, 3D-Modelle, Daten und Programme, in lokalen Ordnern auch am Dateianfang. Der Speicherplatz gruppiert nach Dateiart, und die Duplikatsuche lässt sich auf eine Dateiart begrenzen.", "Namen werden beim Tippen geprüft (Umbenennen, Anlegen, Packen, Entpacken). Für FAT, exFAT, NTFS, SMB und WebDAV gelten strengere Regeln."],
      improved: ["Rückgängig prüft jeden Eintrag einzeln und zeigt, was wiederhergestellt oder übersprungen wurde und warum. Angelegte leere Ordner werden mit entfernt.", "Mehrfach-Umbenennen: Ein Konflikt blockiert unbeteiligte Zeilen nicht mehr. Der Ordnerabgleich überspringt eine Kopie, wenn sich die Quelle nach der Planung geändert hat. Das Duplikate-Aufräumen legt nur angezeigte und gewählte Dateien in den Papierkorb."],
      fixed: [],
    },
    en: {
      new: ["Sort files by rules: move the files of a folder into subfolders by extension, name pattern, file type, date or size, with a review before anything moves. Unclear files stay unassigned; nothing is guessed. The template ‘Photos by year/month’ uses the EXIF capture date. Linux only, and only within one drive.", "Review plan: multi-rename, folder sync and duplicate cleanup show a table with source and target before anything changes. Rows can be deselected, conflicts are marked and a preview is always visible.", "Exclusion rules in Settings: files, folders and project folders are skipped in duplicates, disk usage, similar images and folder comparison. The results show what was skipped.", "The file-type filter now recognizes fonts, 3D models, data files and programs, and in local folders also looks at the start of the file. Disk usage groups by file type, and the duplicate search can be limited to one file type.", "Names are checked as you type (rename, create, pack, extract). FAT, exFAT, NTFS, SMB and WebDAV destinations use stricter rules."],
      improved: ["Undo checks each item and shows what was restored or skipped and why. Empty folders created by the operation are removed too.", "Multi-rename: a conflict no longer blocks unrelated rows. Folder sync skips a copy when the source changed after planning. Duplicate cleanup only trashes files that were shown and selected."],
      fixed: [],
    },
  },
  "0.5.3": {
    date: "2026-12-06",
    de: {
      new: ["Ziehen: Hält man eine Auswahl etwa 1,25 s über einem Ordner, Pfadabschnitt oder Ort der Seitenleiste, wechselt das andere Fenster dorthin (in den Einstellungen abschaltbar, Wartezeit 0,5 bis 3 s). Pfadabschnitte nehmen Ablagen an, und eine Anzeige zeigt, was wohin gezogen wird.", "Filter-Chips (Typ, Größe, Änderung, Endung) über der Dateiliste und gespeicherte Filter in Seitenleiste und Befehlspalette.", "Mehrfach-Umbenennen: neue Platzhalter für das EXIF-Aufnahmedatum ({exif:date}) und die ID3-Tags Künstler, Album, Titel und Nummer ({tag:artist} usw.); Dateien ohne diese Angaben werden markiert."],
      improved: ["Duplikate suchen: Ein schneller Stichproben-Hash grenzt die Kandidaten vor dem vollständigen Vergleich ein; nur vollständig bestätigte Gruppen lassen sich auswählen und in den Papierkorb legen."],
      fixed: ["Mehrfach-Umbenennen: Die EXIF-/ID3-Platzhalter (auch das alte [XY]) blieben im installierten Programm leer.", "RAW-Vorschau: Canon-CR2-Dateien zeigen jetzt ihr eingebettetes Vorschaubild.", "Filter-Chips: Ein Link auf einen Ordner wird nach seinem Ziel eingeordnet, nicht nach seinem Namen."],
    },
    en: {
      new: ["Dragging: holding a selection for about 1.25 s over a folder, path segment or sidebar place switches the other pane there (can be turned off in Settings, delay 0.5 to 3 s). Path segments accept drops, and an overlay shows what is dragged and where.", "Filter chips (type, size, modified, extension) above the file list and saved filters in the sidebar and command palette.", "Multi-rename: new placeholders for the EXIF capture date ({exif:date}) and the ID3 tags artist, album, title and track ({tag:artist} and so on); files without that metadata are flagged."],
      improved: ["Find duplicates: a quick sample hash narrows the candidates before the full comparison; only fully confirmed groups can be selected and trashed."],
      fixed: ["Multi-rename: the EXIF/ID3 placeholders (including the old [XY]) stayed empty in the installed app.", "RAW preview: Canon CR2 files now show their embedded preview image.", "Filter chips: a link to a folder is classified by its target, not by its name."],
    },
  },
  "0.5.2": {
    date: "2026-12-06",
    de: {
      new: [],
      improved: ["Sicherung bei Einstellungs-Reparatur: Wird eine Einstellungsdatei erneut beschädigt (zum Beispiel von Hand zurückgespielt), meldet Dualfile das wieder und sichert sie wieder; ein abweichendes Original am selben Tag bleibt als settings.json.bak-JJJJMMTT-2 usw. erhalten, nichts wird überschrieben."],
      fixed: ["Strg+A markiert in Info-, Neuigkeiten-, Fehler- und Bestätigungsdialogen jetzt nur den Dialogtext statt des ganzen Fensters.", "Die ffmpeg-Prüfung in den Miniatur-Einstellungen blockiert die Anwendung nicht mehr."],
    },
    en: {
      new: [],
      improved: ["Settings repair backups: if a settings file is damaged again (for example restored by hand), Dualfile reports and backs it up again; a different original on the same day is kept as settings.json.bak-YYYYMMDD-2 and so on, and nothing is overwritten."],
      fixed: ["Ctrl+A in the About, What's new, error and confirmation dialogs now selects only the dialog's text instead of the whole window.", "The ffmpeg check in the thumbnail settings no longer blocks the application."],
    },
  },
  "0.5.1": {
    date: "2026-12-06",
    de: {
      new: ["Video-Vorschau: In den Einstellungen zeigt Dualfile jetzt, ob ffmpeg gefunden wurde, und erklärt, wie man es installiert."],
      improved: ["Miniaturansichten von Fernzielen und Netzwerk-Laufwerken werden standardmäßig nicht automatisch geladen: Die Einstellung „An Fernzielen“ steht auf „Je Verbindung fragen“, und geladen werden nur Dateien bis 5 MB, höchstens 200 pro Durchgang. Sie lässt sich auf „Nie“ oder „Immer“ umstellen.", "Werden beschädigte Einstellungen repariert, nennt die Meldung jetzt den Grund, er steht auch im Log, und die ursprüngliche Datei bleibt als settings.json.bak-JJJJMMTT erhalten."],
      fixed: ["Logdatei- und Eigenschaften-Dialog: Strg+A markiert jetzt nur den Text des Dialogs statt des ganzen Fensters."],
    },
    en: {
      new: ["Video thumbnails: Settings now show whether ffmpeg was found and how to install it if it is missing."],
      improved: ["Thumbnails on remote locations and network mounts are not loaded automatically by default: the setting \"On remote locations\" is set to \"Ask for each connection\", and only files up to 5 MB, at most 200 per batch, are loaded. You can change it to \"Never\" or \"Always\".", "When damaged settings are repaired, the message now names the cause, it is also written to the log, and the original file is kept as settings.json.bak-YYYYMMDD."],
      fixed: ["Log and file properties dialogs: Ctrl+A now selects only the dialog's text instead of the whole window."],
    },
  },
  "0.5.0": {
    date: "2026-12-05",
    de: {
      new: ["Neue Miniaturansicht: Jede Seite lässt sich zwischen Details und Miniaturen umschalten (Ansichtsmenü oder Befehlspalette). Ordner und Dateien erscheinen als Kacheln in drei Größen; Ansicht und Größe werden je Ordner gemerkt. Vorschauen werden zwischengespeichert; Cache-Grenze, maximale Dateigröße und das Verhalten auf Fernzielen (fragen, nie, immer) stellst du in den Einstellungen ein. Auf Fernzielen werden nie automatisch Bilder geladen.", "Vorschauen für JPG, PNG, WebP, GIF, BMP sowie SVG und TIFF, für RAW-Dateien (CR2, CR3, NEF, ARW, DNG, ORF, RW2, RAF, PEF) über die eingebettete Vorschau, für Bilder in Archiven (ZIP, TAR, 7Z, RAR) und für Videos, wenn ffmpeg installiert ist.", "Wird das AppImage von einem anderen Ort gestartet, bietet Dualfile an, sich nach ~/Applications zu kopieren, den Eintrag im Anwendungsmenü anzulegen und neu zu starten. Lehnst du ab, fragt es beim nächsten Start wieder; vorhandene andere Dateien werden nie überschrieben."],
      improved: [],
      fixed: ["Ordner aus anderen Programmen öffnen: Wenn Dualfile beim Einschalten der Einstellung schon Standard für Ordner war, nimmt das Ausschalten diesen Standard jetzt zurück.", "Das Prüfen der Einstellung schreibt Startmenü-Eintrag und Dienstdatei nicht mehr jedes Mal neu, sondern nur bei Änderungen.", "Belegt ein anderes Programm den Namen org.freedesktop.FileManager1, meldet eine fehlgeschlagene Bus-Abfrage ihn nicht mehr fälschlich als vergeben.", "Durch die Ratenbegrenzung verworfene Anfragen stehen jetzt im Protokoll."],
    },
    en: {
      new: ["New thumbnail view: each pane can switch between Details and Thumbnails (view menu or command palette). Folders and files appear as tiles in three sizes; view and size are remembered per folder. Previews are cached; cache limit, maximum file size and the behaviour on remote locations (ask, never, always) are set in Settings. Images are never loaded automatically on remote locations.", "Previews for JPG, PNG, WebP, GIF, BMP, plus SVG and TIFF, for RAW files (CR2, CR3, NEF, ARW, DNG, ORF, RW2, RAF, PEF) from their embedded preview, for images inside archives (ZIP, TAR, 7Z, RAR) and for videos when ffmpeg is installed.", "When the AppImage is started from another location, Dualfile offers to copy itself to ~/Applications, add its application-menu entry and restart. If you decline, it asks again next time; existing different files are never overwritten."],
      improved: [],
      fixed: ["Opening folders from other programs: if Dualfile was already the default for folders when the setting was turned on, turning it off now clears that default.", "Checking the setting no longer rewrites the start-menu entry and the service file every time, only when they changed.", "When another program owns the org.freedesktop.FileManager1 name, a failing bus query no longer reports it as taken.", "Requests dropped by the rate limit are now noted in the log."],
    },
  },
  "0.4.15": {
    date: "2026-12-03",
    de: {
      new: ["Neue Einstellung: Ordner aus anderen Programmen in Dualfile öffnen. Sie macht Dualfile zum Standard für Ordner (inode/directory) und meldet den Dienst org.freedesktop.FileManager1 an, damit „Im Ordner anzeigen“ im Browser Dualfile öffnet, auch wenn ein anderer Dateimanager installiert ist. Die Einstellung ist freiwillig und lässt sich dort auch wieder zurücknehmen. Sie legt dafür einen Startmenü-Eintrag und eine D-Bus-Dienstdatei in deinem Benutzerordner an; beim Ausschalten werden sie wieder entfernt."],
      improved: ["Ordner und Dateien, die andere Programme übergeben, werden strenger geprüft: Die Eingabegröße ist vor dem Dekodieren begrenzt, Dateiinformationen werden im Hintergrund mit Zeitlimit gelesen, und zu viele Anfragen in kurzer Zeit werden gebremst.", "Mehrere gleichzeitig übergebene Ordner öffnen sich jetzt nacheinander in der richtigen Reihenfolge.", "Das Flatpak-Paket beansprucht den Namen org.freedesktop.FileManager1 selbst (--own-name)."],
      fixed: [],
    },
    en: {
      new: ["New setting to open folders from other programs in Dualfile. It makes Dualfile the default for folders (inode/directory) and registers the org.freedesktop.FileManager1 service, so \"Show in folder\" in browsers opens Dualfile even when another file manager is installed. The setting is optional and can be undone in the same place. It also writes a start-menu entry and a D-Bus service file in your user folder; turning it off removes them again."],
      improved: ["Folders and files handed over by other programs are checked more strictly: the input size is limited before decoding, file information is read in the background with a time limit, and too many requests in a short time are rate-limited.", "Several folders handed over at once now open one after another in the right order.", "The Flatpak package claims the org.freedesktop.FileManager1 name itself (--own-name)."],
      fixed: [],
    },
  },
  "0.4.14": {
    date: "2026-11-30",
    de: {
      new: ["Dualfile zeigt jetzt Ordner und Dateien, die andere Programme übergeben (z. B. „Im Ordner anzeigen“ im Browser oder xdg-open): Der Ordner öffnet sich in einem neuen Tab, auch wenn Dualfile schon läuft; eine Datei öffnet ihren Ordner mit ausgewählter Datei. Dafür muss Dualfile als Standard-Dateimanager gesetzt sein (xdg-mime default com.dualfileapp.Dualfile.desktop inode/directory). Der Startmenü-Eintrag wird dafür nach deiner Zustimmung im Startmenü-Dialog neu geschrieben.", "Dualfile bietet außerdem den Dateimanager-Dienst org.freedesktop.FileManager1 an, den z. B. Chromium, Chrome und Electron-Programme für „Im Ordner anzeigen“ nutzen. Das gilt nur, solange Dualfile läuft und der Name frei ist; ein laufendes Nautilus, Dolphin oder Thunar wird nie verdrängt."],
      improved: ["Design „Spaceship“: Die Fensterecken sind jetzt transparent statt schwarz, der rechte Streifen läuft mit runder Kappe bis an den Rand. Maximierte und Vollbild-Fenster sowie niedrige Fenster bleiben eckig."],
      fixed: [],
    },
    en: {
      new: ["Dualfile now shows folders and files that other programs hand over (e.g. \"Show in folder\" in a browser, or xdg-open): the folder opens in a new tab, also when Dualfile is already running; a file opens its folder with the file selected. For this, Dualfile must be set as the default file manager (xdg-mime default com.dualfileapp.Dualfile.desktop inode/directory). The start-menu entry is rewritten for this after you agree in the start-menu dialog.", "Dualfile also offers the file manager service org.freedesktop.FileManager1, which e.g. Chromium, Chrome and Electron apps use for \"Show in folder\". It is only offered while Dualfile is running and the name is free; a running Nautilus, Dolphin or Thunar is never displaced."],
      improved: ["Spaceship design: the window corners are now transparent instead of black, and the right-hand stripe runs to the edge with a rounded cap. Maximized and full-screen windows and low windows stay square-cornered."],
      fixed: [],
    },
  },
  "0.4.13": {
    date: "2026-11-29",
    de: {
      new: ["Der Entpacken-Dialog hat ein neues Feld „In Ordner entpacken (wird angelegt)“. Der Ordner wird im Zielordner angelegt, der Inhalt landet darin. Beim Entpacken eines ganzen Archivs („Hier entpacken“, „Entpacken …“) ist das Feld mit dem Archivnamen ohne Endung vorbelegt, und leer gelassen gilt derselbe Name. Beim Entpacken einzelner Einträge aus einem geöffneten Archiv (F5) bleibt ein leeres Feld wie bisher: direkt in den Zielordner."],
      improved: [],
      fixed: [],
    },
    en: {
      new: ["The extract dialog has a new field \"Extract into folder (will be created)\". The folder is created inside the destination folder and the contents go into it. When you extract a whole archive (\"Extract here\", \"Extract …\"), the field is pre-filled with the archive name without its ending, and leaving it empty uses the same name. When you extract single entries from an open archive (F5), an empty field still extracts straight into the destination folder."],
      improved: [],
      fixed: [],
    },
  },
  "0.4.12": {
    date: "2026-11-29",
    de: {
      new: ["Rechtsklick auf eine gepackte Datei bietet jetzt auch „Hier entpacken“. Der Inhalt landet direkt in dem Ordner, in dem das Archiv liegt. „Entpacken …“ entpackt weiter ins andere Fenster. Beides funktioniert für alle Archivarten, die Dualfile öffnet (zip, 7z, tar, tar.gz/tgz, tar.bz2/tbz2, tar.xz/txz, rar)."],
      improved: [],
      fixed: ["„Entpacken …“ bei einem leeren Archiv meldet jetzt, dass das Archiv leer ist, statt still nichts zu tun."],
    },
    en: {
      new: ["Right-clicking an archive file now also offers \"Extract here\". The contents go directly into the folder the archive is in. \"Extract …\" still unpacks into the other pane. Both work for every archive type Dualfile opens (zip, 7z, tar, tar.gz/tgz, tar.bz2/tbz2, tar.xz/txz, rar)."],
      improved: [],
      fixed: ["\"Extract …\" on an empty archive now tells you the archive is empty instead of silently doing nothing."],
    },
  },
  "0.4.11": {
    date: "2026-11-29",
    de: {
      new: ["Rechtsklick auf eine gepackte Datei (zip, 7z, tar, tar.gz, tar.bz2, tar.xz, rar) bietet jetzt „Entpacken …“. Der Inhalt landet im anderen Fenster, das Ziel lässt sich im Dialog ändern."],
      improved: [],
      fixed: ["Dateien in einem Archiv lassen sich per Doppelklick im zugehörigen Programm öffnen, ohne vorher zu entpacken. Dualfile öffnet dafür eine temporäre Kopie; das Archiv bleibt schreibgeschützt, Änderungen an der Kopie werden nicht ins Archiv zurückgeschrieben."],
    },
    en: {
      new: ["Right-clicking an archive file (zip, 7z, tar, tar.gz, tar.bz2, tar.xz, rar) now offers \"Extract …\". The contents go to the other pane, and you can change the destination in the dialog."],
      improved: [],
      fixed: ["Files inside an archive open in their program with a double-click, without unpacking first. Dualfile opens a temporary copy; the archive stays read-only, and changes to the copy are not written back to it."],
    },
  },
  "0.4.10": {
    date: "2026-11-28",
    de: {
      new: [],
      improved: ["Aufräum-Version nach einer Code-Prüfung, ohne neue Funktionen: Ein Thread-Absturz legt Aufträge, Verbindungen und Vertrauensprüfung nicht mehr dauerhaft lahm. Das Öffnen eines Release-Links bereinigt jetzt wie die anderen Stellen die AppImage-Umgebung. Sehr lange Programmteile (Kopieren, Verbinden, Abgleich, Start) sind in kleinere Schritte zerlegt. Seitenleiste, Ort-Dialoge und Befehlspalette zeichnen sich seltener neu, der Terminal-Teiler hinterlässt beim Schließen während des Ziehens keinen Listener mehr, und der Vorschau-Code für den Browser steckt nicht mehr im Programm (rund 90 kB kleiner). Das Verhalten bleibt unverändert."],
      fixed: [],
    },
    en: {
      new: [],
      improved: ["Clean-up release after a code audit, with no new features: a thread crash no longer disables jobs, connections and trust checks for good. Opening a release link now cleans the AppImage environment like the other places do. Very long routines (copy, connect, compare, start-up) are split into smaller steps. The sidebar, place dialogs and command palette redraw less often, the terminal divider leaves no listener behind when closed while dragging, and the browser preview code is no longer shipped in the program (about 90 kB smaller). Behaviour is unchanged."],
      fixed: [],
    },
  },
  "0.4.9": {
    date: "2026-11-27",
    de: {
      new: ["Neue Datei anlegen: Im Kontextmenü des leeren Bereichs der Dateiliste gibt es unter „Neuer Ordner“ jetzt „Neue Datei“, auch mit Umschalt+F7. Nach dem Namen entsteht eine leere Datei im aktuellen Ordner und wird markiert. Eine vorhandene Datei wird nie überschrieben. Rückgängig entfernt die Datei, solange sie noch leer ist."],
      improved: [],
      fixed: [],
    },
    en: {
      new: ["Create a new file: the context menu of the empty area of the file list now has \"New file\" below \"New folder\", also with Shift+F7. After you enter a name, an empty file is created in the current folder and selected. An existing file is never overwritten. Undo removes the file while it is still empty."],
      improved: [],
      fixed: [],
    },
  },
  "0.4.8": {
    date: "2026-11-26",
    de: {
      new: ["Neues Design „Spaceship“: Konsolen-Look mit schwarzem Grund, orangen, fliederfarbenen und hellblauen Pillen, schmaler Großschrift und einem Rahmen aus Bögen und Streifen oben und unten. Wählbar unter Einstellungen > Darstellung. In Nebenfenstern und bei Fensterhöhe unter 700 Pixeln gibt es keinen Rahmen.", "Neue Einstellung „Schriftstärke“ (Normal oder Fett) unter Einstellungen > Darstellung > Text und Zeilen. Sie gilt für alle Designs; das Terminal bleibt unverändert."],
      improved: ["Verbindungs-Editor und Einstellungsfenster übernehmen jetzt Design und Schriftstärke."],
      fixed: [],
    },
    en: {
      new: ["New design \"Spaceship\": a console look with a black ground, orange, lilac and light-blue pills, narrow capital lettering and a frame of arcs and stripes at the top and bottom. Choose it under Settings > Appearance. There is no frame in secondary windows or when the window is lower than 700 pixels.", "New setting \"Font weight\" (Normal or Bold) under Settings > Appearance > Text and rows. It applies to all designs; the terminal stays unchanged."],
      improved: ["The connection editor and the settings window now take over the design and font weight."],
      fixed: [],
    },
  },
  "0.4.7": {
    date: "2026-11-25",
    de: {
      new: ["RAR-Archive öffnen sich jetzt auch ohne installiertes unrar oder 7z: Das AppImage bringt ein eigenes 7-Zip mit."],
      improved: ["Große Ordner: Die Dateiliste zeichnet nur noch die sichtbaren Zeilen. Ein Ordner mit rund 44.000 Einträgen öffnet in 0,6 Sekunden statt in 30, Sortieren und Filtern dauern etwa 0,3 Sekunden, der Speicherbedarf sinkt von 4 auf 0,6 GiB.", "Einstellungen: Die Fenstergröße kann gemerkt werden (Fragen, Immer merken, Nie merken).", "WebDAV- (https) und NFS-Orte des Systems erscheinen als eigene Verbindungen."],
      fixed: [],
    },
    en: {
      new: ["RAR archives now open even without unrar or 7z installed: the AppImage ships its own 7-Zip."],
      improved: ["Large folders: the file list only draws the visible rows. A folder with about 44,000 entries opens in 0.6 seconds instead of 30, sorting and filtering take about 0.3 seconds, and memory use drops from 4 to 0.6 GiB.", "Settings: the window size can be remembered (ask, always, never).", "WebDAV (https) and NFS places known to the system appear as their own connections."],
      fixed: [],
    },
  },
  "0.4.6": {
    date: "2026-11-25",
    de: {
      new: [],
      improved: [],
      fixed: ["Sicherheit: Ein Papierkorb auf einem anderen Laufwerk wird nur noch genutzt, wenn er dir gehört und sonst niemand darin schreiben kann. Verschieben in den Papierkorb weicht sonst auf deinen Papierkorb im Heimordner aus.", "WebDAV: Dateien mit nicht darstellbaren Namen werden als Fehler aufgelistet, und ein Verschieben löscht sie nicht mehr mit.", "7z-Archive: Sehr große Wörterbuch- oder Eintragsangaben werden abgelehnt, statt den Arbeitsspeicher zu füllen."],
    },
    en: {
      new: [],
      improved: [],
      fixed: ["Security: a trash folder on another drive is only used when it belongs to you and nobody else can write to it. Otherwise moving to the trash falls back to your trash in the home folder.", "WebDAV: files with names that cannot be shown are listed as errors, and moving them no longer deletes them along the way.", "7z archives: very large dictionary or entry counts are rejected instead of filling up memory."],
    },
  },
  "0.4.5": {
    date: "2026-11-25",
    de: {
      new: [],
      improved: [],
      fixed: ["Verbindungen: Schlägt die Anmeldung nach dem Bestätigen des Server-Schlüssels fehl, weil das gespeicherte Passwort veraltet ist, öffnet sich jetzt der Passwort-Dialog.", "Papierkorb leeren meldet auch eigene Papierkorb-Ordner, die sich nicht öffnen lassen (etwa wegen fehlender Rechte); ihr Inhalt bleibt unberührt.", "WebDAV: Ein falsches Passwort wird als Anmeldefehler gemeldet und ein nicht erreichbarer Server als Verbindungsfehler, statt „Ungültige Eingabe“. Ein leerer Basispfad bedeutet jetzt das Wurzelverzeichnis des Servers."],
    },
    en: {
      new: [],
      improved: [],
      fixed: ["Connections: if the login fails after you confirm the server key because the saved password is outdated, the password dialog now opens.", "Emptying the trash also reports your own trash folders that cannot be opened (for example due to missing permissions); their contents are left alone.", "WebDAV: a wrong password is reported as a login failure and an unreachable server as a connection error, instead of \u201cInvalid input\u201d. An empty base path now means the server root."],
    },
  },
  "0.4.4": {
    date: "2026-11-24",
    de: {
      new: ["Neuer Kontextmenü-Eintrag „Hier duplizieren“: legt eine Kopie im selben Ordner mit freiem Namen an (name_copy, name_copy2). F5 mit beiden Fenstern im selben Ordner kopiert jetzt direkt ohne Dialog."],
      improved: ["Gespeicherte Passwörter werden ohne Nachfrage genutzt; der Passwort-Dialog erscheint erst, wenn die Anmeldung fehlschlägt.", "Papierkorb leeren meldet Ordner, die wegen fehlender Rechte übersprungen wurden."],
      fixed: ["WebDAV und NFS: Die Dateiliste blieb leer, wenn der Startordner leer war oder der Pfad in der Schreibweise webdav:/nfs: angegeben wurde."],
    },
    en: {
      new: ["New context-menu entry \u201cDuplicate here\u201d: creates a copy in the same folder with a free name (name_copy, name_copy2). F5 with both panes in the same folder now copies directly without a dialog."],
      improved: ["Saved passwords are used without asking; the password dialog only appears when the login fails.", "Emptying the trash reports folders that were skipped because of missing permissions."],
      fixed: ["WebDAV and NFS: the file list stayed empty when the start folder was empty or the path used the webdav:/nfs: notation."],
    },
  },
  "0.4.3": {
    date: "2026-11-22",
    de: {
      new: [],
      improved: ["In den Einstellungen gelten „Geändert“, der Zähler und „Zurücksetzen“ jetzt für die laufende Sitzung (Stand beim Programmstart); nach einem Neustart sind die Markierungen weg.", "Helle Designs (Weiß, Papier): kräftigere Schrift und im Weiß ein dunkleres Grau für Nebentexte, damit der Text besser lesbar ist."],
      fixed: [],
    },
    en: {
      new: [],
      improved: ["In Settings, \u201cModified\u201d, the counter and \u201cReset\u201d now refer to the current session (state at program start); the markers are gone after a restart.", "Light themes (White, Paper): heavier text and a darker grey for secondary text in White for better readability."],
      fixed: [],
    },
  },
  "0.4.2": {
    date: "2026-11-21",
    de: {
      new: ["Dateiliste: Trenner, Breite und Reihenfolge der Spalten Rechte, UID und GID lassen sich anpassen (Reihenfolge per Maus oder Alt+Links/Rechts, Zurücksetzen mit Alt+Pos1).", "Kontextmenüs sind vervollständigt und gruppiert, Kürzel stehen rechts, bei ausgegrauten Einträgen wird der Grund genannt."],
      improved: ["Menü-Begriffe sind vereinheitlicht, doppelte Einträge entfernt, das Werkzeuge-Menü ist gruppiert."],
      fixed: ["In hellen Designs färbt die Akzentfarbe jetzt Auswahl, Cursorzeile und Ordner."],
    },
    en: {
      new: ["File list: separators, width and order of the Permissions, UID and GID columns are adjustable (reorder by mouse or Alt+Left/Right, reset with Alt+Home).", "Context menus are completed and grouped, shortcuts sit on the right, disabled entries state the reason."],
      improved: ["Menu terms are unified, duplicate entries removed, the Tools menu is grouped."],
      fixed: ["In light themes the accent colour now tints selection, cursor row and folders."],
    },
  },
  "0.4.1": {
    date: "2026-11-21",
    de: {
      new: [],
      improved: ["Dualfile hat eine neue App-Kennung (com.dualfileapp.Dualfile) als Vorbereitung für Flatpak. Fensterposition und -größe, Autostart und der Startmenü-Eintrag werden beim ersten Start übernommen.", "Läuft noch eine ältere Dualfile-Version, holt der Start sie nach vorn, statt ein zweites Dualfile zu öffnen."],
      fixed: ["Der Hinweis zum Autostart nennt jetzt den richtigen Bereich der Einstellungen („Allgemein“)."],
    },
    en: {
      new: [],
      improved: ["Dualfile has a new application ID (com.dualfileapp.Dualfile) in preparation for Flatpak. Window position and size, autostart and the start-menu entry are carried over on first start.", "If an older Dualfile is still running, starting Dualfile brings it to the front instead of opening a second one."],
      fixed: ["The autostart hint now names the right settings section (\u201cGeneral\u201d)."],
    },
  },
  "0.4.0": {
    date: "2026-11-20",
    de: {
      new: ["Neue Einstellungen: acht Bereiche in einer Seitenleiste, eine Suche über alle Einstellungen und der Filter „Geändert“, der nur zeigt, was vom Standard abweicht.", "Jede Einstellung lässt sich einzeln zurücksetzen, „Alles auf Standard …“ fragt vorher nach.", "Bei Darstellung und Dateiliste zeigt eine Vorschau sofort, wie die Dateiliste aussieht.", "Unter Info & Hilfe öffnet ein Knopf das Handbuch (Wiki)."],
      improved: ["Eine nicht gesetzte Fensterfarbe zeigt „keine“, die Deckkraft ist erst mit einer Farbe einstellbar.", "Die Akzentfarbe nimmt Werte auch ohne führendes # an."],
      fixed: [],
    },
    en: {
      new: ["New settings: eight sections in a sidebar, a search across all settings and a Modified filter that shows only what differs from the defaults.", "Every setting can be reset on its own; \u201cReset everything \u2026\u201d asks first.", "Appearance and File list show a live preview of the file list.", "Info & Help has a button that opens the manual (wiki)."],
      improved: ["An unset pane colour shows \u201cnone\u201d; opacity can only be set once a colour is chosen.", "The accent colour accepts values without a leading #."],
      fixed: [],
    },
  },
  "0.3.10": {
    date: "2026-11-20",
    de: {
      new: [],
      improved: ["Die Fensterfarbe färbt nur noch die Dateiliste. Tabs, Pfadzeile, Spaltenkopf und Statuszeile bleiben in den normalen Farben.", "Rechte, Besitzer (uid) und Gruppe (gid) lassen sich in den Einstellungen einzeln einblenden."],
      fixed: [],
    },
    en: {
      new: [],
      improved: ["The pane colour now tints only the file list. Tabs, path bar, column header and status bar keep the normal colours.", "Permissions, owner (uid) and group (gid) can be shown individually in Settings."],
      fixed: [],
    },
  },
  "0.3.9": {
    date: "2026-11-20",
    de: {
      new: ["Neues Design „Weiß“: reines Weiß mit eigenem blauen Akzent.", "Auf Wunsch zeigt die Dateiliste Rechte, Besitzer (uid) und Gruppe (gid) an, sortierbar. Einschalten in den Einstellungen."],
      improved: ["Fensterfarben erscheinen jetzt satt und deckend. Ein Regler stellt die Deckung zwischen 80 und 100 % ein; Schrift, Auswahl und Cursor passen sich automatisch an, damit alles lesbar bleibt."],
      fixed: [],
    },
    en: {
      new: ["New “White” design: pure white with its own blue accent.", "The file list can show permissions, owner (uid) and group (gid), sortable. Turn it on in Settings."],
      improved: ["Pane colours now appear rich and opaque. A slider sets the opacity between 80 and 100%; text, selection and cursor adapt automatically so everything stays readable."],
      fixed: [],
    },
  },
  "0.3.8": {
    date: "2026-11-18",
    de: {
      new: ["Netzwerkorte, die dein Desktop schon kennt (Dolphin, GNOME Dateien), stehen direkt unter Verbindungen. Ein Klick speichert und verbindet sie."],
      improved: ["Eingesteckte Geräte, neue Einhängepunkte und geänderte Lesezeichen erscheinen in der Seitenleiste nach etwa einer Sekunde statt nach bis zu einer Minute.", "Einhängepunkte, die du nicht öffnen darfst, werden unter Geräte nicht mehr angezeigt."],
      fixed: ["Die Passwortabfrage beim Verbinden heißt jetzt „Passwort“ statt „Antwort“."],
    },
    en: {
      new: ["Network locations your desktop already knows (Dolphin, GNOME Files) appear directly under Connections. One click saves and connects them."],
      improved: ["Plugged-in devices, new mounts and changed bookmarks show up in the sidebar after about a second instead of up to a minute.", "Mounts you may not open are no longer listed under Devices."],
      fixed: ["The password prompt when connecting is now labeled “Password” instead of “Answer”."],
    },
  },
  "0.3.7": {
    date: "2026-11-18",
    de: {
      new: ["Mit dem System starten: aus, minimiert oder mit Fenster. Dualfile fragt einmal beim Start, später unter Einstellungen → System änderbar."],
      improved: ["Unter X11 öffnet sich das Fenster wieder dort, wo du es zuletzt hattest."],
      fixed: ["Nach einem minimierten Start im Tray hat das Fenster wieder seine gespeicherte Größe."],
    },
    en: {
      new: ["Start with the system: off, minimized or with the window shown. Dualfile asks once at startup; change it later under Settings → System."],
      improved: ["On X11 the window opens again where you left it."],
      fixed: ["After a minimized start in the tray the window has its saved size again."],
    },
  },
  "0.3.6": {
    date: "2026-11-17",
    de: {
      new: ["Der Papierkorb öffnet sich in Dualfile als eigener Tab: Wiederherstellen, endgültig löschen und leeren, jeweils mit Rückfrage beim Löschen.", "Dateien aus Dolphin oder vom Desktop lassen sich in ein Fenster oder auf einen Ordner ziehen; es öffnet sich der Kopierdialog.", "Rechtsklick auf einen Ordner: „Zu Orten hinzufügen“ legt ihn in die Seitenleiste."],
      improved: ["Entf und F8 fragen immer nach, bevor etwas in den Papierkorb wandert.", "Die Zeile, auf die Entf wirkt, ist deutlich markiert; die Hervorhebung unter der Maus ist dezenter."],
      fixed: ["Ein Ubuntu-Installationsstick erscheint nicht mehr doppelt in der Seitenleiste und lässt sich öffnen."],
    },
    en: {
      new: ["The Trash opens inside Dualfile as its own tab: restore, delete permanently and empty, always confirmed before deleting.", "Drag files from Dolphin or the desktop onto a pane or a folder; the copy dialog opens.", "Right-click a folder and choose \"Add to Places\" to put it in the sidebar."],
      improved: ["Delete and F8 always ask before moving anything to the Trash.", "The row Delete acts on is clearly marked; the mouse-hover highlight is subtler."],
      fixed: ["An Ubuntu installer stick no longer appears twice in the sidebar and can be opened."],
    },
  },
  "0.3.5": {
    date: "2026-11-17",
    de: {
      new: ["Seitenleiste mit Orten, Laufwerken und Netzwerkfreigaben, live aktualisiert (F9 ein/aus, Umschalt+F9 nur Symbole). Ziehen und Ablegen öffnet den Transferdialog; Lesezeichen lassen sich anheften und sortieren.", "Wechselmedien erscheinen auch vor dem Einhängen. Einhängen, Aushängen, optisches Auswerfen und sicheres Entfernen berücksichtigen Aufträge und Tabs auf allen Partitionen.", "Optionale Netzwerksuche über Avahi: Gefundene Server öffnen einen vorbelegten Verbindungseditor. Standardmäßig aus; keine automatische Verbindung.", "Nach einem Update zeigen dir die Neuigkeiten, was sich geändert hat."],
      improved: ["Die Einstellungen öffnen sich in einem eigenen Fenster, das du frei verschieben und in der Größe ändern kannst.", "Dateien lassen sich auf einen Ordner im selben Fenster ziehen: Loslassen kopiert hinein, mit Umschalt verschieben.", "Strg+D am Shell-Prompt schließt das Terminal.", "Fenstergröße und maximierter Zustand werden wiederhergestellt. Unter X11 auch die Position; unter Wayland bestimmt sie der Desktop."],
      fixed: [],
    },
    en: {
      new: ["Sidebar with places, drives and network shares, updated live (F9 show/hide, Shift+F9 icons only). Drop files to open the transfer dialog; pin and reorder bookmarks.", "Removable media appear before mounting. Mount, unmount, optical eject and safe removal protect jobs and tabs across all partitions.", "Optional network discovery through Avahi: discovered servers open a prefilled connection editor. Off by default; never connects automatically.", "After an update, What's new shows you what changed."],
      improved: ["Settings open in their own window that you can move and resize freely.", "Drag files onto a folder in the same pane: release to copy into it, hold Shift to move.", "Ctrl+D at the shell prompt closes the terminal.", "Window size and maximized state are restored. On X11 the position is restored too; on Wayland the desktop places the window."],
      fixed: [],
    },
  },
  "0.3.4": {
    date: "2026-11-16",
    de: {
      new: ["Verbindungen lassen sich in einem eigenen Fenster bearbeiten."],
      improved: ["Das Verbindungsmenü ist kompakter und bietet Aktionen in einem Untermenü.", "Neue Installationen starten im Terminal deine eigene Shell.", "Der Fenstertitel zeigt die Version. Lesezeichen öffnen sich nur im aktiven Fenster."],
      fixed: [],
    },
    en: {
      new: ["Edit connections in a separate window."],
      improved: ["The connection menu is more compact, with actions in a submenu.", "New installations start your own shell in the terminal.", "The window title shows the version. Bookmarks open in the active pane only."],
      fixed: [],
    },
  },
  "0.3.3": {
    date: "2026-11-16",
    de: { new: [], improved: [], fixed: ["Nach Updates starten Dualfile und externe Programme wieder zuverlässig. Beim Update auf diese Version gegebenenfalls einmal manuell neu starten.", "Server-Tabs verhindern nicht mehr das Speichern der Einstellungen."] },
    en: { new: [], improved: [], fixed: ["Dualfile and external programs start reliably after updates. When updating to this version, you may need to restart manually once.", "Server tabs no longer prevent settings from being saved."] },
  },
};
