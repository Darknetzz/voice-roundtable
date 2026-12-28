#!/usr/bin/env bash
# Publishes what publish-dev.sh did on GitHub as the release `dev-rolling` on `origin` too: the files of dist/ in its
# package registry, linked from the release. Their addresses stay the same. An upload does not take the last one
# away: the project's cleanup policy there keeps the newest of each (Settings > Packages and registries).
set -euo pipefail
cd "$(dirname "$0")/../.."

tag=dev-rolling
origin=${ORIGIN:-https://gitlab.roste.org}
api=$origin/api/v4/projects/claude%2Fvoice-roundtable
[[ -n "${ORIGIN_TOKEN:-}" ]] || { echo "The CI variable ORIGIN_TOKEN is not set (see .gitlab-ci.yml)" >&2; exit 1; }
[[ -f release/notes.md ]] || { echo "Nothing was published on GitHub: nothing to do here"; exit 0; }
files=(dist/roundtable-dev-windows-x64.exe dist/roundtable-dev-linux-x64 dist/roundtable-dev-android.apk)
ls -l "${files[@]}"

# In a file, so that it is on no command line.
header=$(mktemp)
trap 'rm -f "$header"' EXIT
printf 'PRIVATE-TOKEN: %s\n' "$ORIGIN_TOKEN" >"$header"
# Prints the answer; what the server says is wrong is shown when it refuses.
ask() { curl -sS --fail-with-body --retry 3 -H "@$header" "$@"; }

scopes=$(ask "$origin/api/v4/personal_access_tokens/self" | jq -r '.scopes | join(" ")') || scopes=
[[ " $scopes " == *" api "* ]] || { echo "ORIGIN_TOKEN needs the scope api: make a new one (scripts/ci/set-variables.ps1)" >&2; exit 1; }

there=$(ask "$api/repository/tags/$tag" | jq -r .commit.id)
[[ "$there" == "$CI_COMMIT_SHA" ]] || { echo "$tag has moved on to ${there:0:7}: its own pipeline publishes"; exit 0; }

links='[]'
for file in "${files[@]}"; do
  name=$(basename "$file")
  url=$api/packages/generic/$tag/latest/$name
  ask --upload-file "$file" "$url" >/dev/null
  echo "$name is uploaded"
  links=$(jq -c --arg name "$name" --arg url "$url" '. + [{ name: $name, url: $url, link_type: "package" }]' <<<"$links")
done

# Made anew for each build, for its date. Deleting a release leaves its tag.
code=$(curl -sS -o /dev/null -w '%{http_code}' -H "@$header" -X DELETE "$api/releases/$tag")
[[ "$code" == 200 || "$code" == 404 ]] || { echo "The last release could not be deleted: $code" >&2; exit 1; }
jq -n --arg tag "$tag" --rawfile name release/name --rawfile notes release/notes.md --argjson links "$links" \
  '{ tag_name: $tag, name: ($name | rtrimstr("\n")), description: $notes, assets: { links: $links } }' |
  ask -X POST -H 'Content-Type: application/json' --data-binary @- "$api/releases" | jq -r '"\(._links.self) \(.released_at)"'
