#!/usr/bin/env python3
"""
Builds the real `xlsx6-wasm` cdylib (`wasm32-unknown-unknown`) and verifies `web-demo/PROVENANCE.json`.

Delegates to `node web-demo/build-provenance.mjs --build-wasm` and `node web-demo/verify-provenance.mjs`
so Python and Node.js workflows share one Fail-Closed build/provenance pipeline.
"""

import argparse
import pathlib
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent


def main() -> int:
    ap = argparse.ArgumentParser(description="Build xlsx6-wasm cdylib and verify web-demo provenance")
    ap.add_argument(
        "--skip-build",
        action="store_true",
        help="Skip cargo wasm32 compilation and only refresh/verify provenance",
    )
    args = ap.parse_args()

    build_cmd = ["node", str(ROOT / "web-demo/build-provenance.mjs")]
    if not args.skip_build:
        build_cmd.append("--build-wasm")

    res = subprocess.run(build_cmd, cwd=ROOT)
    if res.returncode != 0:
        return res.returncode

    verify = subprocess.run(["node", str(ROOT / "web-demo/verify-provenance.mjs")], cwd=ROOT)
    return verify.returncode


if __name__ == "__main__":
    sys.exit(main())
