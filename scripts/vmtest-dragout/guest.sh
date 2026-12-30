#!/bin/bash
# Gast-Hilfsskript fuer scripts/vmtest-dragout.sh (laeuft IN der Test-VM, nicht auf dem Host).
# Aufruf: bash ~/dragout/guest.sh <Befehl> [Argumente]; ein Schritt je Aufruf, die Ausgabe ist das Ergebnis.
# Befehle: info keyring warmup prep rules target dualfile tile click drag clean verify regr-clean regr-verify quelle-verify
#          bus-start bus-stop shiftdrag moved stop
set -u
D=$HOME/dragout            # Arbeitsordner im Gast (Binary, uinput-Dienst, Logs)
Q=$HOME/quelle             # Testbaum (Quelle): test1-4.txt, ordner1/in.txt
Z=$HOME/ziel               # Zielordner des Dateimanagers (Dolphin/Nautilus), mit Platzhalterdatei
R=$HOME/0-regr-ziel        # Ziel des internen Drags (sortiert in der rechten Pane ganz nach oben)
SB=$D/sandbox              # leerer XDG-Ordner fuer Dualfile (nie gegen echte Daten)
export XDG_RUNTIME_DIR=/run/user/1000 DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus

# Sitzungsumgebung (wie scripts/vmtest-dualfile.sh): GNOME/Wayland, KDE/Wayland oder X11.
unset WAYLAND_DISPLAY
if [ -S "$XDG_RUNTIME_DIR/wayland-0" ]; then
  SESS=wayland; export WAYLAND_DISPLAY=wayland-0 XDG_SESSION_TYPE=wayland
  MUTTER_AUTH=$(ls "$XDG_RUNTIME_DIR"/.mutter-Xwaylandauth.* 2>/dev/null | head -1)
  if [ -n "$MUTTER_AUTH" ]; then export DISPLAY=:0 XAUTHORITY=$MUTTER_AUTH
  else export DISPLAY=:1 XAUTHORITY=$(ls "$XDG_RUNTIME_DIR"/xauth_* 2>/dev/null | head -1); fi
else
  SESS=x11; export DISPLAY=:0 XDG_SESSION_TYPE=x11
fi
if pgrep -x gnome-shell >/dev/null; then DE=gnome; export XDG_CURRENT_DESKTOP=ubuntu:GNOME
else DE=kde; export XDG_CURRENT_DESKTOP=KDE; fi
dfenv(){ export XDG_DATA_HOME=$SB/data XDG_CONFIG_HOME=$SB/config XDG_CACHE_HOME=$SB/cache; }   # nur fuer Dualfile, nicht fuer Dateimanager/gsettings

# Zeigerbedienung: Wayland ueber den uinput-Dienst (uind.py), X11 ueber XTEST (xdotool); uinput loest
# unter X11 in WebKit keinen Drag aus (Spike-Bericht).
pclick(){ # X Y
  if [ "$SESS" = wayland ]; then python3 "$D/uin.py" "click $1 $2" >/dev/null
  else xdotool mousemove "$1" "$2"; sleep 0.3; xdotool mousedown 1; sleep 0.1; xdotool mouseup 1; fi; }
xmove(){ # x1 y1 x2 y2 [Schritte]: in kleinen Schritten gleiten (XTEST)
  local x1=$1 y1=$2 x2=$3 y2=$4 n=${5:-25} i
  for i in $(seq 1 "$n"); do xdotool mousemove $((x1+(x2-x1)*i/n)) $((y1+(y2-y1)*i/n)); sleep 0.02; done; }
pdrag(){ # X1 Y1 X2 Y2 HOLD MODE (detour = ueber y=100, direct = geradeaus)
  local x1=$1 y1=$2 x2=$3 y2=$4 hold=$5 mode=$6
  if [ "$SESS" = wayland ]; then
    if [ "$mode" = detour ]; then
      python3 "$D/uin.py" "m $x1 $y1" "s 0.3" "d" "s 0.25" "g $((x1+12)) $((y1+4))" "g $x1 100" "g $x2 100" "g $x2 $y2" "s $hold" "u" "s 0.4" >/dev/null
    else
      python3 "$D/uin.py" "drag $x1 $y1 $x2 $y2 $hold" >/dev/null
    fi
  else
    xdotool mousemove "$x1" "$y1"; sleep 0.3; xdotool mousedown 1; sleep 0.25
    xmove "$x1" "$y1" $((x1+15)) $((y1+5)) 6
    if [ "$mode" = detour ]; then
      xmove $((x1+15)) $((y1+5)) "$x1" 100 20; xmove "$x1" 100 "$x2" 100 30; xmove "$x2" 100 "$x2" "$y2" 25
    else
      xmove $((x1+15)) $((y1+5)) "$x2" "$y2" 40
    fi
    sleep "$hold"; xdotool mouseup 1; sleep 1
  fi; }

pids(){ pgrep -x "$1" | tr '\n' ' '; }
lsq(){ (cd "$1" && find . -mindepth 1 | sed 's|^\./||' | LC_ALL=C sort | tr '\n' ' '); }

case "${1:-}" in
  keyring) pgrep -f gcr-prompter >/dev/null && echo "dialog=1" || echo "dialog=0" ;;
  info) echo "session=$SESS de=$DE display=$DISPLAY" ;;
  prep)
    # Altes Flatpak-Dualfile (Autostart der VM) haelt sonst die Single-Instance: beenden, Autostart beiseite.
    flatpak kill com.dualfileapp.Dualfile >/dev/null 2>&1
    mkdir -p "$HOME/.config/autostart.vmtest-aus"
    for f in "$HOME"/.config/autostart/*[Dd]ualfile*.desktop; do [ -e "$f" ] && mv -f "$f" "$HOME/.config/autostart.vmtest-aus/"; done
    pkill -9 -x dualfile; pkill -x dolphin; pkill -x nautilus; pkill -f "$D/uind.py"; sleep 2
    rm -rf "$SB" "$Q" "$Z" "$R"; mkdir -p "$SB" "$Q/ordner1" "$Z" "$R"
    for n in 1 2 3 4; do echo "testdatei $n" > "$Q/test$n.txt"; done
    echo "in ordner" > "$Q/ordner1/in.txt"
    for f in test1.txt test2.txt test3.txt test4.txt ordner1; do rm -rf "$HOME/Desktop/$f"; done   # Reste eines Fehlabwurfs auf den Desktop
    echo "platzhalter" > "$Z/_platzhalter.txt"    # Dolphin nimmt in einem leeren Ordner nichts an
    if [ "$SESS" = wayland ]; then
      # /dev/uinput gehoert root: Zugriff fuer den Testnutzer per ACL; ein von root angelegter Socket waere
      # fuer ihn nicht schreibbar (daher selbst starten und zur Sicherheit chmod 666).
      sudo setfacl -m u:tester:rw /dev/uinput; sudo rm -f /tmp/uind.sock
      nohup python3 "$D/uind.py" >"$D/uind.log" 2>&1 </dev/null & disown
      for _ in 1 2 3 4 5 6 7 8; do [ -S /tmp/uind.sock ] && break; sleep 1; done
      sudo chmod 666 /tmp/uind.sock
      [ -w /tmp/uind.sock ] && echo "uinput=ok" || echo "uinput=FEHLT"
    fi
    echo "prep=ok" ;;
  target) # Dateimanager als Ziel auf ~/ziel
    if [ "$DE" = gnome ]; then   # Fenstergroesse von Nautilus (Wayland: maximiert/Groesse nur so beeinflussbar); alter Wert wird gemerkt
      [ -f "$D/nautilus-size.orig" ] || gsettings get org.gnome.nautilus.window-state initial-size >"$D/nautilus-size.orig" 2>/dev/null
      gsettings set org.gnome.nautilus.window-state initial-size '(1700, 900)'; gsettings set org.gnome.nautilus.window-state maximized false
    fi
    if [ "$DE" = kde ]; then nohup dolphin --new-window "$Z" >"$D/target.log" 2>&1 </dev/null & disown; T=dolphin
    else nohup nautilus --new-window "$Z" >"$D/target.log" 2>&1 </dev/null & disown; T=nautilus; fi
    for _ in $(seq 1 40); do [ -n "$(pids $T)" ] && break; sleep 1; done   # Kaltstart kann dauern
    sleep "${2:-6}"; echo "target=$T pids=[$(pids $T)]" ;;
  dualfile) # dualfile [Sekunden]: Binary oder AppImage, Arbeitsordner ~/quelle, quelle als Tab in der linken Pane
    dfenv; cd "$Q" || exit 1
    if [ -f "$D/dualfile.AppImage" ]; then chmod +x "$D/dualfile.AppImage"; nohup "$D/dualfile.AppImage" --appimage-extract-and-run "$Q" >"$D/df.log" 2>&1 </dev/null & disown
    else chmod +x "$D/dualfile"; nohup "$D/dualfile" "$Q" >"$D/df.log" 2>&1 </dev/null & disown; fi
    sleep "${2:-10}"; echo "pids=[$(pids dualfile)]" ;;
  rules) # KDE/Wayland: Fenster per KWin-Regel platzieren (Wayland-Fenster lassen sich von aussen nicht verschieben)
    [ "$DE" = kde ] && [ "$SESS" = wayland ] || { echo "rules=nicht-noetig"; exit 0; }
    cp -n "$HOME/.config/kwinrulesrc" "$D/kwinrulesrc.orig" 2>/dev/null
    cat >"$HOME/.config/kwinrulesrc" <<'RULES'
[General]
count=2
rules=vmtest-dualfile,vmtest-dolphin

[vmtest-dualfile]
Description=vmtest-dragout Dualfile links
wmclass=dualfile
wmclasscomplete=false
wmclassmatch=2
position=0,0
positionrule=2
size=940,960
sizerule=2

[vmtest-dolphin]
Description=vmtest-dragout Dolphin rechts
wmclass=dolphin
wmclasscomplete=false
wmclassmatch=2
position=970,0
positionrule=2
size=940,960
sizerule=2
RULES
    gdbus call --session --dest org.kde.KWin --object-path /KWin --method org.kde.KWin.reconfigure >/dev/null 2>&1 || qdbus org.kde.KWin /KWin reconfigure >/dev/null 2>&1
    sleep 1; echo "rules=ok" ;;
  tile) # X11: Dualfile links, Ziel rechts (Wayland: Kacheln per Super+Pfeil vom Host)
    [ "$SESS" = x11 ] || { echo "tile=wayland-per-taste"; exit 0; }
    DW=$(xdotool search --onlyvisible --name '^Dualfile' | head -1)
    if [ "$DE" = kde ]; then TW=$(xdotool search --onlyvisible --class dolphin | head -1); else TW=$(xdotool search --onlyvisible --class nautilus | head -1); fi
    [ -n "$DW" ] && [ -n "$TW" ] || { echo "tile=FEHLT dw=$DW tw=$TW"; exit 0; }
    if [ "$DE" = kde ]; then
      xdotool windowsize "$DW" 940 960; xdotool windowmove "$DW" 0 0
      xdotool windowsize "$TW" 940 960; xdotool windowmove "$TW" 970 0
    else   # GNOME: wie die versetzte Stapelung unter Wayland (siehe vmtest-dragout.sh)
      xdotool windowsize "$TW" 1700 900; xdotool windowmove "$TW" 66 32
      xdotool windowsize "$DW" 1280 798; xdotool windowmove "$DW" 116 82
    fi
    xdotool windowactivate "$DW" 2>/dev/null; sleep 1; echo "tile=ok" ;;
  click) pclick "$2" "$3" ;;
  drag) pdrag "$2" "$3" "$4" "$5" "${6:-0.8}" "${7:-detour}" ;;
  shiftdrag) # shiftdrag X1 Y1 X2 Y2: Umschalt schon VOR dem Druecken halten (Forgejo #182)
    if [ "$SESS" = wayland ]; then python3 "$D/uin.py" "K 1" "s 0.3" >/dev/null; else xdotool keydown shift; fi
    pdrag "$2" "$3" "$4" "$5" 0.3 direct
    if [ "$SESS" = wayland ]; then python3 "$D/uin.py" "K 0" >/dev/null; else xdotool keyup shift; fi ;;
  moved) [ ! -e "$Q/$2" ] && [ -f "$R/$2" ] && echo "moved=ok" || echo "moved=BAD" ;;
  clean) find "$Z" -mindepth 1 -depth -not -name _platzhalter.txt -delete; echo "clean=ok" ;;
  verify) # verify "<erwartete Liste, sortiert, durch Leerzeichen getrennt>": Soll/Ist und Inhaltsvergleich mit der Quelle
    want="$2"; got=$(lsq "$Z"); bad=""
    for f in $(cd "$Z" && find . -type f -not -name _platzhalter.txt | sed 's|^\./||'); do cmp -s "$Z/$f" "$Q/$f" || bad="$bad $f"; done
    [ "$got" = "$want" ] && echo "list=ok" || echo "list=BAD soll=[$want] ist=[$got]"
    [ -z "$bad" ] && echo "content=ok" || echo "content=BAD ($bad)" ;;
  quelle-verify) got=$(lsq "$Q"); want="ordner1 ordner1/in.txt test1.txt test2.txt test3.txt test4.txt "
    [ "$got" = "$want" ] && echo "quelle=ok" || echo "quelle=BAD ist=[$got]" ;;
  regr-clean) find "$R" -mindepth 1 -delete; echo "regr-clean=ok" ;;
  regr-verify) got=$(lsq "$R"); [ "$got" = "$2" ] && echo "regr=ok [$got]" || echo "regr=BAD soll=[$2] ist=[$got]" ;;
  bus-start) : >"$D/bus.log"; (nohup busctl --user monitor --match "interface=org.freedesktop.portal.FileTransfer" >"$D/bus.log" 2>&1 </dev/null &); sleep 1; echo "bus=ok" ;;
  bus-stop) sleep 1; pkill -x busctl; echo "portal: $(grep -o 'Member=[A-Za-z]*' "$D/bus.log" | sort | uniq -c | tr '\n' ' ')" ;;
  stop) if [ "${2:-}" = all ] && [ -s "$D/nautilus-size.orig" ]; then gsettings set org.gnome.nautilus.window-state initial-size "$(cat "$D/nautilus-size.orig")"; rm -f "$D/nautilus-size.orig"; fi
        if [ -f "$D/kwinrulesrc.orig" ]; then cp "$D/kwinrulesrc.orig" "$HOME/.config/kwinrulesrc"; rm -f "$D/kwinrulesrc.orig"
          gdbus call --session --dest org.kde.KWin --object-path /KWin --method org.kde.KWin.reconfigure >/dev/null 2>&1; fi
        pkill -x dualfile; pkill -x dolphin; pkill -x nautilus; [ "${2:-}" = all ] && pkill -f "$D/uind.py"; sleep 1
        echo "stop: dualfile=[$(pids dualfile)] dolphin=[$(pids dolphin)] nautilus=[$(pids nautilus)]" ;;
  warmup) # Erststart mit leerem XDG-Ordner (autostart_prompted, Neuigkeiten-Fenster, Einstellungs-Meldung)
    pkill -9 -x dualfile; sleep 1
    dfenv; mkdir -p "$SB/config/dualfile"; echo '{"start_menu_prompted":true,"autostart_prompted":true}' >"$SB/config/dualfile/settings.json"
    cd "$Q" || exit 1
    if [ -f "$D/dualfile.AppImage" ]; then chmod +x "$D/dualfile.AppImage"; nohup "$D/dualfile.AppImage" --appimage-extract-and-run >"$D/df-warm.log" 2>&1 </dev/null & disown
    else chmod +x "$D/dualfile"; nohup "$D/dualfile" >"$D/df-warm.log" 2>&1 </dev/null & disown; fi
    sleep "${2:-12}"; echo "pids=[$(pids dualfile)]" ;;
  *) echo "unbekannter Befehl: ${1:-}"; exit 2 ;;
esac
