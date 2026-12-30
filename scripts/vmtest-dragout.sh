#!/usr/bin/env bash
# shellcheck disable=SC2015  # ok/bad liefern immer 0, A && B || C ist hier gewollt
# VM-Test fuer den nativen Drag-out (Dateien aus Dualfile in Nautilus/Dolphin ziehen, Forgejo #129).
# Laeuft AUF dem Host der Test-VMs (Ahsoka: /mnt/nvme2/vms/linux, siehe docs/release-process.md):
#   scripts/vmtest-dragout.sh <kubuntu-kde|ubuntu-gnome> <Dualfile-Binary-oder-AppImage> [wayland|x11] [Ergebnisordner]
# Das Binary ist ein Roh-Build (cargo build --features tauri/custom-protocol) oder das AppImage aus dem Entwurf.
# Ohne Sitzungsangabe bleibt die laufende Sitzung der VM; mit Angabe wird sie per `vm.sh <vm> session` gewechselt.
# Ziel ist Dolphin (KDE) bzw. Nautilus (GNOME); Faelle (Soll/Ist per `ls -R`-Vergleich im Gast, kein Mensch noetig):
#   1 Datei, 1 Ordner (mit Inhalt), 3 Dateien, Mischauswahl (Ordner + 4 Dateien), 2 Einzeldateien hintereinander.
# Regression: interner Drag Datei -> Ordner der anderen Pane; der Kopierdialog wird bestaetigt und die Datei im
# Zielordner belegt. Die Screenshots je Fall (Ergebnisordner) sind zusaetzlich; nur "Sichtpruefung" muss man ansehen.
# Eingabe wie im Spike (docs/plans/spike-drag-out.md): VNC-Drags sind fuer Drag-Tests unbrauchbar. Unter Wayland
# kommt die Maus per uinput (scripts/vmtest-dragout/uind.py, im Gast ueber /dev/uinput), unter X11 per xdotool
# (XTEST; uinput loest in WebKit unter X11 keinen Drag aus). Tastatur (Shift+Pfeil, Taste c, Super+Pfeil) per VNC.
# Bekannte Artefakte: Dolphin nimmt in einem LEEREN Zielordner nichts an (darum die Platzhalterdatei); ein
# uinput-Klick auf "Copy Here" im Dolphin-Menue wirkt nur beim ersten Mal (darum Taste c); /tmp/uind.sock muss
# fuer den Testnutzer beschreibbar sein (chmod 666, macht das Gast-Skript); der VNC-Zug selbst scheitert in
# Dolphin reproduzierbar ("Invalid transfer") und wird deshalb nicht benutzt.
# Hinweis: Die Fremdshell der Hosts kann fish sein: das Skript mit `bash scripts/vmtest-dragout.sh ...` starten.
# Danach wird die VM heruntergefahren und das belegt (KEEP_VM=1 laesst sie fuer die Fehlersuche an).
set -u
VM=${1:?kubuntu-kde|ubuntu-gnome}; BIN=${2:?Dualfile-Binary oder AppImage}; WANT=${3:-}
case "$WANT" in wayland|x11|"") ;; *) OUT=$WANT; WANT="" ;; esac   # 3. Argument darf auch der Ergebnisordner sein
OUT=${OUT:-${4:-./vmtest-dragout-$VM-$(date +%Y%m%d-%H%M%S)}}
VMSH=${VMSH:-/mnt/nvme2/vms/linux/vm.sh}
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
GD=/home/tester/dragout
FAILS=0
ok(){ echo "OK    [$VM${SESS:+/$SESS}] $*"; }
bad(){ echo "FAIL  [$VM${SESS:+/$SESS}] $*"; FAILS=$((FAILS+1)); }
look(){ echo "SICHT [$VM${SESS:+/$SESS}] $*"; }   # nur Sichtpruefung, kein maschineller Beleg
vm(){ "$VMSH" "$VM" "$@" </dev/null; }   # stdin schliessen: ssh/scp wuerden sonst das eigene Skript fressen
g(){ local a; a=$(printf '%q ' "$@"); vm ssh "bash $GD/guest.sh $a" 2>&1; }   # ein Gast-Schritt, Ausgabe = Ergebnis
vnc(){ vm vnc "$@" >/dev/null 2>&1; }
shot(){ vm shot "$OUT/$VM-$SESS-$1.png" >/dev/null 2>&1 && [ -s "$OUT/$VM-$SESS-$1.png" ]; }
mkdir -p "$OUT"
[ -f "$BIN" ] || { echo "Binary/AppImage fehlt: $BIN"; exit 2; }
for f in uind.py uin.py guest.sh; do [ -f "$HERE/vmtest-dragout/$f" ] || { echo "Gast-Hilfsdatei fehlt: $HERE/vmtest-dragout/$f"; exit 2; }; done

# --- Fensteraufteilung (Bildschirm 1920x1080). KDE: Dualfile links (0-940), Dolphin rechts (970-1910). GNOME: Nautilus
# 1700x900 bei (66,32) hinter Dualfile (1280x798 bei 116,82). Zeilen von Dualfile: erste Zeile ("..") bei Y0,
# Zeilenabstand 28; Index 1 = ordner1, 2-5 = test1-4.txt. Linke Pane: Namen bei XL, rechte Pane bei XR. Ablage im
# Ziel: leere Flaeche der Dateiansicht bei (DX,DY). Werte je Desktop (Titelleiste).
case "$VM" in
  kubuntu-kde) Y0=229; DX=1440; DY=500; XL=117; XR=700; TARGET=Dolphin ;;
  ubuntu-gnome) Y0=321; DX=1600; DY=500; XL=400; XR=930; TARGET=Nautilus ;;   # Dualfile bei (116,82), Groesse 1280x798
  *) echo "unbekannte VM: $VM"; exit 2 ;;
esac
ROWH=28
row(){ echo $((Y0 + ROWH * $1)); }
exp(){ printf '%s\n' _platzhalter.txt "$@" | LC_ALL=C sort | tr '\n' ' '; }   # erwartete Zielliste (wie `lsq` im Gast)

# --- VM bereit machen -------------------------------------------------------------------------------------
SESS=""
vm start | tail -1
for _ in $(seq 1 60); do vm ssh true >/dev/null 2>&1 && break; sleep 5; done
vm ssh true >/dev/null 2>&1 && ok "VM erreichbar (SSH)" || { bad "VM nicht erreichbar"; vm stop; exit 1; }
# vm status zeigt nur die erste tester-Sitzung, auch wenn sie zu SSH gehört.
seat_session(){
  vm ssh 'id=$(loginctl show-seat seat0 -p ActiveSession --value) && [ -n "$id" ] &&
    [ "$(loginctl show-session "$id" -p Name --value)" = tester ] &&
    loginctl show-session "$id" -p Type -p State' 2>/dev/null
}
cur(){ seat_session | sed -n 's/^Type=//p'; }
active(){ seat_session | grep -qx 'State=active'; }
# Nach dem Kaltstart zuerst die Autologin-Sitzung abwarten, erst dann wechseln (sonst geht der Wechsel verloren).
for _ in $(seq 1 40); do active && [ -n "$(cur)" ] && break; sleep 5; done
if [ -n "$WANT" ] && [ "$(cur)" != "$WANT" ]; then
  for try in 1 2; do
    vm session "$WANT" >/dev/null 2>&1; sleep 15
    for _ in $(seq 1 40); do [ "$(cur)" = "$WANT" ] && active && break; sleep 5; done
    [ "$(cur)" = "$WANT" ] && break
  done
  for _ in $(seq 1 30); do vm ssh true >/dev/null 2>&1 && break; sleep 3; done
fi
sleep 25   # Autologin-Sitzung braucht etwas laenger als SSH
SESS=$(cur); [ -n "$SESS" ] || SESS=unbekannt
# GNOME/Xorg: xdotool setzt die Client-Position; die Fenster landen um den Schattenrand (50 px) weiter links oben
# als unter Wayland (Dualfile bei (66,32), Nautilus bei (126,88)): Zeilen entsprechend versetzt.
[ "$VM" = ubuntu-gnome ] && [ "$SESS" = x11 ] && { Y0=271; XL=350; XR=880; }
if [ -z "$WANT" ] || [ "$SESS" = "$WANT" ]; then ok "Sitzung: $SESS"
else bad "Sitzung ist $SESS statt $WANT: Abbruch"; vm stop | tail -1; echo "== $FAILS FAIL"; exit 1; fi

vm ssh "mkdir -p $GD" >/dev/null
BNAME=dualfile; case "$BIN" in *.AppImage) BNAME=dualfile.AppImage ;; esac
vm ssh "rm -f $GD/dualfile $GD/dualfile.AppImage" >/dev/null
"$VMSH" "$VM" scp "$BIN" "tester@127.0.0.1:$GD/$BNAME" </dev/null \
  && "$VMSH" "$VM" scp "$HERE/vmtest-dragout/uind.py" "$HERE/vmtest-dragout/uin.py" "$HERE/vmtest-dragout/guest.sh" "tester@127.0.0.1:$GD/" </dev/null \
  && ok "Binary ($BNAME) und Gast-Helfer kopiert" || bad "scp fehlgeschlagen"
vm ssh "chmod +x $GD/$BNAME $GD/guest.sh" >/dev/null
r=$(g info); echo "      $r"
# Die Sitzung des Gasts ist massgeblich (nicht nur loginctl): Wayland-Socket vorhanden oder nicht.
grep -q "session=$SESS" <<<"$r" && ok "Gast sieht die Sitzung $SESS" || bad "Gast-Sitzung passt nicht: $r"

# Schluesselbund-Dialog (Autologin entsperrt den Login-Schluesselbund nicht) liegt sonst ueber den Fenstern.
dismiss_keyring(){ local i r; for i in 1 2 3; do r=$(g keyring); grep -q 'dialog=1' <<<"$r" || { [ "$i" -gt 1 ] && ok "Schluesselbund-Dialog weggeklickt"; return 0; }; vnc "key:Escape" "wait:1" "click:855,648" "wait:2"; done; echo "WARN  [$VM/$SESS] Schluesselbund-Dialog noch offen (Screenshot pruefen)"; }

# --- Vorbereitung: Testbaum, uinput-Dienst, Erststart (Dialoge) ------------------------------------------
r=$(g prep); echo "      $(tr '\n' ' ' <<<"$r")"
grep -q 'prep=ok' <<<"$r" && ok "Testbaum und leerer XDG-Ordner angelegt" || bad "Vorbereitung fehlgeschlagen: $r"
if [ "$SESS" = wayland ]; then grep -q 'uinput=ok' <<<"$r" && ok "uinput-Dienst laeuft, Socket beschreibbar" || bad "uinput-Dienst fehlt: $r"; fi
dismiss_keyring
# Erststart mit leerem XDG-Ordner: Neuigkeiten-Fenster ("Got it" ist vorbelegt) und Einstellungsmeldung quittieren,
# damit beim eigentlichen Lauf keine Dialoge/Banner die Zeilenpositionen verschieben.
g warmup 12 >/dev/null; dismiss_keyring
vnc "key:Return" "wait:2" "key:Escape" "wait:1"
r=$(g stop); echo "      $r"

r=$(g rules); echo "      $r"
r=$(g target 6); echo "      $r"
grep -q 'pids=\[[0-9]' <<<"$r" && ok "$TARGET laeuft" || bad "$TARGET nicht gestartet: $r"
dismiss_keyring
r=$(g dualfile 10); echo "      $r"
vnc "wait:2" "key:Escape" "wait:1"   # frische VM: AppImage-Umzugsdialog schliessen ("Not now"), sonst schluckt er jede Eingabe
c=$(grep -o 'pids=\[[^]]*\]' <<<"$r" | tr -cd '0-9 ' | wc -w)
[ "$c" = 1 ] && ok "Dualfile laeuft (genau ein Prozess)" || { bad "Dualfile-Start: $r"; }
if [ "$SESS" = x11 ]; then
  r=$(g tile); [ "$r" = tile=ok ] && ok "Fenster gekachelt (xdotool)" || bad "Kacheln fehlgeschlagen: $r"
else
  # Wayland: Fenster koennen nicht von aussen verschoben werden. KDE: KWin-Regeln (Gast-Befehl rules, vor dem Start
  # der Fenster gesetzt). GNOME: mutter stapelt neue Fenster versetzt (+50/+50): Nautilus (zuerst gestartet, per
  # gsettings 1700x900) liegt hinter dem spaeter gestarteten Dualfile; die Ablageflaeche ragt rechts daneben heraus.
  look "Kacheln unter Wayland nicht maschinell geprueft (Screenshot $OUT/$VM-$SESS-0-layout.png); schlagen Faelle fehl, zuerst dort schauen"
fi
sleep 2
shot 0-layout && ok "Screenshot Ausgangslage $OUT/$VM-$SESS-0-layout.png (Dualfile und $TARGET, Lage ansehen)" || bad "Screenshot fehlgeschlagen"

# --- Faelle Drag-out ---------------------------------------------------------------------------------------
# drop_menu: Dolphin zeigt nach dem Ablegen ein Menue (Move/Copy/Link Here): "Copy Here" per Taste c waehlen.
drop_menu(){ if [ "$TARGET" = Dolphin ]; then vnc "wait:1.5" "key:c" "wait:2"; else sleep 3; fi; }
check(){ # name erwartete-Liste: Soll/Ist im Gast (Liste und Inhalt)
  local name=$1 want=$2 r
  r=$(g verify "$want"); r=$(tr '\n' ' ' <<<"$r")
  if grep -q 'list=ok' <<<"$r" && grep -q 'content=ok' <<<"$r"; then ok "$name: Zielordner = [$want] (Liste und Inhalt gleich der Quelle)"
  else bad "$name: $r"; fi
}
ext_case(){ # name | Zeilenindex der Auswahl | Anzahl Shift+Down | Zeilenindex des Zugs | erwartet...
  local name=$1 sel=$2 n=$3 dr=$4 i acts=(); shift 4
  g clean >/dev/null; sleep 1
  g click "$XL" "$(row "$sel")" >/dev/null; sleep 0.5
  for ((i=0; i<n; i++)); do acts+=("key:shift+Down" "wait:0.3"); done
  [ "$n" -gt 0 ] && vnc "${acts[@]}"
  sleep 0.5
  g bus-start >/dev/null
  g drag "$XL" "$(row "$dr")" "$DX" "$DY" 0.8 detour >/dev/null
  drop_menu
  shot "$name" || bad "$name: Screenshot fehlgeschlagen"
  check "$name" "$(exp "$@")"
  echo "      $(g bus-stop | tr '\n' ' ')"
}
ext_case 1-datei        2 0 2 test1.txt
ext_case 2-ordner       1 0 1 ordner1 ordner1/in.txt
ext_case 3-drei-dateien 2 2 3 test1.txt test2.txt test3.txt
ext_case 4-mischauswahl 1 4 3 ordner1 ordner1/in.txt test1.txt test2.txt test3.txt test4.txt

# 5: zwei Einzeldateien hintereinander in dasselbe Ziel-Fenster (VNC-Artefakt aus dem Spike: nur die erste Ablage kam an)
g clean >/dev/null; sleep 1
g click "$XL" "$(row 3)" >/dev/null; sleep 0.5
g drag "$XL" "$(row 3)" "$DX" "$DY" 0.8 detour >/dev/null; drop_menu
check "5a-einzeln-erste" "$(exp test2.txt)"
g click "$XL" "$(row 4)" >/dev/null; sleep 0.5
g drag "$XL" "$(row 4)" "$DX" "$DY" 0.8 detour >/dev/null; drop_menu
shot 5-zwei-einzeln || bad "5: Screenshot fehlgeschlagen"
check "5b-einzeln-zweite" "$(exp test2.txt test3.txt)"
r=$(g quelle-verify); grep -q 'quelle=ok' <<<"$r" && ok "Quelle unveraendert (nur kopiert, nichts verschoben)" || bad "Quelle veraendert: $r"

# --- Regression: interner Drag (Datei auf Ordner der anderen Pane) -------------------------------------------------
# Die rechte Pane zeigt das Home; 0-regr-ziel sortiert dort als erster Ordner (Zeile 1). Nach dem Ablegen erscheint
# der Kopierdialog (Sichtpruefung per Screenshot); Return bestaetigt ihn, danach muss die Datei im Ordner liegen.
g regr-clean >/dev/null
g click "$XL" "$(row 2)" >/dev/null; sleep 0.5
g drag "$XL" "$(row 2)" "$XR" "$(row 1)" 0.3 direct >/dev/null; sleep 1.5
shot 6-intern-dialog && look "interner Drag: Kopierdialog \"Copy\" mit Ziel .../0-regr-ziel im Screenshot $OUT/$VM-$SESS-6-intern-dialog.png ansehen" || bad "interner Drag: Screenshot fehlgeschlagen"
vnc "key:Return" "wait:2.5"
r=$(g regr-verify "test1.txt "); grep -q 'regr=ok' <<<"$r" && ok "interner Drag: Dialog erschien, nach Bestaetigung liegt test1.txt im Zielordner der anderen Pane" || bad "interner Drag: $r"
shot 7-intern-danach || true

# Umschalt vor dem Druecken gehalten = verschieben (Forgejo #182); test2.txt liegt danach nur noch im Ziel.
g click "$XL" "$(row 3)" >/dev/null; sleep 0.5
g shiftdrag "$XL" "$(row 3)" "$XR" "$(row 1)" >/dev/null; sleep 1.5
shot 8-shift-dialog || true
vnc "key:Return" "wait:2.5"
r=$(g moved test2.txt); grep -q 'moved=ok' <<<"$r" && ok "Umschalt vor dem Druecken: test2.txt wurde verschoben" || bad "Umschalt-Ziehen: $r"

# --- Aufraeumen und belegen ---------------------------------------------------------------------------------
g stop all | sed 's/^/      /'
if [ "${KEEP_VM:-0}" = 1 ]; then echo "      KEEP_VM=1: VM bleibt an"
else
  vm stop | tail -1
  st=$("$VMSH" "$VM" status </dev/null)
  grep -q 'gestoppt' <<<"$st" && ok "VM heruntergefahren: $st" || bad "VM laeuft noch: $st"
fi
echo "== $FAILS FAIL  (Screenshots in $OUT; mit SICHT markierte Zeilen nur von Hand pruefen)"; [ "$FAILS" -eq 0 ]
