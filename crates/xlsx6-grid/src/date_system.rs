use crate::bitgrid::CalcError;

/// Spreadsheet date-serial epoch and leap-year convention.
///
/// - `Excel1900`: Standard Excel 1900 epoch (`1 == 1900-01-01`, `60 == 1900-02-29` Lotus 1-2-3 rule, non-negative serials `0..=2_958_465`).
/// - `Excel1904`: Macintosh 1904 epoch (`0 == 1904-01-01`, non-negative serials `0..=2_957_003`).
/// - `Proleptic1900`: True proleptic Gregorian calendar anchored at `0 == 1899-12-30` (`2 == 1900-01-01`, `61 == 1900-03-01`), supporting negative pre-1900 serials (`LibreOffice` / ISO proleptic workbooks).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum DateSystem {
    #[default]
    Excel1900,
    Excel1904,
    Proleptic1900,
}

impl DateSystem {
    #[inline]
    pub fn is_1904(self) -> bool {
        self == DateSystem::Excel1904
    }

    #[inline]
    pub fn is_proleptic(self) -> bool {
        self == DateSystem::Proleptic1900
    }

    #[inline]
    pub fn from_metadata(date_1904: bool, app_name: Option<&str>) -> Self {
        if date_1904 {
            return DateSystem::Excel1904;
        }
        if let Some(app) = app_name {
            let trimmed = app.trim();
            if trimmed.starts_with("LibreOffice") {
                return DateSystem::Proleptic1900;
            }
        }
        DateSystem::Excel1900
    }
}

#[inline]
pub fn civil_to_unix_days(y: i32, m: i32, d: i32) -> i64 {
    let yr = (y as i64) - if m <= 2 { 1 } else { 0 };
    let era = if yr >= 0 { yr } else { yr - 399 } / 400;
    let yoe = (yr - era * 400) as u64;
    let mp = (m + if m > 2 { -3 } else { 9 }) as u64;
    let doy = (153 * mp + 2) / 5 + (d as u64) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + (doe as i64) - 719_468
}

#[inline]
pub fn unix_days_to_civil(z_in: i64) -> (i32, u32, u32) {
    let z = z_in.saturating_add(719_468);
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    (year as i32, m as u32, d as u32)
}

pub fn serial_to_ymd_with_system(
    serial_f: f64,
    sys: DateSystem,
) -> Result<(i32, u32, u32), CalcError> {
    if !serial_f.is_finite() || !(-10_000_000.0..=10_000_000.0).contains(&serial_f) {
        return Err(CalcError::Num);
    }
    match sys {
        DateSystem::Proleptic1900 => {
            let s = serial_f.floor() as i64;
            let base = civil_to_unix_days(1899, 12, 30);
            let (mut y, m, d) = unix_days_to_civil(base + s);
            if y <= 0 {
                y -= 1;
            }
            if !(-9999..=9999).contains(&y) {
                return Err(CalcError::Num);
            }
            Ok((y, m, d))
        }
        DateSystem::Excel1904 => {
            if serial_f < 0.0 {
                return Err(CalcError::Num);
            }
            let s = serial_f.floor() as i64;
            let base = civil_to_unix_days(1904, 1, 1);
            let (y, m, d) = unix_days_to_civil(base + s);
            if y > 9999 {
                return Err(CalcError::Num);
            }
            Ok((y, m, d))
        }
        DateSystem::Excel1900 => {
            if serial_f < 0.0 {
                return Err(CalcError::Num);
            }
            let s = serial_f.floor() as i64;
            if s == 0 {
                return Ok((1900, 1, 0));
            }
            if s == 60 {
                return Ok((1900, 2, 29));
            }
            let base = civil_to_unix_days(1900, 1, 1);
            let offset = if s < 60 { s - 1 } else { s - 2 };
            let (y, m, d) = unix_days_to_civil(base + offset);
            if y > 9999 {
                return Err(CalcError::Num);
            }
            Ok((y, m, d))
        }
    }
}

pub fn ymd_to_serial_with_system(
    mut y: i32,
    m: i32,
    d: i32,
    sys: DateSystem,
) -> Result<f64, CalcError> {
    if sys == DateSystem::Proleptic1900 {
        if (0..30).contains(&y) {
            y += 2000;
        } else if (30..100).contains(&y) {
            y += 1900;
        }
        if !(1583..=9957).contains(&y) {
            return Err(CalcError::Value);
        }
    } else if (0..1900).contains(&y) {
        y += 1900;
    }
    if !(0..=9999).contains(&y) {
        return Err(CalcError::Num);
    }
    let total_months = (y as i64) * 12 + ((m as i64) - 1);
    let norm_y = total_months.div_euclid(12) as i32;
    let norm_m = (total_months.rem_euclid(12) as i32) + 1;

    match sys {
        DateSystem::Proleptic1900 => {
            let unix_first = civil_to_unix_days(norm_y, norm_m, 1);
            let target = unix_first + ((d as i64) - 1);
            let base = civil_to_unix_days(1899, 12, 30);
            let serial = target - base;
            let (fy, _, _) = unix_days_to_civil(target);
            if !(-9999..=9999).contains(&fy) {
                return Err(CalcError::Num);
            }
            Ok(serial as f64)
        }
        DateSystem::Excel1904 => {
            let unix_first = civil_to_unix_days(norm_y, norm_m, 1);
            let target = unix_first + ((d as i64) - 1);
            let base = civil_to_unix_days(1904, 1, 1);
            let serial = target - base;
            if !(0..=2_957_003).contains(&serial) {
                return Err(CalcError::Num);
            }
            Ok(serial as f64)
        }
        DateSystem::Excel1900 => {
            if norm_y == 1900 && norm_m == 2 && d == 29 {
                return Ok(60.0);
            }
            let unix_first = civil_to_unix_days(norm_y, norm_m, 1);
            let base = civil_to_unix_days(1900, 1, 1);
            let first_since_jan1 = unix_first - base;
            let month_start = if (norm_y, norm_m) <= (1900, 2) {
                first_since_jan1 + 1
            } else {
                first_since_jan1 + 2
            };
            let serial = month_start + ((d as i64) - 1);
            if !(0..=2_958_465).contains(&serial) {
                return Err(CalcError::Num);
            }
            Ok(serial as f64)
        }
    }
}

static WASM_HOST_UNIX_MS: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(1_767_225_600_000);

pub fn set_wasm_host_unix_ms(unix_ms: u64) {
    WASM_HOST_UNIX_MS.store(unix_ms, std::sync::atomic::Ordering::Relaxed);
}

pub fn wasm_host_unix_ms() -> u64 {
    WASM_HOST_UNIX_MS.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn current_now_serial_with_system(sys: DateSystem) -> f64 {
    #[cfg(not(target_arch = "wasm32"))]
    let secs_f: f64 = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(1_767_225_600.0);
    #[cfg(target_arch = "wasm32")]
    let secs_f: f64 = (wasm_host_unix_ms() as f64) / 1000.0;

    let unix_days = (secs_f / 86_400.0).floor() as i64;
    let frac = (secs_f / 86_400.0) - (unix_days as f64);
    let (y, m, d) = unix_days_to_civil(unix_days);
    let base_serial = ymd_to_serial_with_system(y, m as i32, d as i32, sys).unwrap_or(46_023.0);
    base_serial + frac.clamp(0.0, 0.999_999_999)
}
