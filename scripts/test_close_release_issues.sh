#!/usr/bin/env bash
# Ausschließlich Trockenläufe, ohne Token und mit gesperrtem curl.
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
T=$(mktemp -d) || exit 1
trap 'rm -rf "$T"' EXIT
export HOME="$T" PATH="$T:$PATH"
printf '%s\n' '#!/usr/bin/env bash' 'touch "$HOME/network"; exit 1' >"$T/curl"
chmod +x "$T/curl"
FAIL=0
t() {
  if [[ $2 == "$3" ]]; then echo "ok    $1"
  else echo "FAIL  $1 (erwartet $2, war $3)"; FAIL=1; fi
}
run() { "$HERE/close-release-issues.sh" --dry-run "$@" >"$T/out" 2>"$T/err"; echo $?; }
base=http://tracker.invalid/api/v1/repos/dualfile_filemanager/dualfile
export DUALFILE_ISSUES_API=$base
t "Stabil" 0 "$(run dualfile v0.7.1 130 131)"
t "Kommentar, Schließen je Issue, zuletzt Meilenstein" "$(cat <<EXPECTED
GET $base/milestones?state=open&page=1
POST $base/issues/130/comments {"body":"in v0.7.1 veröffentlicht"}
PATCH $base/issues/130 {"state":"closed"}
POST $base/issues/131/comments {"body":"in v0.7.1 veröffentlicht"}
PATCH $base/issues/131 {"state":"closed"}
PATCH $base/milestones/<ID v0.7.1 oder 0.7.1> {"state":"closed"}
EXPECTED
)" "$(cat "$T/out")"
t "Vorabversion" 0 "$(run dualfile v1.2.3-4 132)"
t "Falsches Repo" 2 "$(run other v1.2.3 1)"
t "Keine Issues" 2 "$(run dualfile v1.2.3)"
t "Ungültige zweite Nummer" 2 "$(run dualfile v1.2.3 1 ../2)"
t "Alle Nummern vorab geprüft" "" "$(cat "$T/out")"
for version in v1.2 v1.2.3-rc1 v1.2.3-1-2 "v1.2.3; touch $T/x"; do
  t "Ungültige Version $version" 2 "$(run dualfile "$version" 1)"
done
t "Keine Nebenwirkung" no "$([[ -e $T/x || -e $T/network ]] && echo yes || echo no)"
exit "$FAIL"
