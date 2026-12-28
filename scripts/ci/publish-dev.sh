#!/usr/bin/env bash
# Publishes the files of dist/ as the `dev-rolling` pre-release on GitHub in place of the one there, and
# moves its tag to this commit: on GitHub first, then on `origin`, so its mirrors find both the same.
# The apps update themselves from it (src/update.rs, Update.kt): they go by the tag, the names of the
# files and the time of the tag's commit, and show the title as the version and the notes from
# "## Since" on.
set -euo pipefail
cd "$(dirname "$0")/../.."

tag=dev-rolling
origin=gitlab.roste.org/claude/voice-roundtable.git
sha=$CI_COMMIT_SHA
short=${sha:0:7}
[[ -n "${GH_TOKEN:-}" ]] || { echo "The CI variable GH_TOKEN is not set (see .gitlab-ci.yml)" >&2; exit 1; }
[[ -n "${ORIGIN_TOKEN:-}" ]] || { echo "The CI variable ORIGIN_TOKEN is not set (see .gitlab-ci.yml)" >&2; exit 1; }
files=(dist/roundtable-dev-windows-x64.exe dist/roundtable-dev-linux-x64 dist/roundtable-dev-android.apk)
ls -l "${files[@]}"

# GitHub gets the commit from GitLab's mirror, which can take some minutes.
deadline=$((SECONDS + 900))
while true; do
  there=$(gh api "repos/$GH_REPO/commits/dev" --jq .sha 2>/dev/null || true)
  [[ "$there" == "$sha" ]] && break
  if [[ -n "$there" && "$(gh api "repos/$GH_REPO/compare/$sha...$there" --jq .status 2>/dev/null || true)" == ahead ]]; then
    echo "dev has moved on to ${there:0:7}: its own pipeline publishes"
    exit 0
  fi
  ((SECONDS < deadline)) || { echo "$short has not reached GitHub: look at the mirror" >&2; exit 1; }
  sleep 10
done

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
news=$(sed -n '/^## \[Unreleased\]/,/^## \[[0-9]/{/^## /d;p}' CHANGELOG.md)
if ! grep -q '^- ' <<<"$news"; then
  # Nothing in the changelog: the commits since the version, newest first. GitHub knows them, this clone may not.
  news=$(gh api "repos/$GH_REPO/compare/v$version...$sha" \
    --jq '.commits | reverse | .[] | "- " + (.commit.message | split("\n")[0])') || news=
  news=$'\n'"${news:-Nothing is noted.}"
fi
notes=$(mktemp)
{
  echo "The latest build of \`dev\`, replaced with every change. It may be broken; the versions are under [Releases](https://github.com/$GH_REPO/releases/latest)."
  echo
  echo "Commit [\`$short\`](https://github.com/$GH_REPO/commit/$sha), built $(date -u '+%Y-%m-%d %H:%M') UTC. The app says it is $version, and that commit on its About page."
  echo
  echo "## Since $version"
  echo "$news"
} >"$notes"

# A release of its own for each build: GitHub never changes the date of one that is out. It is a draft until
# its files are there, so a failed upload leaves the last build as it was. By id, since the tag names both.
releases=repos/$GH_REPO/releases
old=$(gh api --paginate "$releases?per_page=100" --jq ".[] | select(.tag_name == \"$tag\") | .id")
id=$(gh api -X POST "$releases" -f tag_name="$tag" -f target_commitish="$sha" -f name="$version-dev+$short" \
  -F body=@"$notes" -F draft=true -F prerelease=true --jq .id)
for file in "${files[@]}"; do
  gh api -X POST "https://uploads.github.com/$releases/$id/assets?name=$(basename "$file")" \
    -H "Content-Type: application/octet-stream" --input "$file" --jq '"\(.name) \(.digest)"'
done

for each in $old; do gh api -X DELETE "$releases/$each"; done
# Without a tag yet, publishing makes it.
if gh api "repos/$GH_REPO/git/ref/tags/$tag" >/dev/null 2>&1; then
  gh api -X PATCH "repos/$GH_REPO/git/refs/tags/$tag" -f sha="$sha" -F force=true --jq .object.sha
fi
gh api -X PATCH "$releases/$id" -F draft=false -F prerelease=true -f make_latest=false --jq '"\(.html_url) \(.published_at)"'

# Not here: `origin` mirrors its tags to this GitLab and to GitHub, over what is there.
git push --quiet --force "https://ci:$ORIGIN_TOKEN@$origin" "$sha:refs/tags/$tag"
echo "$tag is at $short"

# For publish-origin.sh, which puts the same release there.
mkdir -p release
cp "$notes" release/notes.md
echo "$version-dev+$short" >release/name
