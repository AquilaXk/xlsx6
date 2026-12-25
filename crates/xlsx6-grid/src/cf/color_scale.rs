#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColorScaleStopResolved {
    pub threshold: f64,
    pub argb: u32,
}

/// Computes `PERCENTILE.INC` over a pre-sorted non-empty ascending slice of finite numbers (`pct` in `0.0..=100.0`).
pub fn compute_percentile_inc(sorted_asc: &[f64], pct_0_to_100: f64) -> Option<f64> {
    if sorted_asc.is_empty() {
        return None;
    }
    if sorted_asc.len() == 1 {
        return Some(sorted_asc[0]);
    }
    let k = (pct_0_to_100 / 100.0).clamp(0.0, 1.0);
    let pos = k * ((sorted_asc.len() - 1) as f64);
    let lo = pos.floor() as usize;
    let hi = pos.ceil() as usize;
    if lo == hi || hi >= sorted_asc.len() {
        Some(sorted_asc[lo.min(sorted_asc.len() - 1)])
    } else {
        let frac = pos - (lo as f64);
        Some(sorted_asc[lo] + frac * (sorted_asc[hi] - sorted_asc[lo]))
    }
}

#[inline]
pub fn interpolate_argb_linear(c0_argb: u32, c1_argb: u32, t_clamped: f64) -> u32 {
    let t = t_clamped.clamp(0.0, 1.0);
    let a0 = ((c0_argb >> 24) & 0xFF) as f64;
    let r0 = ((c0_argb >> 16) & 0xFF) as f64;
    let g0 = ((c0_argb >> 8) & 0xFF) as f64;
    let b0 = (c0_argb & 0xFF) as f64;

    let a1 = ((c1_argb >> 24) & 0xFF) as f64;
    let r1 = ((c1_argb >> 16) & 0xFF) as f64;
    let g1 = ((c1_argb >> 8) & 0xFF) as f64;
    let b1 = (c1_argb & 0xFF) as f64;

    let a = (a0 + (a1 - a0) * t).round().clamp(0.0, 255.0) as u32;
    let r = (r0 + (r1 - r0) * t).round().clamp(0.0, 255.0) as u32;
    let g = (g0 + (g1 - g0) * t).round().clamp(0.0, 255.0) as u32;
    let b = (b0 + (b1 - b0) * t).round().clamp(0.0, 255.0) as u32;
    (a << 24) | (r << 16) | (g << 8) | b
}

pub fn interpolate_color_scale_2(
    value: f64,
    stop_min: ColorScaleStopResolved,
    stop_max: ColorScaleStopResolved,
) -> u32 {
    if !value.is_finite() {
        return stop_min.argb;
    }
    if stop_max.threshold <= stop_min.threshold {
        return if value > stop_min.threshold {
            stop_max.argb
        } else {
            stop_min.argb
        };
    }
    if value <= stop_min.threshold {
        return stop_min.argb;
    }
    if value >= stop_max.threshold {
        return stop_max.argb;
    }
    let ratio = (value - stop_min.threshold) / (stop_max.threshold - stop_min.threshold);
    interpolate_argb_linear(stop_min.argb, stop_max.argb, ratio)
}

pub fn interpolate_color_scale_3(
    value: f64,
    stop_min: ColorScaleStopResolved,
    stop_mid: ColorScaleStopResolved,
    stop_max: ColorScaleStopResolved,
) -> u32 {
    if !value.is_finite() {
        return stop_min.argb;
    }
    if stop_max.threshold <= stop_min.threshold {
        return if value > stop_min.threshold {
            stop_max.argb
        } else {
            stop_min.argb
        };
    }
    if value <= stop_min.threshold {
        return stop_min.argb;
    }
    if value >= stop_max.threshold {
        return stop_max.argb;
    }
    let eff_mid = stop_mid
        .threshold
        .clamp(stop_min.threshold, stop_max.threshold);
    if value <= eff_mid {
        let span = eff_mid - stop_min.threshold;
        if span <= 1e-12 {
            stop_mid.argb
        } else {
            let ratio = (value - stop_min.threshold) / span;
            interpolate_argb_linear(stop_min.argb, stop_mid.argb, ratio)
        }
    } else {
        let span = stop_max.threshold - eff_mid;
        if span <= 1e-12 {
            stop_max.argb
        } else {
            let ratio = (value - eff_mid) / span;
            interpolate_argb_linear(stop_mid.argb, stop_max.argb, ratio)
        }
    }
}

pub fn resolve_color_scale_cell(value: f64, stops: &[ColorScaleStopResolved]) -> Option<u32> {
    if !value.is_finite() {
        return None;
    }
    match stops.len() {
        2 => Some(interpolate_color_scale_2(value, stops[0], stops[1])),
        3 => Some(interpolate_color_scale_3(
            value, stops[0], stops[1], stops[2],
        )),
        _ => None,
    }
}
