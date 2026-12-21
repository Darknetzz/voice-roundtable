#!/usr/bin/env bash
# Puts the files of dist/ on the `dev-rolling` pre-release on GitHub in place of those there, and
# moves its tag to this commit: on GitHub first, then on GitLab, so the mirror finds both the same.
# The apps update themselves from it (src/update.rs, Update.kt): they go by the tag, the names of the
# files and the time of the tag's commit, and show the title as the version and the notes from
# "## Since" on.
set -euo pipefail
cd "$(dirname "$0")/../.."

tag=dev-rolling
sha=$CI_COMMIT_SHA
short=${sha:0:7}
[[ -n "${GH_TOKEN:-}" ]] || { echo "The CI variable GH_TOKEN is not set (see .gitlab-ci.yml)" >&2; exit 1; }
files=(dist/roundtable-dev-windows-x64.exe dist/roundtable-dev-android.apk)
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
notes=$(mktemp)
{
  echo "The latest build of \`dev\`, replaced with every change. It may be broken; the versions are under [Releases](https://github.com/$GH_REPO/releases/latest)."
  echo
  echo "Commit [\`$short\`](https://github.com/$GH_REPO/commit/$sha), built $(date -u '+%Y-%m-%d %H:%M') UTC. The app says it is $version, and that commit on its About page."
  echo
  echo "## Since $version"
  sed -n '/^## \[Unreleased\]/,/^## \[[0-9]/{/^## /d;p}' CHANGELOG.md
} >"$notes"

about=(--title "$version-dev+$short" --notes-file "$notes" --prerelease)
if gh release view "$tag" >/dev/null 2>&1; then
  gh release upload "$tag" "${files[@]}" --clobber
  gh api -X PATCH "repos/$GH_REPO/git/refs/tags/$tag" -f sha="$sha" -F force=true --jq .object.sha
  gh release edit "$tag" "${about[@]}"
else
  gh release create "$tag" --target "$sha" --latest=false "${about[@]}" "${files[@]}"
fi

git push --quiet --force "https://gitlab-ci-token:$CI_JOB_TOKEN@$CI_SERVER_HOST/$CI_PROJECT_PATH.git" "$sha:refs/tags/$tag"
echo "$tag is at $short"
