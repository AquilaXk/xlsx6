#!/usr/bin/env python3
"""Tight <= 2.0x median-of-N benchmark regression gate for `xlsx6 bench --rows 5000 --json`."""

from __future__ import annotations

import json
import pathlib
import sys

MAX_ALLOWED_REGRESSION_FACTOR = 2.0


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

    factor = float(baseline.get("max_regression_factor", 0.0))
    if factor <= 0.0 or factor > MAX_ALLOWED_REGRESSION_FACTOR:
        failures.append(
            f"baseline max_regression_factor={factor} violates strict policy (must be in (0, {MAX_ALLOWED_REGRESSION_FACTOR}])"
        )

    min_warmup = int(baseline.get("min_warmup_iters", 1))
    min_iters = int(baseline.get("min_measured_iters", 3))
    cur_warmup = int(current.get("warmup_iters", 0))
    cur_iters = int(current.get("measured_iters", 0))
    if cur_warmup < min_warmup:
        failures.append(f"warmup_iters={cur_warmup} < required {min_warmup}")
    if cur_iters < min_iters:
        failures.append(f"measured_iters={cur_iters} < required {min_iters} (median-of-N required)")

    ref = baseline["measured_reference"]
    thresholds = baseline["thresholds"]
    for metric, limit_key in [
        ("recalc_us", "max_recalc_us"),
        ("xlsx_encode_us", "max_xlsx_encode_us"),
        ("xlsx_decode_us", "max_xlsx_decode_us"),
    ]:
        val = float(current[metric])
        ref_val = float(ref[metric])
        factor_ceiling = ref_val * min(factor, MAX_ALLOWED_REGRESSION_FACTOR)
        cfg_limit = float(thresholds[limit_key])
        if cfg_limit > factor_ceiling + 1.0:
            failures.append(
                f"baseline {limit_key}={cfg_limit:.0f}us exceeds {MAX_ALLOWED_REGRESSION_FACTOR:.1f}x reference ceiling {factor_ceiling:.0f}us"
            )
        effective_limit = min(cfg_limit, factor_ceiling)
        if val > effective_limit:
            failures.append(
                f"{metric}={val:.0f}us exceeds {factor:.2f}x regression ceiling {effective_limit:.0f}us (ref={ref_val:.0f}us)"
            )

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
        f"warmup={cur_warmup} iters={cur_iters} factor<={factor:.2f}x | "
        f"recalc={current['recalc_us']}us (max {thresholds['max_recalc_us']}us) "
        f"encode={current['xlsx_encode_us']}us (max {thresholds['max_xlsx_encode_us']}us) "
        f"decode={current['xlsx_decode_us']}us (max {thresholds['max_xlsx_decode_us']}us) "
        f"speedup={speedup:.2f}x (min {min_speedup:.2f}x)"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
