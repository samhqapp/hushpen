#!/bin/zsh
# Last release step. Usage: zsh scripts/after-release.zsh <version> [hotfix reason]   such as: zsh scripts/after-release.zsh 2.6.0
# Pass the same hotfix reason as the release.yml dispatch when it skipped the 7-day wait.
# Run it after you dispatch release.yml for the tag. It waits (at most 60 minutes) until that workflow run succeeds
# and the GitHub release for the tag is public, then runs samhq_backend's publish-release.zsh in no-upload mode: it
# writes and pushes releases.json and the Homebrew cask, and waits until api.samhq.app serves the version.
# CI never pushes to the private samhq_backend, so this local step does it. A -rc.N tag is not published.
set -euo pipefail
setopt extended_glob
die() { print -u2 "after-release: $*"; exit 1 }
(( # == 1 || # == 2 )) || die "usage: <version> [hotfix reason]"
version=$1 repo=samhqapp/hushpen tag=v$1
hotfix=()
(( # == 2 )) && hotfix=(--hotfix "$2")
[[ $version == (#b)([0-9]##).([0-9]##).([0-9]##) ]] || { print "after-release: $version is a prerelease or not X.Y.Z; nothing to publish"; exit 0 }
build=$(( match[1] * 1000000 + match[2] * 1000 + match[3] ))  # Hushpen's formula, hushpen-core/src/update.rs
backend=${0:A:h:h:h}/samhq_backend
helper=$backend/scripts/publish-release.zsh
[[ -f $helper ]] || die "$helper is missing"
command -v gh >/dev/null || die "install the GitHub CLI"

deadline=$(( SECONDS + 3600 ))  # a full six-platform build took over 30 minutes on 2026-12-18
while :; do
  # The dispatch runs on a branch. Its run-name carries the requested tag.
  run=$(gh run list -R $repo --workflow release.yml --limit 100 --json displayTitle,status,conclusion \
    --jq "map(select(.displayTitle == \"Release $tag\")) | .[0] // empty | [.status, .conclusion] | @tsv")
  read -r state conclusion <<<"$run"
  if [[ $state == completed ]]; then
    [[ $conclusion == success ]] || die "the latest release.yml run for $tag ended with $conclusion"
    # Authenticated maintainers can see the draft before the manual publish step.
    published=$(gh release view "$tag" -R $repo --json tagName,isDraft,isPrerelease \
      --jq 'select(.isDraft == false and .isPrerelease == false) | .tagName')
    [[ $published == "$tag" ]] && break
  fi
  (( SECONDS < deadline )) || die "no finished release.yml run and $tag release within 60 minutes (last run: ${state:-none})"
  sleep 20
done

asset=Hushpen-$version-macos-arm64.zip  # the file the Homebrew cask downloads
sha=$(gh release download $tag -R $repo -p $asset -O - | shasum -a 256 | cut -d' ' -f1)
[[ $sha =~ ^[0-9a-f]{64}$ ]] || die "could not hash $asset from $tag"
zsh $helper $hotfix --no-upload --url https://github.com/$repo/releases/tag/$tag --sha256 $sha hushpen $version $build hushpen
