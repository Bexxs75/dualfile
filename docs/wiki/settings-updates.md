# Settings and updates / Einstellungen und Updates

## English

### AppImage location

Starting an AppImage from another location does not change the menu entry while `~/Applications/Dualfile.AppImage` exists.

When an AppImage starts outside `~/Applications`, Dualfile offers **Move and restart**. It copies and verifies the image as `~/Applications/Dualfile.AppImage`, adds the menu entry and icon, and updates its managed autostart and default-file-manager launchers. Updates replace that same file. **Not now** (or Escape) only dismisses this startup's question; it returns next time. There is no permanent opt-out. An already installed AppImage, under any filename in that folder, is not prompted; Flatpak and unpacked binaries are unaffected. A different existing `Dualfile.AppImage`, a symlinked destination folder or a write error stops the move with an error. The old file is kept until the new instance's interface starts, and removed only if it is still an identical regular file owned by you.

After an update, **What's new** opens once on startup, in the selected UI language (German or English). It includes changes since the last acknowledged version, newest first. An update from 0.3.4 or earlier without a version marker shows only the current version. The bundled notes work offline.

Close with **Got it**, Escape or the × button to acknowledge the notes. Opening alone does not acknowledge them: if Dualfile exits before you close the dialog, they appear again. A fresh installation skips the dialog. **Tools → What's new** or the command palette (Ctrl+K) reopens the current version's notes. The GitHub link opens that version's release page in your browser and needs internet access.

The optional `last_seen_version` in `settings.json` records the last acknowledged application version. Downgrading and manually reopening the notes never lowers it. When settings come from a newer, unsupported settings format, the dialog is unavailable because Dualfile cannot save the acknowledgment.

### Start with the system

**Settings → System → Start with the system** offers three choices: **Off** (default), **Start minimized** and **Start and show the window**. Dualfile also asks once at startup; **Not now** or Escape means off, and the question does not return. An autostart entry that already exists counts as an answer.

Dualfile writes a per-user XDG autostart entry, `~/.config/autostart/de.thebexxs.dualfile.desktop` (or below `$XDG_CONFIG_HOME` when that is set). No administrator privileges are needed. The entry starts the AppImage file itself; if you move the AppImage, Dualfile corrects the path the next time it runs from the new place. **Off** removes the entry. A file of the same name that Dualfile did not create is left untouched and reported as an error next to the setting, as is a directory that cannot be written. The setting always shows what the entry on disk says: if you delete the entry or switch it off with your desktop's autostart settings, it reads **Off**.

**Start minimized** starts Dualfile with `--minimized`, without showing the window first: with the tray icon enabled it waits in the tray, otherwise it starts minimized in the task bar. Dualfile checks that a panel really shows tray icons (a StatusNotifier host); if none appears within about ten seconds after login, the window goes to the task bar instead and minimizing or closing does not hide it for that session. The setting is read from disk again whenever the settings are opened or focused. Starting Dualfile again while it runs brings the existing window to the front. The optional `autostart_prompted` in `settings.json` only records that the question was answered.

### Starting programs

A double click, Enter or **Open** in the context menu starts an executable file: a program, an AppImage or a script. Dualfile asks first and shows the full path. **Cancel** has the focus; **Open with default application** opens the file as before, for example a script in the editor.

**Settings → File list → Ask before starting programs** switches the question off (default: on). `confirm_run` in `settings.json` stores the choice.

- A file starts as a program if it has the execute permission **and** its content is a Linux program (ELF) or starts with an interpreter line such as `#!/bin/sh`. Everything else opens normally, including documents on FAT, NTFS and network drives, where every file carries the permission.
- A downloaded AppImage or program usually lacks the permission. Dualfile recognises it by its content and asks **Make executable and start?**, always, even if the question above is switched off; this question has no **Open with default application**. Only then it adds the permission, permanently and for the owner of the file only. If that is not possible (the file belongs to someone else, FAT, a drive mounted with `noexec`), a message says so. Scripts without the permission open with the default application.
- The program runs with your user rights in the folder of the file, without arguments and without a terminal, so you do not see its text output. It keeps running when you close Dualfile.
- If the file is changed or replaced while the question is open, it is not started.
- **F4** opens a script for editing and never starts it.
- Menu entries (`.desktop`) and libraries (`.so`) are not started this way. They go to the default application, as before; for a menu entry your desktop may then start the program it names, without a question from Dualfile.
- Only local files are started. Network drives and connections mounted by the system count as local. Files on other servers and in archives open as before. In search results, show the file in its folder first (Backspace).
- The Flatpak version cannot start programs. It says so; scripts open as text.

### Your own tools

**Settings → Tools** lists your own programs, for example BeyondCompare or a terminal. Each one has a name, a program, arguments and an optional key. They appear at the top of the **Tools** menu and in the command palette (Ctrl+K).

Placeholders in the arguments stand for files and folders:

| | Left | Active | Right |
|---|---|---|---|
| Everything selected (files and folders) | `%ml` | `%mc` | `%mr` |
| Selected files | `%fl` | `%fc` | `%fr` |
| Selected folders | `%sdl` | `%sdc` | `%sdr` |
| Open folder | `%dl` | `%dc` | `%dr` |

`%%` is a plain percent sign. Examples: `bcompare` with `%fl %fr`, `kdiff3` with `%ml %mr` for files as well as folders, `konsole` with `--workdir %dc`.

- Without a selection the line under the cursor counts, as with copying. Several selected files become several arguments; `--file=%fl` is repeated for each file. `%ml`, `%mc` and `%mr` pass the folders first, then the files.
- The program is a name found in `PATH`, or a path starting with `/` or `~/`. No shell is involved: `~`, `*` and `$VAR` in the arguments are passed on as they are. Use quotation marks for arguments with spaces.
- If you start a shell or an interpreter yourself, do not put a placeholder into its program text (`sh -c 'mogrify %fc'`): a file name could then be run as a command. Write `sh` with `-c 'mogrify "$@"' sh %fc` instead.
- Tools need local files. Servers, archives and the trash are refused with a message, as are names with unreadable characters.
- A key belongs to one command or tool only. Dualfile asks before it takes a key away.
- The Flatpak version cannot start your own tools yet.

The tools are stored in `settings.json` (settings version 10). An older Dualfile does not overwrite such a file. If you edit the file by hand, close Dualfile first.

### Your own toolbar buttons

Right-click the toolbar and choose **New button …** to add a button with an icon and a text. It runs one command: anything from the command palette, one of your own tools, a bookmark or a saved filter. Open folders (tabs) and connections cannot be assigned. Leave the text empty to use the name of the command.

- Right-click one of your buttons to edit, move or remove it. **Customize toolbar …** lists all of them. A removed button can be brought back with **Undo**.
- With the keyboard: Ctrl+K, then **Customize toolbar …**. With the focus on a button, Shift+F10 or the menu key opens its menu.
- If the window is narrower than 1000 pixels, the buttons show only their icons. Buttons that do not fit are in the **+n** menu.
- A button is dimmed while its command is not possible, for example copying to a read-only drive.
- If a command no longer exists, for example because you removed the tool, its button stays with a dashed border. Click it to choose another command.
- **Delete permanently** still asks before it deletes anything.

You can have up to 20 buttons. They are stored in `settings.json` (settings version 10).

### One pane at full width

The button with the two outward arrows in the toolbar stretches the active pane to the full width, for example for long paths in search results. Click it again to see both panes. The other pane keeps its tabs, filter and selection.

- **Tab** switches to the other pane, which is then shown at full width.
- Commands that need the other pane bring it back first: copying and moving (F5/F6), packing, comparing folders, swapping panes, quick view and tools with placeholders for the hidden side.
- While dragging you can drop on folders, the path and the sidebar. The hidden pane is not a target.
- The command **Active pane at full width** is also in the command palette. It has no key by default; you can assign one under **Settings → Keyboard** or use it for your own toolbar button.
- Dualfile always starts with both panes.

## Deutsch

### Speicherort der AppImage

Eine von einem anderen Ort gestartete AppImage verändert den Menüeintrag nicht, solange `~/Applications/Dualfile.AppImage` existiert.

Startet eine AppImage außerhalb von `~/Applications`, bietet Dualfile **Verschieben und neu starten** an. Die Datei wird als `~/Applications/Dualfile.AppImage` kopiert und geprüft; Menüeintrag und Icon werden angelegt, eigene Autostart- und Standard-Dateimanager-Verweise angepasst. Updates ersetzen weiterhin dieselbe Datei. **Nicht jetzt** (oder Escape) schließt die Frage nur für diesen Start; beim nächsten Start erscheint sie erneut. Eine dauerhafte Abschaltung gibt es nicht. Eine AppImage innerhalb dieses Ordners wird unabhängig vom Dateinamen nicht gefragt; Flatpak und entpackte Programme sind nicht betroffen. Eine abweichende vorhandene `Dualfile.AppImage`, ein als Symlink angelegter Zielordner oder ein Schreibfehler brechen den Vorgang mit einer Fehlermeldung ab. Die alte Datei bleibt bis zum Start der neuen Oberfläche erhalten und wird nur gelöscht, wenn sie noch eine identische reguläre Datei im Besitz des Benutzers ist.

Nach einem Update öffnet sich **Neuigkeiten** einmal beim Start, in der eingestellten UI-Sprache (Deutsch oder Englisch). Das Fenster zeigt die Änderungen seit der zuletzt bestätigten Version, neueste zuerst. Beim Update von 0.3.4 oder älter ohne Versionsmarkierung wird nur die aktuelle Version angezeigt. Die mitgelieferten Texte funktionieren offline.

Mit **Alles klar**, Escape oder × bestätigst du die Neuigkeiten. Das Öffnen allein bestätigt nichts: Beendest du Dualfile vor dem Schließen des Dialogs, erscheint er erneut. Bei einer Neuinstallation bleibt er aus. Über **Werkzeuge → Neuigkeiten** oder die Befehlspalette (Strg+K) kannst du die Hinweise zur aktuellen Version erneut öffnen. Der GitHub-Link öffnet die Release-Seite dieser Version im Browser und benötigt Internetzugang.

Das optionale Feld `last_seen_version` in `settings.json` speichert die zuletzt bestätigte App-Version. Ein Downgrade mit manuellem Öffnen setzt sie nicht zurück. Bei einem neueren, noch nicht unterstützten Einstellungsformat ist der Dialog nicht verfügbar, da Dualfile die Bestätigung nicht speichern kann.

### Mit dem System starten

**Einstellungen → System → Mit dem System starten** bietet drei Möglichkeiten: **Aus** (Standard), **Minimiert starten** und **Starten und Fenster zeigen**. Dualfile fragt außerdem einmal beim Start; **Nicht jetzt** oder Escape bedeutet Aus, und die Frage kommt nicht wieder. Ein bereits vorhandener Autostart-Eintrag gilt als Antwort.

Dualfile legt einen XDG-Autostart-Eintrag für deinen Benutzer an: `~/.config/autostart/de.thebexxs.dualfile.desktop` (oder unterhalb von `$XDG_CONFIG_HOME`, wenn das gesetzt ist). Administratorrechte sind nicht nötig. Der Eintrag startet die AppImage-Datei selbst; verschiebst du die AppImage, berichtigt Dualfile den Pfad, sobald es das nächste Mal vom neuen Ort aus läuft. **Aus** entfernt den Eintrag. Eine gleichnamige Datei, die nicht von Dualfile stammt, bleibt unangetastet und wird neben der Einstellung als Fehler gemeldet, ebenso ein nicht beschreibbarer Ordner. Die Einstellung zeigt immer, was der Eintrag auf der Platte sagt: Löschst du ihn oder schaltest ihn in den Autostart-Einstellungen deines Desktops ab, steht dort **Aus**.

**Minimiert starten** startet Dualfile mit `--minimized`, ohne das Fenster vorher zu zeigen: Mit eingeschaltetem Tray-Symbol wartet es im Tray, sonst startet es minimiert in der Taskleiste. Dualfile prüft, ob eine Leiste Tray-Symbole wirklich anzeigt (StatusNotifier-Host); erscheint innerhalb von etwa zehn Sekunden nach der Anmeldung keiner, kommt das Fenster stattdessen in die Taskleiste, und Minimieren oder Schließen versteckt es in dieser Sitzung nicht. Die Einstellung wird bei jedem Öffnen oder Fokussieren der Einstellungen neu von der Platte gelesen. Ein weiterer Start, während Dualfile läuft, holt das vorhandene Fenster nach vorn. Das optionale Feld `autostart_prompted` in `settings.json` hält nur fest, dass die Frage beantwortet wurde.

### Programme starten

Doppelklick, Enter oder **Öffnen** im Kontextmenü starten eine ausführbare Datei: ein Programm, eine AppImage oder ein Skript. Dualfile fragt vorher nach und zeigt den vollständigen Pfad. Der Fokus liegt auf **Abbrechen**; **Mit Standardprogramm öffnen** öffnet die Datei wie bisher, zum Beispiel ein Skript im Editor.

**Einstellungen → Dateiliste → Vor dem Starten von Programmen nachfragen** schaltet die Frage ab (ab Werk an). In `settings.json` steht die Wahl unter `confirm_run`.

- Eine Datei startet als Programm, wenn sie das Ausführen-Recht hat **und** ihr Inhalt ein Linux-Programm (ELF) ist oder mit einer Interpreter-Zeile wie `#!/bin/sh` beginnt. Alles andere öffnet sich normal, auch Dokumente auf FAT, NTFS und Netzlaufwerken, wo jede Datei das Recht trägt.
- Einer heruntergeladenen AppImage oder einem Programm fehlt das Recht meist. Dualfile erkennt sie am Inhalt und fragt **Ausführbar machen und starten?**, immer, auch wenn die Frage oben ausgeschaltet ist; **Mit Standardprogramm öffnen** gibt es bei dieser Frage nicht. Erst dann ergänzt es das Recht, dauerhaft und nur für den Besitzer der Datei. Geht das nicht (fremde Datei, FAT, ein mit `noexec` eingehängtes Laufwerk), sagt es eine Meldung. Skripte ohne das Recht öffnen sich mit dem Standardprogramm.
- Das Programm läuft mit deinen Benutzerrechten im Ordner der Datei, ohne Argumente und ohne Terminal; seine Textausgabe siehst du also nicht. Es läuft weiter, wenn du Dualfile schließt.
- Wird die Datei geändert oder ausgetauscht, während die Frage offen ist, startet sie nicht.
- **F4** öffnet ein Skript zum Bearbeiten und startet es nie.
- Menüeinträge (`.desktop`) und Bibliotheken (`.so`) werden so nicht gestartet. Sie gehen wie bisher an das Standardprogramm; bei einem Menüeintrag kann dein Desktop dann das darin genannte Programm starten, ohne dass Dualfile fragt.
- Gestartet werden nur lokale Dateien. Vom System eingehängte Netzlaufwerke und Verbindungen zählen als lokal. Dateien auf anderen Servern und in Archiven öffnen sich wie bisher. Im Suchergebnis zeige die Datei erst im Ordner (Rücktaste).
- Die Flatpak-Fassung kann keine Programme starten und sagt das; Skripte öffnen sich als Text.

### Eigene Werkzeuge

**Einstellungen → Werkzeuge** enthält deine eigenen Programme, zum Beispiel BeyondCompare oder ein Terminal. Jedes hat einen Namen, ein Programm, Argumente und auf Wunsch eine Taste. Sie stehen oben im Menü **Werkzeuge** und in der Befehlspalette (Strg+K).

Platzhalter in den Argumenten stehen für Dateien und Ordner:

| | Links | Aktiv | Rechts |
|---|---|---|---|
| Alles Markierte (Dateien und Ordner) | `%ml` | `%mc` | `%mr` |
| Markierte Dateien | `%fl` | `%fc` | `%fr` |
| Markierte Ordner | `%sdl` | `%sdc` | `%sdr` |
| Geöffneter Ordner | `%dl` | `%dc` | `%dr` |

`%%` ist ein einfaches Prozentzeichen. Beispiele: `bcompare` mit `%fl %fr`, `kdiff3` mit `%ml %mr` für Dateien wie für Ordner, `konsole` mit `--workdir %dc`.

- Ohne Markierung zählt die Zeile unter dem Cursor, wie beim Kopieren. Mehrere markierte Dateien werden zu mehreren Argumenten; `--file=%fl` wird für jede Datei wiederholt. `%ml`, `%mc` und `%mr` übergeben zuerst die Ordner, dann die Dateien.
- Das Programm ist ein Name aus dem `PATH` oder ein Pfad, der mit `/` oder `~/` beginnt. Eine Shell ist nicht beteiligt: `~`, `*` und `$VAR` in den Argumenten werden unverändert übergeben. Argumente mit Leerzeichen gehören in Anführungszeichen.
- Startest du selbst eine Shell oder einen Interpreter, setze keinen Platzhalter in dessen Programmtext (`sh -c 'mogrify %fc'`): Ein Dateiname könnte dann als Befehl laufen. Schreibe stattdessen `sh` mit `-c 'mogrify "$@"' sh %fc`.
- Werkzeuge brauchen lokale Dateien. Server, Archive und der Papierkorb werden mit einer Meldung abgelehnt, ebenso Namen mit nicht lesbaren Zeichen.
- Eine Taste gehört nur einem Befehl oder Werkzeug. Dualfile fragt, bevor es eine Taste wegnimmt.
- In der Flatpak-Fassung lassen sich eigene Werkzeuge noch nicht starten.

Die Werkzeuge stehen in `settings.json` (Einstellungsversion 10). Ein älteres Dualfile überschreibt eine solche Datei nicht. Bearbeitest du die Datei von Hand, schließe Dualfile vorher.

### Eigene Knöpfe in der Werkzeugleiste

Klicke mit der rechten Maustaste auf die Werkzeugleiste und wähle **Neuer Knopf …**, um einen Knopf mit Symbol und Text anzulegen. Er führt einen Befehl aus: alles aus der Befehlspalette, eines deiner eigenen Werkzeuge, ein Lesezeichen oder einen gespeicherten Filter. Geöffnete Ordner (Tabs) und Verbindungen lassen sich nicht zuweisen. Bleibt der Text leer, steht dort der Name des Befehls.

- Ein Rechtsklick auf einen eigenen Knopf bietet Bearbeiten, Verschieben und Entfernen an. **Werkzeugleiste anpassen …** zeigt alle in einer Liste. Einen entfernten Knopf holt **Rückgängig** zurück.
- Mit der Tastatur: Strg+K, dann **Werkzeugleiste anpassen …**. Liegt der Fokus auf einem Knopf, öffnet Umschalt+F10 oder die Menütaste sein Menü.
- Ist das Fenster schmaler als 1000 Pixel, zeigen die Knöpfe nur ihr Symbol. Was nicht passt, steht im Menü **+n**.
- Ein Knopf ist ausgegraut, solange sein Befehl nicht möglich ist, zum Beispiel Kopieren auf ein schreibgeschütztes Laufwerk.
- Gibt es einen Befehl nicht mehr, etwa weil du das Werkzeug entfernt hast, bleibt der Knopf mit gestricheltem Rand stehen. Ein Klick darauf lässt dich einen anderen Befehl wählen.
- **Endgültig löschen** fragt weiterhin nach, bevor etwas gelöscht wird.

Bis zu 20 Knöpfe sind möglich. Sie stehen in `settings.json` (Einstellungsversion 10).

### Ein Fenster in voller Breite

Der Knopf mit den zwei Pfeilen nach außen in der Werkzeugleiste zieht das aktive Fenster auf die volle Breite, zum Beispiel für lange Pfade in Suchergebnissen. Ein weiterer Klick zeigt wieder beide Fenster. Das andere Fenster behält Tabs, Filter und Markierung.

- **Tab** wechselt zum anderen Fenster, das dann in voller Breite erscheint.
- Befehle, die das andere Fenster brauchen, holen es zuerst zurück: Kopieren und Verschieben (F5/F6), Packen, Ordner vergleichen, Fenster tauschen, Schnellansicht und Werkzeuge mit Platzhaltern für die verborgene Seite.
- Beim Ziehen kannst du auf Ordnern, dem Pfad und der Seitenleiste ablegen. Das verborgene Fenster ist kein Ziel.
- Der Befehl **Aktives Fenster in voller Breite** steht auch in der Befehlspalette. Er hat ab Werk keine Taste; du kannst unter **Einstellungen → Tastatur** eine vergeben oder ihn auf einen eigenen Knopf legen.
- Dualfile startet immer mit beiden Fenstern.
