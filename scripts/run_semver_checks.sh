#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BASELINE_FILE="${ROOT}/docs/api/semver-baseline.txt"
PRINT_PLAN=false

while [[ $# -gt 0 ]]; do
  case "$1" in
    --print-plan)
      PRINT_PLAN=true
      shift
      ;;
    -h|--help)
      cat <<'EOF'
Usage: scripts/run_semver_checks.sh [--print-plan]

Runs cargo-semver-checks across all publishable library crates in the workspace.
Auto-detects whether each crate is already published on crates.io (comparing
against the latest crates.io release) or pre-publish (comparing against a git
baseline: origin/${BASE_REF} on PR, latest v* tag on push, or
docs/api/semver-baseline.txt).
EOF
      exit 0
      ;;
    *)
      echo "ERROR: unknown argument: $1" >&2
      exit 2
      ;;
  esac
done

cd "$ROOT"

# Discover all publishable library crates via cargo metadata (facade first, then sorted).
CRATES=()
while IFS= read -r crate_name; do
  [[ -n "$crate_name" ]] && CRATES+=("$crate_name")
done < <(
  python3 - <<'PY'
import json, subprocess, sys
meta = json.loads(
    subprocess.check_output(
        ["cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"],
        text=True,
    )
)
ws = set(meta.get("workspace_members", []))
out = []
for pkg in meta.get("packages", []):
    if pkg["id"] not in ws:
        continue
    pub = pkg.get("publish")
    if pub is not None and len(pub) == 0:
        continue
    has_lib = any(
        bool(set(t.get("kind", [])) & {"lib", "rlib", "proc-macro"})
        for t in pkg.get("targets", [])
    )
    if has_lib:
        out.append(pkg["name"])
out.sort(key=lambda n: (0 if n == "xlsx6" else 1, n))
if not out:
    sys.exit("FAIL: no publishable library crates found")
for name in out:
    print(name)
PY
)

sparse_index_url() {
  local crate_lc
  crate_lc="$(printf '%s' "$1" | tr '[:upper:]' '[:lower:]')"
  local len=${#crate_lc}
  if (( len == 1 )); then
    printf 'https://index.crates.io/1/%s' "$crate_lc"
  elif (( len == 2 )); then
    printf 'https://index.crates.io/2/%s' "$crate_lc"
  elif (( len == 3 )); then
    printf 'https://index.crates.io/3/%s/%s' "${crate_lc:0:1}" "$crate_lc"
  else
    printf 'https://index.crates.io/%s/%s/%s' "${crate_lc:0:2}" "${crate_lc:2:2}" "$crate_lc"
  fi
}

is_published_on_crates_io() {
  local crate="$1"
  local url
  url="$(sparse_index_url "$crate")"
  if [[ "${SEMVER_FORCE_BASELINE:-}" == "git" ]]; then
    return 1
  fi
  if [[ "${SEMVER_FORCE_BASELINE:-}" == "crates-io" ]]; then
    return 0
  fi
  if command -v curl >/dev/null 2>&1; then
    local http_code
    http_code="$(curl -sS -o /dev/null -w '%{http_code}' --connect-timeout 5 --max-time 8 "$url" 2>/dev/null || echo "000")"
    [[ "$http_code" == "200" ]]
    return $?
  fi
  return 1
}

resolve_git_baseline() {
  local event_name="${GITHUB_EVENT_NAME:-}"
  local base_ref="${BASE_REF:-${GITHUB_BASE_REF:-}}"

  if [[ "$event_name" == "pull_request" && -n "$base_ref" ]]; then
    local pr_ref="origin/${base_ref}"
    if git rev-parse --verify --quiet "${pr_ref}^{commit}" >/dev/null; then
      printf '%s\t%s\n' "$pr_ref" "pull_request base (${pr_ref})"
      return 0
    fi
  fi

  local latest_tag
  latest_tag="$(git describe --tags --abbrev=0 --match 'v*' 2>/dev/null || true)"
  if [[ -n "$latest_tag" ]] && git rev-parse --verify --quiet "${latest_tag}^{commit}" >/dev/null; then
    printf '%s\t%s\n' "$latest_tag" "latest v* tag (${latest_tag})"
    return 0
  fi

  if [[ ! -f "$BASELINE_FILE" ]]; then
    echo "FAIL: missing git baseline file: ${BASELINE_FILE}" >&2
    exit 1
  fi

  local baseline_ver
  baseline_ver="$(sed -nE 's/^#[[:space:]]*version:[[:space:]]*([0-9]+\.[0-9]+\.[0-9]+)[[:space:]]*$/\1/p' "$BASELINE_FILE" | head -n 1)"
  if [[ -z "$baseline_ver" ]]; then
    echo "FAIL: ${BASELINE_FILE} must declare '# version: X.Y.Z' matching a documented CHANGELOG.md entry" >&2
    exit 1
  fi

  local changelog_file="${ROOT}/CHANGELOG.md"
  if [[ ! -f "$changelog_file" ]]; then
    echo "FAIL: missing ${changelog_file} required for SemVer baseline governance" >&2
    exit 1
  fi
  if ! grep -Eq "^##[[:space:]]+\[${baseline_ver}\]" "$changelog_file"; then
    echo "FAIL: semver-baseline.txt version ${baseline_ver} has no matching '## [${baseline_ver}]' entry in CHANGELOG.md" >&2
    exit 1
  fi

  local ws_ver
  ws_ver="$(python3 - <<'PY'
import pathlib, re, sys
text = pathlib.Path("Cargo.toml").read_text(encoding="utf-8")
m = re.search(r'(?ms)^\[workspace\.package\].*?^version\s*=\s*"([^"]+)"', text)
if not m:
    sys.exit("FAIL: could not read [workspace.package] version from Cargo.toml")
print(m.group(1))
PY
)"
  if [[ "$ws_ver" != "$baseline_ver" ]]; then
    echo "FAIL: semver-baseline.txt version (${baseline_ver}) does not match workspace version (${ws_ver}) in Cargo.toml" >&2
    exit 1
  fi

  local baseline_sha
  baseline_sha="$(awk 'NF && $1 !~ /^#/ { print $1; exit }' "$BASELINE_FILE")"
  if [[ ! "$baseline_sha" =~ ^[0-9a-f]{40}$ ]]; then
    echo "FAIL: invalid 40-char baseline SHA in ${BASELINE_FILE}: '${baseline_sha}'" >&2
    exit 1
  fi
  if ! git rev-parse --verify --quiet "${baseline_sha}^{commit}" >/dev/null; then
    echo "FAIL: baseline commit ${baseline_sha} not found in local git history (ensure fetch-depth: 0)" >&2
    exit 1
  fi
  printf '%s\t%s\n' "$baseline_sha" "docs/api/semver-baseline.txt (v${baseline_ver} @ ${baseline_sha})"
}

IFS=$'\t' read -r GIT_BASELINE_REV GIT_BASELINE_SOURCE < <(resolve_git_baseline)

if [[ "$PRINT_PLAN" == "true" ]]; then
  echo "SemVer check plan (${#CRATES[@]} publishable library crates, --release-type minor):"
  echo "  Git fallback baseline: ${GIT_BASELINE_SOURCE}"
  for crate in "${CRATES[@]}"; do
    if is_published_on_crates_io "$crate"; then
      echo "  - ${crate}: [crates.io] cargo semver-checks check-release --package ${crate} --release-type minor"
    else
      echo "  - ${crate}: [git:${GIT_BASELINE_REV}] cargo semver-checks check-release --package ${crate} --baseline-rev ${GIT_BASELINE_REV} --release-type minor"
    fi
  done
  exit 0
fi

if ! cargo semver-checks --version >/dev/null 2>&1; then
  echo "FAIL: cargo-semver-checks is not installed. Install with: cargo install cargo-semver-checks --locked" >&2
  exit 1
fi

echo "Running cargo-semver-checks across ${#CRATES[@]} publishable library crates..."
for crate in "${CRATES[@]}"; do
  if is_published_on_crates_io "$crate"; then
    echo "==> [crates.io] ${crate}"
    cargo semver-checks check-release --package "$crate" --release-type minor
  else
    echo "==> [git:${GIT_BASELINE_SOURCE}] ${crate}"
    cargo semver-checks check-release --package "$crate" --baseline-rev "$GIT_BASELINE_REV" --release-type minor
  fi
done
echo "OK: all ${#CRATES[@]} publishable library crates passed cargo-semver-checks."
