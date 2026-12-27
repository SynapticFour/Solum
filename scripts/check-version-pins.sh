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
[ "$bad" -eq 0 ] || exit 1
echo "all $seen version pins name the commit their tag points at"
