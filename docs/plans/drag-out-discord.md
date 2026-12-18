# Datei-Drop in Discord unter Linux (#130)

Untersuchung am Stand e0d7184. Discord und die VM wurden hier nicht ausgeführt.
Für eine Änderung an der Drag-Quelle fehlt ein reproduzierbarer Befund.

## Was Dualfile liefert

[`entryInteraction.ts`](../../src/components/entryInteraction.ts) setzt `effectAllowed` auf
`copyMove` und `text/plain` zunächst auf den Namen. Bei lokalen Pfaden meldet
[`dragStart`](../../src/app/controller.ts) die Auswahl per IPC an Rust. WebKit erhält
die erste Datei-URI als Text und `dualfile-drag:out` als Platzhalter in `text/uri-list`.
So kann WebKit die URL-Ziele auch dann anbieten, wenn es direkt gesetzte
`file:`-URLs filtert. Archiv- und Remote-Einträge bekommen nur den Namen.

WebKit bestimmt das Angebot. [Der GTK-Handler](../../src-tauri/src/drag_out.rs)
ersetzt auf Anfrage die Daten für vorhandene absolute lokale Pfade.

| GTK-Ziel | Inhalt |
| --- | --- |
| `text/uri-list` | Alle Datei-URIs, von GLib kodiert und mit GTK gesetzt |
| `_NETSCAPE_URL` | Erste URI und Name auf getrennten Zeilen |
| `text/plain`, `text/plain;charset=utf-8`, `UTF8_STRING`, `STRING` | Eine Datei-URI je Zeile |
| `application/vnd.portal.filetransfer`, `application/vnd.portal.files` | Gemeinsamer Schlüssel bei erfolgreicher Portal-Anmeldung |

Ohne gültige Auswahl leert Rust die URI-Liste und `_NETSCAPE_URL`. Der
[ältere Flatpak-Versuch](drag-out-flatpak.md) sah zusätzlich `TEXT`, `COMPOUND_TEXT`,
`org.webkitgtk.WebKit.custom-pasteboard-data` und je nach Runtime `text/html`.
Diese Ziele bearbeitet Rust nicht. Der Versuch stammt aus der Zeit vor dem
Platzhalter. Das aktuelle Angebot der konkreten Installation muss gemessen werden.

## Was auf Empfängerseite belegt ist

Im [Chromium-Wayland-Code, Revision 3e6fd57](https://chromium.googlesource.com/chromium/src/%2B/3e6fd579fa63e68c9d0092ea56f7a457c03bdb7d/ui/ozone/platform/wayland/host/wayland_exchange_data_provider.cc)
wird `text/uri-list` als Dateiliste verarbeitet. `AddFiles` überspringt Kommentare
und ungültige oder fremde URL-Schemata, dekodiert die Pfade aus `file:`-URLs und
übergibt sie an `SetFilenames`. Text, HTML und Mozilla-URLs haben eigene Zweige.
Eine URI als Klartext belegt daher keinen Dateianhang. Für Discord/Electron ist
dieser Weg eine Hypothese. Chromium-Version, Backend, Portal-Nutzung und
zusätzliche Prüfungen des Clients sind hier unbekannt.

## Einzeltests in der VM

Als Kontrolle dieselbe lokale Datei aus Nautilus in dasselbe leere Chat-Eingabefeld
ziehen. Erfolg ist eine Anhangsvorschau mit richtigem Namen. Vorschau entfernen,
nichts abschicken. Paketart, Versionen und Sitzung protokollieren.

```bash
printf 'Dualfile Test\n' > "$HOME/df-test.txt"
echo "$XDG_SESSION_TYPE"
pkg-config --modversion webkit2gtk-4.1
```

1. **Fehlendes Angebot unter Wayland.** Dualfile vollständig beenden und mit
   `WAYLAND_DEBUG=1 dualfile 2> /tmp/df-source.log` starten. Einmal nach Discord
   ziehen, dann `grep -E 'wl_data_source.*(offer|send)|drag-out:' /tmp/df-source.log`.
   Fehlt bereits das Angebot für `text/uri-list`, denselben Test mit anderer
   WebKitGTK-Runtime wiederholen. Ein `send` für die URI-Liste widerlegt das
   fehlende Angebot. Ohne Wayland-Quellprotokoll ist der Test nicht auswertbar.
2. **Abweichender Empfang über XWayland.** In derselben Wayland-Sitzung den
   nativen Discord-Client jeweils ganz beenden und separat mit
   `discord --ozone-platform=wayland` und `discord --ozone-platform=x11` starten.
   Mit `xprop WM_CLASS` am Fenster prüfen, ob der X11-Lauf tatsächlich ein
   X-Fenster erzeugt. Je Lauf beide Quellen vergleichen. Ändert sich nur das
   Dualfile-Ergebnis, den Quellmitschnitt aus Test 1 je Backend vergleichen.
3. **Fehler beim Portal-Abruf.** In einem eigenen Terminal
   `busctl --user monitor --match interface=org.freedesktop.portal.FileTransfer`
   starten. Je Quelle einmal ziehen und zeitlich mit den angefragten Zielen
   aus Test 1 abgleichen. Bei Portal-Anfrage auf `StartTransfer`, `AddFiles`,
   `RetrieveFiles` und Fehler achten. Erfolgreicher Abruf schwächt die Hypothese.
   Wird nur die URI-Liste angefordert, erklärt das Portal diesen Lauf nicht.
   Mitschnitte lokal halten, sie können Pfade und Schlüssel enthalten.
