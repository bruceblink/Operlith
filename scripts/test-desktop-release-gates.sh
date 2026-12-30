#!/usr/bin/env bash
set -euo pipefail
scripts_dir=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

# Use a local Git repository and a deterministic gh stub; never contact GitHub.
git init -q "$tmp/repo"
cd "$tmp/repo"
git config user.name 'release fixture'
git config user.email 'fixture@example.invalid'
printf '[workspace.package]\nversion = "0.10.0"\n' >Cargo.toml
printf '# Changelog\n\n## [0.10.0]\n\n### Improvements\n\n- Old.\n' >CHANGELOG.md
git add .
git commit -qm 'chore: fixture baseline'
git tag -a v0.10.0 -m fixture
printf '[workspace.package]\nversion = "0.11.0"\n' >Cargo.toml
printf '# Changelog\n\n## [0.11.0] - 待发布\n\nPreparation only.\n\n### Improvements\n\n- Curated fixture notes.\n\n## [0.10.0]\n\n### Improvements\n\n- Old.\n' >CHANGELOG.md
git add .
git commit -qm 'feat: fixture'
sha=$(git rev-parse HEAD)
export FIXTURE_SHA="$sha"
export FIXTURE_REPO=fixture/repo
mkdir "$tmp/bin"
cat >"$tmp/bin/gh" <<'MOCK'
#!/usr/bin/env bash
set -euo pipefail
case "$*" in
  *git/ref/heads/main*) printf '%s\n' "${FIXTURE_MAIN:-$FIXTURE_SHA}" ;;
  *git/matching-refs/tags/*) printf '%s\n' "${FIXTURE_TAGS:-[]}" ;;
  *releases\?*) printf '%s' "${FIXTURE_RELEASES:-}" ;;
  *actions/workflows/desktop-ci.yml/runs*)
    jq -n --arg sha "${FIXTURE_RUN_SHA:-$FIXTURE_SHA}" --arg repo "$FIXTURE_REPO" \
      --arg event "${FIXTURE_EVENT:-workflow_dispatch}" --arg conclusion "${FIXTURE_CONCLUSION:-success}" \
      '{workflow_runs:[{head_sha:$sha,head_branch:"main",head_repository:{full_name:$repo},conclusion:$conclusion,event:$event,id:123}]}'
    ;;
  *actions/runs/123/artifacts*)
    jq -n --arg sha "${FIXTURE_ARTIFACT_SHA:-$FIXTURE_SHA}" --arg missing "${FIXTURE_MISSING:-}" \
      --arg expired "${FIXTURE_EXPIRED:-}" --arg empty "${FIXTURE_EMPTY:-}" \
      '{artifacts:[["linux","macos","windows"][] | select(. != $missing) | . as $platform |
       {name:("operlith-"+$platform+"-"+$sha),expired:($platform == $expired),
        size_in_bytes:(if $platform == $empty then 0 else 100 end)}]}'
    ;;
  *) echo "Unexpected gh call: $*" >&2; exit 1 ;;
esac
MOCK
chmod +x "$tmp/bin/gh"
export PATH="$tmp/bin:$PATH"
selector="$scripts_dir/find-desktop-ci-artifacts.sh"
evidence="$tmp/evidence"
expect_failure() {
    if "$@" >"$tmp/negative.log" 2>&1; then
        printf 'Expected failure: %s\n' "$*" >&2
        exit 1
    fi
}
bash "$selector" --pre-tag v0.11.0 "$sha" "$FIXTURE_REPO" "$evidence"
grep -Fxq "run_id=123" "$evidence"
grep -Fxq "commit=$sha" "$evidence"
expect_failure bash "$selector" --pre-tag v0.11.0 "$sha" "$FIXTURE_REPO" "$evidence"
expect_failure bash "$selector" --pre-tag v0.10.0 "$sha" "$FIXTURE_REPO" "$tmp/rejected"
FIXTURE_MAIN=0000000000000000000000000000000000000000 expect_failure bash "$selector" --pre-tag v0.11.0 "$sha" "$FIXTURE_REPO" "$tmp/rejected"
FIXTURE_TAGS='[{"ref":"refs/tags/v0.11.0"}]' expect_failure bash "$selector" --pre-tag v0.11.0 "$sha" "$FIXTURE_REPO" "$tmp/rejected"
FIXTURE_RELEASES=v0.11.0 expect_failure bash "$selector" --pre-tag v0.11.0 "$sha" "$FIXTURE_REPO" "$tmp/rejected"
FIXTURE_MISSING=macos expect_failure bash "$selector" --pre-tag v0.11.0 "$sha" "$FIXTURE_REPO" "$tmp/rejected"
# Local macOS packaging accepts only a successful dispatch with both remote packages.
FIXTURE_MISSING=macos bash "$selector" --local-macos --pre-tag v0.11.0 "$sha" "$FIXTURE_REPO" "$tmp/local-evidence"
grep -Fxq "run_id=123" "$tmp/local-evidence"
grep -Fxq "commit=$sha" "$tmp/local-evidence"
FIXTURE_MISSING=macos bash "$selector" --pre-tag --local-macos v0.11.0 "$sha" "$FIXTURE_REPO" "$tmp/local-reversed"
FIXTURE_MISSING=linux expect_failure bash "$selector" --local-macos --pre-tag v0.11.0 "$sha" "$FIXTURE_REPO" "$tmp/rejected"
FIXTURE_MISSING=windows expect_failure bash "$selector" --local-macos --pre-tag v0.11.0 "$sha" "$FIXTURE_REPO" "$tmp/rejected"
FIXTURE_EXPIRED=linux expect_failure bash "$selector" --local-macos --pre-tag v0.11.0 "$sha" "$FIXTURE_REPO" "$tmp/rejected"
FIXTURE_EMPTY=windows expect_failure bash "$selector" --local-macos --pre-tag v0.11.0 "$sha" "$FIXTURE_REPO" "$tmp/rejected"
FIXTURE_EVENT=push expect_failure bash "$selector" --local-macos --pre-tag v0.11.0 "$sha" "$FIXTURE_REPO" "$tmp/rejected"
FIXTURE_CONCLUSION=failure expect_failure bash "$selector" --local-macos --pre-tag v0.11.0 "$sha" "$FIXTURE_REPO" "$tmp/rejected"
FIXTURE_RUN_SHA=0000000000000000000000000000000000000000 expect_failure bash "$selector" --local-macos --pre-tag v0.11.0 "$sha" "$FIXTURE_REPO" "$tmp/rejected"
FIXTURE_ARTIFACT_SHA=0000000000000000000000000000000000000000 expect_failure bash "$selector" --local-macos --pre-tag v0.11.0 "$sha" "$FIXTURE_REPO" "$tmp/rejected"
[[ ! -e "$tmp/rejected" ]]
git tag -a v0.11.0 -m fixture "$sha"
bash "$selector" v0.11.0 "$FIXTURE_REPO" "$tmp/post-tag"
FIXTURE_MISSING=macos bash "$selector" --local-macos v0.11.0 "$FIXTURE_REPO" "$tmp/local-post-tag"
bash "$scripts_dir/generate-release-notes.sh" v0.11.0 "$FIXTURE_REPO" "$tmp/notes"
grep -Fq 'Curated fixture notes.' "$tmp/notes"
grep -Fq 'v0.10.0...v0.11.0' "$tmp/notes"
if grep -Fq -- '- Old.' "$tmp/notes" || grep -Fq 'Preparation only.' "$tmp/notes"; then
    echo 'Release notes contain historical or preparation-only content.' >&2
    exit 1
fi
git tag v0.11.1 "$sha"
expect_failure bash "$selector" v0.11.1 "$FIXTURE_REPO" "$tmp/rejected"
expect_failure bash "$scripts_dir/generate-release-notes.sh" v0.11.1 "$FIXTURE_REPO" "$tmp/notes-missing"

# Verify draft/public state and all six expected assets, and reject a wrong digest.
assets=()
records='[]'
for name in operlith.exe operlith.dmg operlith.deb operlith.AppImage SHA256SUMS.txt update-manifest.json; do
    printf 'fixture %s\n' "$name" >"$name"
    assets+=("$name")
    read -r digest _ < <(shasum -a 256 "$name")
    size=$(wc -c < "$name" | tr -d '[:space:]')
    records=$(jq -c --arg name "$name" --arg digest "sha256:$digest" --argjson size "$size" \
      '. + [{name:$name,digest:$digest,size:$size,state:"uploaded"}]' <<<"$records")
done
jq -n --argjson assets "$records" '{tag_name:"v0.11.0",draft:true,prerelease:false,published_at:null,assets:$assets}' >"$tmp/draft"
verify="$scripts_dir/verify-desktop-release-assets.sh"
bash "$verify" "$tmp/draft" v0.11.0 true "${assets[@]}"
expect_failure bash "$verify" "$tmp/draft" v0.11.0 false "${assets[@]}"
jq '.draft=false | .published_at="2026-12-13T00:00:00Z"' "$tmp/draft" >"$tmp/public"
bash "$verify" "$tmp/public" v0.11.0 false "${assets[@]}"
jq '.assets[0].digest="sha256:wrong"' "$tmp/draft" >"$tmp/bad"
expect_failure bash "$verify" "$tmp/bad" v0.11.0 true "${assets[@]}"
jq '.assets[0].size=0' "$tmp/draft" >"$tmp/bad"
expect_failure bash "$verify" "$tmp/bad" v0.11.0 true "${assets[@]}"
jq '.assets[0].name="unexpected"' "$tmp/draft" >"$tmp/bad"
expect_failure bash "$verify" "$tmp/bad" v0.11.0 true "${assets[@]}"
echo 'Desktop release gate fixtures passed.'
