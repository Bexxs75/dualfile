#!/usr/bin/env bash
# Nur die Sitzungsabfragen laden. Keine VM starten oder kontaktieren.
set -eu
script=$(dirname "$0")/vmtest-dragout.sh
source <(sed -n '/^seat_session(){/,/^}/p; /^cur(){/p; /^active(){/p' "$script")

vm(){
  case "$1" in
    status) echo "Sitzung: Type=tty State=active" ;;
    ssh) bash -c "$2" ;;
    *) return 1 ;;
  esac
}
loginctl(){
  case "$*" in
    "show-seat seat0 -p ActiveSession --value") echo 7 ;;
    "show-session 7 -p Name --value") echo tester ;;
    "show-session 7 -p Type -p State") printf 'Type=wayland\nState=%s\n' "$STATE" ;;
    *) return 1 ;;
  esac
}
export -f loginctl
export STATE=online
[ "$(cur)" = wayland ]
if active; then exit 1; fi
STATE=active
active
