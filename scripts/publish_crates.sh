#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
MODE="dry-run"
INDEX_POLL_TIMEOUT_SECS=180
INDEX_POLL_INTERVAL_SECS=5

while [[ $# -gt 0 ]]; do
  case "$1" in
    --list)
      MODE="list"
      shift
      ;;
    --dry-run)
      MODE="dry-run"
      shift
      ;;
    --execute)
      MODE="execute"
      shift
      ;;
    -h|--help)
      cat <<'EOF'
Usage: scripts/publish_crates.sh [--list | --dry-run | --execute]

Computes a Fail-Closed Kahn topological publish order for all publishable
workspace crates from cargo metadata:
  --list     Print topological publish order and versions.
  --dry-run  (Default) Verify workspace packaging and dry-run publication.
  --execute  Publish crates to crates.io in topological order with idempotent
             skip and 180s crates.io sparse index visibility polling.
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

# Compute topological order via Kahn's algorithm with Fail-Closed cycle and
# publish=false dependency validation.
PLAN_LINES=()
while IFS= read -r line; do
  [[ -n "$line" ]] && PLAN_LINES+=("$line")
done < <(
  python3 - <<'PY'
import heapq, json, subprocess, sys

meta = json.loads(
    subprocess.check_output(
        ["cargo", "metadata", "--locked", "--no-deps", "--format-version", "1"],
        text=True,
    )
)
ws_ids = set(meta.get("workspace_members", []))
ws_pkgs = {p["name"]: p for p in meta.get("packages", []) if p["id"] in ws_ids}

def is_publishable(pkg: dict) -> bool:
    pub = pkg.get("publish")
    if pub is None:
        return True
    return isinstance(pub, list) and len(pub) > 0

publishable = {name: p for name, p in ws_pkgs.items() if is_publishable(p)}
non_publishable = set(ws_pkgs.keys()) - set(publishable.keys())

if not publishable:
    sys.exit("FAIL: no publishable workspace crates found")

# Build directed edges: dep -> dependent (dep must be published first)
adj: dict[str, list[str]] = {name: [] for name in publishable}
indegree: dict[str, int] = {name: 0 for name in publishable}

for name, pkg in sorted(publishable.items()):
    seen_deps: set[str] = set()
    for dep in pkg.get("dependencies", []):
        dep_name = dep["name"]
        dep_kind = dep.get("kind")  # None = normal, "build", "dev"
        if dep_name in non_publishable:
            if dep_kind in (None, "build") or dep.get("req"):
                sys.exit(
                    f"FAIL: publishable crate '{name}' depends on non-publishable "
                    f"workspace crate '{dep_name}' (kind={dep_kind or 'normal'})"
                )
        if dep_name in publishable and dep_name != name and dep_kind in (None, "build"):
            if dep_name not in seen_deps:
                seen_deps.add(dep_name)
                adj[dep_name].append(name)
                indegree[name] += 1

heap = [name for name, deg in indegree.items() if deg == 0]
heapq.heapify(heap)
order: list[str] = []

while heap:
    u = heapq.heappop(heap)
    order.append(u)
    for v in sorted(adj[u]):
        indegree[v] -= 1
        if indegree[v] == 0:
            heapq.heappush(heap, v)

if len(order) != len(publishable):
    cycle_nodes = sorted(set(publishable.keys()) - set(order))
    sys.exit(f"FAIL: dependency cycle detected among publishable crates: {', '.join(cycle_nodes)}")

for name in order:
    print(f"{name}\t{publishable[name]['version']}")
PY
)

if [[ ${#PLAN_LINES[@]} -eq 0 ]]; then
  echo "FAIL: topological publish plan is empty" >&2
  exit 1
fi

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

crate_version_in_index() {
  local crate="$1"
  local version="$2"
  local url
  url="$(sparse_index_url "$crate")"
  local body
  body="$(curl -fsS -H 'Cache-Control: no-cache' --connect-timeout 5 --max-time 10 "$url" 2>/dev/null || true)"
  [[ -n "$body" ]] && printf '%s\n' "$body" | grep -Fq "\"vers\":\"${version}\""
}

wait_for_crates_io_index() {
  local crate="$1"
  local version="$2"
  local elapsed=0
  while (( elapsed < INDEX_POLL_TIMEOUT_SECS )); do
    if crate_version_in_index "$crate" "$version"; then
      echo "[index] ${crate}@${version} visible on crates.io sparse index (${elapsed}s)"
      return 0
    fi
    sleep "$INDEX_POLL_INTERVAL_SECS"
    elapsed=$((elapsed + INDEX_POLL_INTERVAL_SECS))
  done
  echo "FAIL: timed out after ${INDEX_POLL_TIMEOUT_SECS}s waiting for ${crate}@${version} on crates.io index" >&2
  return 1
}

if [[ "$MODE" == "list" ]]; then
  echo "Topological crates.io publish order (${#PLAN_LINES[@]} crates):"
  idx=1
  for entry in "${PLAN_LINES[@]}"; do
    IFS=$'\t' read -r crate version <<< "$entry"
    echo "  ${idx}. ${crate} ${version}"
    idx=$((idx + 1))
  done
  exit 0
fi

if [[ "$MODE" == "dry-run" ]]; then
  echo "Dry-run validating ${#PLAN_LINES[@]} publishable crates in topological order:"
  PKG_ARGS=()
  idx=1
  for entry in "${PLAN_LINES[@]}"; do
    IFS=$'\t' read -r crate version <<< "$entry"
    echo "  ${idx}. ${crate} ${version}"
    PKG_ARGS+=(-p "$crate")
    idx=$((idx + 1))
  done
  EXTRA_ARGS=()
  if [[ -n "$(git status --porcelain)" ]]; then
    EXTRA_ARGS+=(--allow-dirty)
  fi
  cargo publish --dry-run --locked "${EXTRA_ARGS[@]}" "${PKG_ARGS[@]}"
  echo "OK: dry-run verified all ${#PLAN_LINES[@]} publishable crates."
  exit 0
fi

# --execute mode
if [[ -z "${CARGO_REGISTRY_TOKEN:-}" ]]; then
  echo "FAIL: CARGO_REGISTRY_TOKEN must be set for --execute" >&2
  exit 1
fi

echo "Publishing ${#PLAN_LINES[@]} crates to crates.io in topological order..."
total=${#PLAN_LINES[@]}
idx=0
for entry in "${PLAN_LINES[@]}"; do
  idx=$((idx + 1))
  IFS=$'\t' read -r crate version <<< "$entry"
  if crate_version_in_index "$crate" "$version"; then
    echo "[skip] (${idx}/${total}) ${crate}@${version} is already published on crates.io"
    continue
  fi
  echo "[publish] (${idx}/${total}) ${crate}@${version}"
  cargo publish --locked -p "$crate"
  wait_for_crates_io_index "$crate" "$version"
done

echo "OK: published/verified all ${total} crates in topological order."
