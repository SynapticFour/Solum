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
  # an annotated tag points at a tag object; follow it to the commit it names
  deref=$(gh api "repos/SynapticFour/$repo/git/tags/$real" --jq .object.sha 2>/dev/null || true)
  [ -n "$deref" ] && real=$deref
  if [ "$real" != "$sha" ]; then
    echo "$name: $ref is $real in $repo, but VERSIONS.lock pins $sha"; bad=1
  fi
done < VERSIONS.lock
# And this repo's own version, when a tag is being cut.
#
# [workspace.package].version sat at 0.1.5 while v0.1.6 was released. Nothing here
# answers with CARGO_PKG_VERSION so no user was told a wrong number -- but Ferrum's
# every GA4GH service-info did exactly that for four releases, because the same line
# was left behind there. One line bumped by hand is one line that gets forgotten.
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
