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

### Your own tools

**Settings → Tools** lists your own programs, for example BeyondCompare or a terminal. Each one has a name, a program, arguments and an optional key. They appear at the top of the **Tools** menu and in the command palette (Ctrl+K).

Placeholders in the arguments stand for files and folders:

| | Left | Active | Right |
|---|---|---|---|
| Selected files | `%fl` | `%fc` | `%fr` |
| Selected folders | `%sdl` | `%sdc` | `%sdr` |
| Open folder | `%dl` | `%dc` | `%dr` |

`%%` is a plain percent sign. Examples: `bcompare` with `%fl %fr`, `konsole` with `--workdir %dc`.

- Without a selection the line under the cursor counts, as with copying. Several selected files become several arguments; `--file=%fl` is repeated for each file.
- The program is a name found in `PATH`, or a path starting with `/` or `~/`. No shell is involved: `~`, `*` and `$VAR` in the arguments are passed on as they are. Use quotation marks for arguments with spaces.
- If you start a shell or an interpreter yourself, do not put a placeholder into its program text (`sh -c 'mogrify %fc'`): a file name could then be run as a command. Write `sh` with `-c 'mogrify "$@"' sh %fc` instead.
- Tools need local files. Servers, archives and the trash are refused with a message, as are names with unreadable characters.
- A key belongs to one command or tool only. Dualfile asks before it takes a key away.
- The Flatpak version cannot start your own tools yet.

The tools are stored in `settings.json` (settings version 10). An older Dualfile does not overwrite such a file. If you edit the file by hand, close Dualfile first.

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

### Eigene Werkzeuge

**Einstellungen → Werkzeuge** enthält deine eigenen Programme, zum Beispiel BeyondCompare oder ein Terminal. Jedes hat einen Namen, ein Programm, Argumente und auf Wunsch eine Taste. Sie stehen oben im Menü **Werkzeuge** und in der Befehlspalette (Strg+K).

Platzhalter in den Argumenten stehen für Dateien und Ordner:

| | Links | Aktiv | Rechts |
|---|---|---|---|
| Markierte Dateien | `%fl` | `%fc` | `%fr` |
| Markierte Ordner | `%sdl` | `%sdc` | `%sdr` |
| Geöffneter Ordner | `%dl` | `%dc` | `%dr` |

`%%` ist ein einfaches Prozentzeichen. Beispiele: `bcompare` mit `%fl %fr`, `konsole` mit `--workdir %dc`.

- Ohne Markierung zählt die Zeile unter dem Cursor, wie beim Kopieren. Mehrere markierte Dateien werden zu mehreren Argumenten; `--file=%fl` wird für jede Datei wiederholt.
- Das Programm ist ein Name aus dem `PATH` oder ein Pfad, der mit `/` oder `~/` beginnt. Eine Shell ist nicht beteiligt: `~`, `*` und `$VAR` in den Argumenten werden unverändert übergeben. Argumente mit Leerzeichen gehören in Anführungszeichen.
- Startest du selbst eine Shell oder einen Interpreter, setze keinen Platzhalter in dessen Programmtext (`sh -c 'mogrify %fc'`): Ein Dateiname könnte dann als Befehl laufen. Schreibe stattdessen `sh` mit `-c 'mogrify "$@"' sh %fc`.
- Werkzeuge brauchen lokale Dateien. Server, Archive und der Papierkorb werden mit einer Meldung abgelehnt, ebenso Namen mit nicht lesbaren Zeichen.
- Eine Taste gehört nur einem Befehl oder Werkzeug. Dualfile fragt, bevor es eine Taste wegnimmt.
- In der Flatpak-Fassung lassen sich eigene Werkzeuge noch nicht starten.

Die Werkzeuge stehen in `settings.json` (Einstellungsversion 10). Ein älteres Dualfile überschreibt eine solche Datei nicht. Bearbeitest du die Datei von Hand, schließe Dualfile vorher.
