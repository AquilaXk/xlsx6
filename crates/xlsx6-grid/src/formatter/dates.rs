use super::number::apply_fill_repeat;
use super::parser::DatePiece;
use crate::date_system::{civil_to_unix_days, serial_to_ymd_with_system, DateSystem};
use crate::locale::{ja, GridLocaleId};
use std::fmt::Write;

pub const EXCEL_MAX_DISPLAY_SERIAL: f64 = 2_958_466.0;

pub fn format_datetime_pieces(
    serial: f64,
    pieces: &[DatePiece],
    has_ampm: bool,
    max_subsec_digits: usize,
    locale: GridLocaleId,
    system: DateSystem,
    target_width: Option<usize>,
) -> String {
    if !serial.is_finite() || serial >= EXCEL_MAX_DISPLAY_SERIAL {
        return "#####".to_owned();
    }
    if serial < 0.0 && system != DateSystem::Proleptic1900 {
        return "#####".to_owned();
    }

    let sub_scale: i64 = match max_subsec_digits {
        0 => 1,
        1 => 10,
        2 => 100,
        _ => 1000,
    };

    let day_ticks = 86_400i64 * sub_scale;
    let total_ticks_signed = (serial * (day_ticks as f64)).round() as i64;
    let day_serial_i = total_ticks_signed.div_euclid(day_ticks);
    let day_rem_ticks = total_ticks_signed.rem_euclid(day_ticks);

    let total_abs_ticks = total_ticks_signed.abs();
    let elapsed_hours = total_abs_ticks / (3600 * sub_scale);
    let elapsed_mins = total_abs_ticks / (60 * sub_scale);
    let elapsed_secs = total_abs_ticks / sub_scale;

    let sec_of_day = day_rem_ticks / sub_scale;
    let subsec_ticks = day_rem_ticks % sub_scale;
    let hour24 = (sec_of_day / 3600) as u8;
    let minute = ((sec_of_day % 3600) / 60) as u8;
    let second = (sec_of_day % 60) as u8;

    let (year, month, day, wday_sun0) = resolve_display_ymd_and_wday(day_serial_i, system);
    let spec = locale.spec();
    let mut out = String::new();
    let mut fill_slot = None;

    for piece in pieces {
        match piece {
            DatePiece::Year2 => {
                let y2 = year.rem_euclid(100);
                let _ = write!(out, "{:02}", y2);
            }
            DatePiece::Year4 => {
                let _ = write!(out, "{:04}", year);
            }
            DatePiece::EraLetter(cnt) => {
                if let Some(era) = ja::resolve_wareki_era(year, month, day) {
                    match cnt {
                        1 => out.push_str(era.latin_letter),
                        2 => out.push_str(era.short_kanji),
                        _ => out.push_str(era.full_kanji),
                    }
                }
            }
            DatePiece::EraYear(cnt) => {
                let ey = ja::resolve_wareki_era(year, month, day)
                    .map(|e| e.era_year)
                    .unwrap_or(year);
                if *cnt >= 2 {
                    let _ = write!(out, "{:02}", ey);
                } else {
                    out.push_str(&ey.to_string());
                }
            }
            DatePiece::MonthNum1 => out.push_str(&month.to_string()),
            DatePiece::MonthNum2 => {
                let _ = write!(out, "{:02}", month);
            }
            DatePiece::MonthShort => {
                let idx = (month.saturating_sub(1) as usize).min(11);
                out.push_str(spec.months_short[idx]);
            }
            DatePiece::MonthFull => {
                let idx = (month.saturating_sub(1) as usize).min(11);
                out.push_str(spec.months_full[idx]);
            }
            DatePiece::MonthNarrow => {
                let idx = (month.saturating_sub(1) as usize).min(11);
                out.push_str(spec.months_narrow[idx]);
            }
            DatePiece::DayNum1 => out.push_str(&day.to_string()),
            DatePiece::DayNum2 => {
                let _ = write!(out, "{:02}", day);
            }
            DatePiece::WeekdayShort => {
                out.push_str(spec.weekdays_short[(wday_sun0 as usize) % 7]);
            }
            DatePiece::WeekdayFull => {
                out.push_str(spec.weekdays_full[(wday_sun0 as usize) % 7]);
            }
            DatePiece::CjkWeekdayShort => {
                let w_spec = match locale {
                    GridLocaleId::KoKr | GridLocaleId::JaJp => spec,
                    _ => GridLocaleId::JaJp.spec(),
                };
                out.push_str(w_spec.weekdays_short[(wday_sun0 as usize) % 7]);
            }
            DatePiece::CjkWeekdayFull => {
                let w_spec = match locale {
                    GridLocaleId::KoKr | GridLocaleId::JaJp => spec,
                    _ => GridLocaleId::JaJp.spec(),
                };
                out.push_str(w_spec.weekdays_full[(wday_sun0 as usize) % 7]);
            }
            DatePiece::Hour1 => {
                let h = if has_ampm {
                    let h12 = hour24 % 12;
                    if h12 == 0 {
                        12
                    } else {
                        h12
                    }
                } else {
                    hour24
                };
                out.push_str(&h.to_string());
            }
            DatePiece::Hour2 => {
                let h = if has_ampm {
                    let h12 = hour24 % 12;
                    if h12 == 0 {
                        12
                    } else {
                        h12
                    }
                } else {
                    hour24
                };
                let _ = write!(out, "{:02}", h);
            }
            DatePiece::Minute1 => out.push_str(&minute.to_string()),
            DatePiece::Minute2 => {
                let _ = write!(out, "{:02}", minute);
            }
            DatePiece::Second1 => out.push_str(&second.to_string()),
            DatePiece::Second2 => {
                let _ = write!(out, "{:02}", second);
            }
            DatePiece::SubSecond(digits) => {
                out.push('.');
                let div = match (*digits, max_subsec_digits) {
                    (1, 2) => 10,
                    (1, 3) => 100,
                    (2, 3) => 10,
                    _ => 1,
                };
                let val = subsec_ticks / div;
                match digits {
                    1 => {
                        let _ = write!(out, "{:01}", val);
                    }
                    2 => {
                        let _ = write!(out, "{:02}", val);
                    }
                    _ => {
                        let _ = write!(out, "{:03}", val);
                    }
                }
            }
            DatePiece::ElapsedHours(width) => {
                let prefix = if serial < 0.0 { "-" } else { "" };
                let _ = write!(out, "{}{:0width$}", prefix, elapsed_hours, width = *width);
            }
            DatePiece::ElapsedMinutes(width) => {
                let prefix = if serial < 0.0 { "-" } else { "" };
                let _ = write!(out, "{}{:0width$}", prefix, elapsed_mins, width = *width);
            }
            DatePiece::ElapsedSeconds(width) => {
                let prefix = if serial < 0.0 { "-" } else { "" };
                let _ = write!(out, "{}{:0width$}", prefix, elapsed_secs, width = *width);
            }
            DatePiece::AmPm { upper, short } => {
                let is_pm = hour24 >= 12;
                let raw = match (*short, is_pm) {
                    (false, false) => spec.am_text,
                    (false, true) => spec.pm_text,
                    (true, false) => spec.am_short,
                    (true, true) => spec.pm_short,
                };
                if raw.is_ascii() {
                    if *upper {
                        out.push_str(&raw.to_ascii_uppercase());
                    } else {
                        out.push_str(&raw.to_ascii_lowercase());
                    }
                } else {
                    out.push_str(raw);
                }
            }
            DatePiece::Literal(s) => out.push_str(s),
            DatePiece::FillRepeat(ch) => {
                fill_slot = Some((out.len(), *ch));
            }
        }
    }

    apply_fill_repeat(out, fill_slot, target_width)
}

fn resolve_display_ymd_and_wday(day_serial: i64, system: DateSystem) -> (i32, u8, u8, u8) {
    match system {
        DateSystem::Excel1900 => {
            if day_serial == 0 {
                return (1900, 1, 0, 6);
            }
            if day_serial == 60 {
                return (1900, 2, 29, 3);
            }
            let wday = (day_serial - 1).rem_euclid(7) as u8;
            if let Ok((y, m, d)) = serial_to_ymd_with_system(day_serial as f64, system) {
                (y, m as u8, d as u8, wday)
            } else {
                (1900, 1, 1, 0)
            }
        }
        DateSystem::Excel1904 => {
            if let Ok((y, m, d)) = serial_to_ymd_with_system(day_serial as f64, system) {
                let ud = civil_to_unix_days(y, m as i32, d as i32);
                let wday = (ud + 4).rem_euclid(7) as u8;
                (y, m as u8, d as u8, wday)
            } else {
                (1904, 1, 1, 5)
            }
        }
        DateSystem::Proleptic1900 => {
            if let Ok((y, m, d)) = serial_to_ymd_with_system(day_serial as f64, system) {
                let wday = if (1..60).contains(&day_serial) {
                    (day_serial - 1).rem_euclid(7) as u8
                } else if day_serial == 60 {
                    return (1900, 2, 29, 3);
                } else {
                    let ud = civil_to_unix_days(y, m as i32, d as i32);
                    (ud + 4).rem_euclid(7) as u8
                };
                (y, m as u8, d as u8, wday)
            } else {
                (1899, 12, 31, 0)
            }
        }
    }
}
