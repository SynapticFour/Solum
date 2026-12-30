#!/usr/bin/env bash
# Every <NAME>_REF in VERSIONS.lock must resolve to its <NAME>_SHA.
#
# Nothing but a person reads this file, so a tag and a revision that disagree would
# travel unnoticed into a release and make it unreproducible: the label says one
# version, the build takes another. That nearly happened once, when a pin was prepared
# from main and the tag landed one commit later.
set -euo pipefail
repo_of() {
  case "$1" in
    FERRUM) echo Ferrum ;;
    GA4GH_INFRA) echo ga4gh-infra ;;
    BRA) echo bioresearch-assistant ;;
    *) echo "" ;;
  esac
}
bad=0 seen=0
while IFS= read -r line; do
  case "$line" in
    \#*|"") continue ;;
    *_REF=*) ;;
    *) continue ;;
  esac
  name=${line%%_REF=*} ref=${line#*=}
  sha=$(grep "^${name}_SHA=" VERSIONS.lock | cut -d= -f2- || true)
  repo=$(repo_of "$name")
  if [ -z "$repo" ]; then echo "$name: no repository known for this pin"; bad=1; continue; fi
  if [ -z "$sha" ]; then echo "$name: ${name}_REF without ${name}_SHA"; bad=1; continue; fi
  seen=$((seen + 1))
  real=$(gh api "repos/SynapticFour/$repo/git/refs/tags/$ref" --jq .object.sha 2>/dev/null || true)
  if [ -z "$real" ]; then echo "$name: tag $ref does not exist in $repo"; bad=1; continue; fi
  # An annotated tag points at a tag object; follow it to the commit it names. A
  # lightweight tag points straight at the commit, and asking for a tag object then
  # answers 404 -- whose body gh prints to stdout, so taking any non-empty answer as a
  # sha compared a 40-hex pin against a line of JSON and reported drift that was not
  # there. BRA v0.2.21 is lightweight, which is how this surfaced. Accept a sha only
  # when it looks like one.
  deref=$(gh api "repos/SynapticFour/$repo/git/tags/$real" --jq .object.sha 2>/dev/null || true)
  case "$deref" in
    [0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f]*)
      [ "${#deref}" -eq 40 ] && real=$deref ;;
  esac
  if [ "$real" != "$sha" ]; then
    echo "$name: $ref is $real in $repo, but VERSIONS.lock pins $sha"; bad=1
  fi
done < VERSIONS.lock
# And this repo's own version, when a tag is being cut.
#
# [workspace.package].version sat at 0.1.5 while v0.1.6 was released, and at 0.1.7 while
# v0.1.8 was cut on 2026-12-30. The note that used to stand here said nothing in this
# repository answers with CARGO_PKG_VERSION, so no user was told a wrong number. That
# stopped being true: crates/core/src/main.rs and crates/sidecar/src/main.rs both carry
# `version` in their clap command, which clap fills from CARGO_PKG_VERSION, so
# `solum --version` and the sidecar would have printed 0.1.7 under a v0.1.8 release.
# Ferrum's every GA4GH service-info did the same for four releases, and ga4gh-infra's
# for two. One line bumped by hand is one line that gets forgotten -- and a comment
# saying it does not matter is one more thing to keep true.
if [ -n "${1:-}" ]; then
  want="${1#v}"
  got=$(sed -n '/^\[workspace.package\]/,/^\[/p' Cargo.toml \
        | sed -n 's/^version = "\(.*\)"$/\1/p' | head -1)
  if [ "$got" != "$want" ]; then
    echo "tag $1 wants version $want, [workspace.package] says $got"
    bad=1
  else
    echo "workspace version $got matches tag $1"
  fi
fi

[ "$bad" -eq 0 ] || exit 1
echo "all $seen version pins name the commit their tag points at"
