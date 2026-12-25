#!/usr/bin/env python3
"""Benchmark regression threshold gate for `xlsx6 bench --rows 5000 --json`."""

from __future__ import annotations

import json
import pathlib
import sys


def main() -> int:
    if len(sys.argv) != 3:
        sys.stderr.write("Usage: check_bench_regression.py <current.json> <baseline.json>\n")
        return 2

    current = json.loads(pathlib.Path(sys.argv[1]).read_text(encoding="utf-8"))
    baseline = json.loads(pathlib.Path(sys.argv[2]).read_text(encoding="utf-8"))

    failures: list[str] = []

    if current.get("rows") != baseline["rows"]:
        failures.append(f"rows mismatch: {current.get('rows')} != {baseline['rows']}")
    if current.get("formulas_evaluated") != baseline["formulas_evaluated"]:
        failures.append(
            f"formulas_evaluated mismatch: {current.get('formulas_evaluated')} != {baseline['formulas_evaluated']}"
        )

    thresholds = baseline["thresholds"]
    for metric, limit_key in [
        ("recalc_us", "max_recalc_us"),
        ("xlsx_encode_us", "max_xlsx_encode_us"),
        ("xlsx_decode_us", "max_xlsx_decode_us"),
    ]:
        val = float(current[metric])
        limit = float(thresholds[limit_key])
        if val > limit:
            failures.append(f"{metric}={val:.0f}us exceeds regression ceiling {limit:.0f}us")

    speedup = float(current["estimated_speedup"])
    min_speedup = float(thresholds["min_estimated_speedup"])
    if speedup < min_speedup:
        failures.append(
            f"estimated_speedup={speedup:.2f}x fell below floor {min_speedup:.2f}x"
        )

    if failures:
        sys.stderr.write("BENCH_REGRESSION_FAIL:\n")
        for f in failures:
            sys.stderr.write(f"  - {f}\n")
        return 1

    print(
        "BENCH_REGRESSION_OK: "
        f"rows={current['rows']} formulas={current['formulas_evaluated']} "
        f"recalc={current['recalc_us']}us (max {thresholds['max_recalc_us']}us) "
        f"encode={current['xlsx_encode_us']}us (max {thresholds['max_xlsx_encode_us']}us) "
        f"decode={current['xlsx_decode_us']}us (max {thresholds['max_xlsx_decode_us']}us) "
        f"speedup={speedup:.2f}x (min {min_speedup:.2f}x)"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
