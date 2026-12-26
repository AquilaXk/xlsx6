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
Always compares against a genuine prior baseline revision (never a same-commit
bypass):
  - Published crates: compared against the latest crates.io release.
  - Pre-publish crates: compared against origin/${BASE_REF} on PR, latest v* tag
    when strictly behind HEAD, or docs/api/semver-baseline.txt.

Governance guards enforced Fail-Closed:
  1. Forbids same-commit baseline bypass (baseline commit == HEAD).
  2. Forbids in-place baseline advance within the same X.Y.Z version in git history.
  3. Requires a matching '## [X.Y.Z]' entry in CHANGELOG.md and, whenever the
     workspace version advances beyond the baseline version, requires a non-empty
     '### Breaking Changes' subsection in CHANGELOG.md (and still runs
     cargo-semver-checks against the prior baseline with --release-type major).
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

read_workspace_version_at_ref() {
  local ref="$1"
  python3 - "$ref" <<'PY'
import pathlib, re, subprocess, sys
ref = sys.argv[1]
if ref == "WORKTREE":
    text = pathlib.Path("Cargo.toml").read_text(encoding="utf-8")
else:
    text = subprocess.check_output(["git", "show", f"{ref}:Cargo.toml"], text=True)
m = re.search(r'(?ms)^\[workspace\.package\].*?^version\s*=\s*"([^"]+)"', text)
if not m:
    sys.exit(f"FAIL: could not read [workspace.package] version from Cargo.toml at {ref}")
print(m.group(1))
PY
}

verify_baseline_governance_and_release_type() {
  local baseline_rev="$1"
  local ws_ver="$2"
  local base_ver="$3"
  local head_sha
  head_sha="$(git rev-parse HEAD)"
  local base_sha
  base_sha="$(git rev-parse "${baseline_rev}^{commit}")"

  # Guard 1: Never allow a same-commit no-op SemVer baseline bypass.
  if [[ "$base_sha" == "$head_sha" ]]; then
    echo "FAIL: SemVer baseline commit (${base_sha}) equals HEAD (${head_sha}); same-commit SemVer bypass is forbidden." >&2
    exit 1
  fi

  # Guard 2: Verify CHANGELOG.md documents current workspace version, and enforce
  # `### Breaking Changes` whenever version advances beyond the prior baseline.
  python3 - "$ws_ver" "$base_ver" "$BASELINE_FILE" <<'PY'
import pathlib, re, subprocess, sys

ws_ver, base_ver, baseline_file = sys.argv[1], sys.argv[2], sys.argv[3]

def parse_ver(v: str) -> tuple[int, int, int]:
    parts = v.split(".")
    if len(parts) != 3 or not all(p.isdigit() for p in parts):
        sys.exit(f"FAIL: invalid SemVer string '{v}'")
    return (int(parts[0]), int(parts[1]), int(parts[2]))

ws_t = parse_ver(ws_ver)
base_t = parse_ver(base_ver)
if ws_t < base_t:
    sys.exit(f"FAIL: workspace version {ws_ver} is older than baseline version {base_ver}")

cl_path = pathlib.Path("CHANGELOG.md")
if not cl_path.is_file():
    sys.exit("FAIL: missing CHANGELOG.md required for SemVer baseline governance")
cl_text = cl_path.read_text(encoding="utf-8")

# Locate section `## [ws_ver]` up to next `## [` heading
m = re.search(rf"(?m)^##\s+\[{re.escape(ws_ver)}\].*$", cl_text)
if not m:
    sys.exit(f"FAIL: workspace version {ws_ver} has no matching '## [{ws_ver}]' entry in CHANGELOG.md")
rest = cl_text[m.end():]
next_sec = re.search(r"(?m)^##\s+\[", rest)
section_body = rest[:next_sec.start()] if next_sec else rest

# Guard 3: Forbid in-place baseline advance within the same X.Y.Z version across git history.
rel_baseline = str(pathlib.Path(baseline_file).resolve().relative_to(pathlib.Path.cwd().resolve()))
log_out = subprocess.check_output(
    ["git", "log", "--format=%H", "--", rel_baseline],
    text=True,
).splitlines()
seen_ver_to_sha: dict[str, tuple[str, str]] = {}
for commit_sha in reversed(log_out):
    content = subprocess.check_output(["git", "show", f"{commit_sha}:{rel_baseline}"], text=True)
    vm = re.search(r"(?m)^#\s*version:\s*([0-9]+\.[0-9]+\.[0-9]+)\s*$", content)
    sm = re.search(r"(?m)^([0-9a-f]{40})\s*$", content)
    if vm and sm:
        ver, pinned = vm.group(1), sm.group(1)
        prev = seen_ver_to_sha.get(ver)
        if prev is not None and prev[0] != pinned:
            sys.exit(
                f"FAIL: forbidden in-place SemVer baseline advance within v{ver} "
                f"({prev[0][:10]} in {prev[1][:10]} -> {pinned[:10]} in {commit_sha[:10]})"
            )
        seen_ver_to_sha[ver] = (pinned, commit_sha)

# Also validate current worktree baseline file against history
cur_content = pathlib.Path(baseline_file).read_text(encoding="utf-8")
c_vm = re.search(r"(?m)^#\s*version:\s*([0-9]+\.[0-9]+\.[0-9]+)\s*$", cur_content)
c_sm = re.search(r"(?m)^([0-9a-f]{40})\s*$", cur_content)
if c_vm and c_sm:
    ver, pinned = c_vm.group(1), c_sm.group(1)
    prev = seen_ver_to_sha.get(ver)
    if prev is not None and prev[0] != pinned:
        sys.exit(
            f"FAIL: forbidden in-place SemVer baseline advance in worktree within v{ver} "
            f"({prev[0][:10]} -> {pinned[:10]})"
        )

# Determine cargo-semver-checks --release-type
is_breaking_bump = (
    (ws_t[0] > base_t[0])
    or (ws_t[0] == 0 and ws_t[1] > base_t[1])
)
if is_breaking_bump:
    bc = re.search(r"(?m)^###\s+Breaking Changes\s*$", section_body)
    if not bc:
        sys.exit(
            f"FAIL: version bump {base_ver} -> {ws_ver} requires a '### Breaking Changes' "
            f"subsection under '## [{ws_ver}]' in CHANGELOG.md"
        )
    bc_rest = section_body[bc.end():]
    next_h3 = re.search(r"(?m)^###\s+", bc_rest)
    bc_body = bc_rest[:next_h3.start()] if next_h3 else bc_rest
    if not re.search(r"(?m)^\s*-\s+\S+", bc_body):
        sys.exit(
            f"FAIL: '### Breaking Changes' under '## [{ws_ver}]' in CHANGELOG.md must list at least one bullet item"
        )
    # Extract crate names explicitly authorized for breaking changes in `### Breaking Changes`
    authorized = sorted(set(re.findall(r"`(xlsx6(?:-[a-z0-9]+)?)`", bc_body)))
    if not authorized:
        sys.exit(
            f"FAIL: '### Breaking Changes' under '## [{ws_ver}]' in CHANGELOG.md must explicitly "
            "name the affected crate(s) in backticks (e.g. `xlsx6-render`, `xlsx6`)"
        )
    print("major\t" + ",".join(authorized))
else:
    print("minor\t")
PY
}

resolve_git_baseline() {
  local event_name="${GITHUB_EVENT_NAME:-}"
  local base_ref="${BASE_REF:-${GITHUB_BASE_REF:-}}"
  local head_sha
  head_sha="$(git rev-parse HEAD)"

  if [[ "$event_name" == "pull_request" && -n "$base_ref" ]]; then
    local pr_ref="origin/${base_ref}"
    if git rev-parse --verify --quiet "${pr_ref}^{commit}" >/dev/null; then
      local pr_sha
      pr_sha="$(git rev-parse "${pr_ref}^{commit}")"
      if [[ "$pr_sha" != "$head_sha" ]]; then
        printf '%s\t%s\n' "$pr_ref" "pull_request base (${pr_ref})"
        return 0
      fi
    fi
  fi

  local latest_tag
  latest_tag="$(git describe --tags --abbrev=0 --match 'v*' 2>/dev/null || true)"
  if [[ -n "$latest_tag" ]] && git rev-parse --verify --quiet "${latest_tag}^{commit}" >/dev/null; then
    local tag_sha
    tag_sha="$(git rev-parse "${latest_tag}^{commit}")"
    if [[ "$tag_sha" != "$head_sha" ]]; then
      printf '%s\t%s\n' "$latest_tag" "latest v* tag (${latest_tag})"
      return 0
    fi
  fi

  if [[ ! -f "$BASELINE_FILE" ]]; then
    echo "FAIL: missing git baseline file: ${BASELINE_FILE}" >&2
    exit 1
  fi

  local baseline_ver
  baseline_ver="$(sed -nE 's/^#[[:space:]]*version:[[:space:]]*([0-9]+\.[0-9]+\.[0-9]+)[[:space:]]*$/\1/p' "$BASELINE_FILE" | head -n 1)"
  if [[ -z "$baseline_ver" ]]; then
    echo "FAIL: ${BASELINE_FILE} must declare '# version: X.Y.Z' matching the pinned baseline commit" >&2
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
  local actual_base_ver
  actual_base_ver="$(read_workspace_version_at_ref "$baseline_sha")"
  if [[ "$actual_base_ver" != "$baseline_ver" ]]; then
    echo "FAIL: ${BASELINE_FILE} declares version ${baseline_ver}, but commit ${baseline_sha} has workspace version ${actual_base_ver}" >&2
    exit 1
  fi
  printf '%s\t%s\n' "$baseline_sha" "docs/api/semver-baseline.txt (v${baseline_ver} @ ${baseline_sha})"
}

IFS=$'\t' read -r GIT_BASELINE_REV GIT_BASELINE_SOURCE < <(resolve_git_baseline)
WS_VERSION="$(read_workspace_version_at_ref WORKTREE)"
BASE_VERSION="$(read_workspace_version_at_ref "$GIT_BASELINE_REV")"
IFS=$'\t' read -r RELEASE_TYPE BREAKING_CRATES_CSV < <(verify_baseline_governance_and_release_type "$GIT_BASELINE_REV" "$WS_VERSION" "$BASE_VERSION")

release_type_for_crate() {
  local crate="$1"
  if [[ "$RELEASE_TYPE" == "major" && ",${BREAKING_CRATES_CSV}," == *",${crate},"* ]]; then
    printf 'major'
  else
    printf 'minor'
  fi
}

if [[ "$PRINT_PLAN" == "true" ]]; then
  echo "SemVer check plan (${#CRATES[@]} publishable library crates, v${BASE_VERSION} -> v${WS_VERSION}, authorized breaking: ${BREAKING_CRATES_CSV:-none}):"
  echo "  Git fallback baseline: ${GIT_BASELINE_SOURCE}"
  for crate in "${CRATES[@]}"; do
    local_rt="$(release_type_for_crate "$crate")"
    if is_published_on_crates_io "$crate"; then
      echo "  - ${crate}: [crates.io] cargo semver-checks check-release --package ${crate} --release-type ${local_rt}"
    else
      echo "  - ${crate}: [git:${GIT_BASELINE_REV}] cargo semver-checks check-release --package ${crate} --baseline-rev ${GIT_BASELINE_REV} --release-type ${local_rt}"
    fi
  done
  exit 0
fi

if ! cargo semver-checks --version >/dev/null 2>&1; then
  echo "FAIL: cargo-semver-checks is not installed. Install with: cargo install cargo-semver-checks --locked" >&2
  exit 1
fi

echo "Running cargo-semver-checks across ${#CRATES[@]} publishable library crates (v${BASE_VERSION} -> v${WS_VERSION}, authorized breaking: ${BREAKING_CRATES_CSV:-none})..."
for crate in "${CRATES[@]}"; do
  local_rt="$(release_type_for_crate "$crate")"
  if is_published_on_crates_io "$crate"; then
    echo "==> [crates.io, --release-type ${local_rt}] ${crate}"
    cargo semver-checks check-release --package "$crate" --release-type "$local_rt"
  else
    echo "==> [git:${GIT_BASELINE_SOURCE}, --release-type ${local_rt}] ${crate}"
    cargo semver-checks check-release --package "$crate" --baseline-rev "$GIT_BASELINE_REV" --release-type "$local_rt"
  fi
done
echo "OK: all ${#CRATES[@]} publishable library crates passed cargo-semver-checks (v${BASE_VERSION} -> v${WS_VERSION})."
