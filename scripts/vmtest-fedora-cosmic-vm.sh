#!/usr/bin/env bash
# Steuert die Fedora-COSMIC-Atomic-VM mit denselben Befehlen wie vm.sh, damit vmtest-dualfile.sh sie nutzen kann:
#   VMSH=scripts/vmtest-fedora-cosmic-vm.sh bash scripts/vmtest-dualfile.sh fedora-cosmic <AppImage>
# Die VM (start.sh, hmp.py, vnc.py, id_vm, disk.qcow2) liegt auf Ahsoka in FEDORA_VM.
set -eu
NAME=$1; CMD=$2; shift 2
D=${FEDORA_VM:-/mnt/hdd/vms/fedora-cosmic}
OPT=(-i "$D/id_vm" -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o ConnectTimeout=10 -o LogLevel=ERROR)
running(){ [ -f "$D/qemu.pid" ] && kill -0 "$(cat "$D/qemu.pid")" 2>/dev/null; }
case "$CMD" in
  start) running || "$D/start.sh" 2>/dev/null; echo "$NAME: gestartet" ;;
  stop) if running; then "$D/hmp.py" system_powerdown; for _ in $(seq 1 30); do running || break; sleep 5; done; fi
        running && echo "$NAME: läuft noch" || echo "$NAME: gestoppt" ;;
  status) running && echo "$NAME: läuft" || echo "$NAME: gestoppt" ;;
  ssh) ssh -p 2227 "${OPT[@]}" tester@127.0.0.1 "$@" ;;
  scp) scp -P 2227 "${OPT[@]}" "$@" ;;
  shot) f=$(realpath -m -- "$1"); "$D/hmp.py" "screendump $f -f png"; sleep 1 ;;
  vnc) for a in "$@"; do case "$a" in
         shot:*) sleep 1; "$0" "$NAME" shot "${a#shot:}" ;;   # QEMU-Bildschirmfoto: richtige Farben (vnc.py vertauscht R/B)
         *) python3 -I "$D/vnc.py" 127.0.0.1 5907 "$a" ;;
       esac; done ;;
  *) echo "unbekannter Befehl: $CMD" >&2; exit 2 ;;
esac
