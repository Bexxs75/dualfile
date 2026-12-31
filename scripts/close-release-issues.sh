#!/usr/bin/env bash
# Erst nach erfolgreichem release-preflight.sh post ausführen.
set +x
set -euo pipefail

usage() {
  echo "Aufruf: $0 [--dry-run] dualfile vX.Y.Z[-N] <Nr>…" >&2
  exit 2
}

dry=false
if [[ ${1-} == --dry-run ]]; then dry=true; shift; fi
[[ $# -ge 3 && $1 == dualfile && $2 =~ ^v[0-9]+\.[0-9]+\.[0-9]+(-[0-9]+)?$ ]] || usage
tag=$2
shift 2
for issue in "$@"; do
  [[ $issue =~ ^[1-9][0-9]*$ ]] || usage
done

# API-Adresse des internen Issue-Trackers: nicht im Repo, sondern aus Umgebung oder lokaler Datei.
base=${DUALFILE_ISSUES_API:-$(cat "$HOME/.config/forgejo/dualfile-api" 2>/dev/null || true)}
[[ -n $base ]] || { echo "DUALFILE_ISSUES_API fehlt (oder ~/.config/forgejo/dualfile-api)" >&2; exit 1; }
request() {
  local method=$1 url=$base/$2
  if $dry; then
    echo "$method $url${3:+ $3}"
    return
  fi
  # Header über stdin, nie in der Argumentliste. Keine Antworttexte oder curlrc.
  local args=(-q -fsS -X "$method" -H @-)
  if [[ $# == 3 ]]; then
    args+=(-H 'Content-Type: application/json' --data "$3" -o /dev/null)
  fi
  printf 'Authorization: token %s\n' "$token" | curl "${args[@]}" "$url"
}

# Vor der ersten Änderung genau einen offenen Meilenstein ermitteln.
if $dry; then
  request GET 'milestones?state=open&page=1'
  milestone="<ID $tag oder ${tag#v}>"
else
  token=$(<"$HOME/.config/forgejo/claude-token")
  [[ -n $token && $token != *[[:space:]]* ]] || { echo "Ungültiges Token" >&2; exit 1; }
  milestone=
  for ((page=1; ; page++)); do
    data=$(request GET "milestones?state=open&page=$page")
    count=$(jq -er 'if type == "array" then length else error("Meilensteinliste erwartet") end' <<<"$data")
    if [[ $count == 0 ]]; then break; fi
    match=$(jq -r --arg tag "$tag" '.[] | select(.title == $tag or .title == ($tag | ltrimstr("v"))) | .id' <<<"$data")
    if [[ -n $match ]]; then
      [[ -z $milestone && $match =~ ^[1-9][0-9]*$ ]] || { echo "Meilenstein für $tag nicht eindeutig" >&2; exit 1; }
      milestone=$match
    fi
  done
  [[ -n $milestone ]] || { echo "Kein offener Meilenstein für $tag" >&2; exit 1; }
fi

for issue in "$@"; do
  request POST "issues/$issue/comments" "{\"body\":\"in $tag veröffentlicht\"}"
  request PATCH "issues/$issue" '{"state":"closed"}'
done
request PATCH "milestones/$milestone" '{"state":"closed"}'
