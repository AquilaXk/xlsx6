#![forbid(unsafe_code)]

use xlsx6_grid::formatter::fractions::best_rational_approx as approx_rat;
use xlsx6_grid::{
    format_cell_value, format_iso8601_in_tz, parse_iso8601_to_utc_serial, parse_tz_spec,
    serial_tz_to_utc, serial_utc_to_tz, tz_offset_minutes_at_utc_serial, ymd_to_serial_with_system,
    CellValue, DateSystem, GridLocaleId, IANA_TIMEZONES,
};

#[test]
fn datetime_format_codes_and_1900_leap_bug_oracle() {
    let cases = [
        (0.0, "yyyy-mm-dd", "1900-01-00"),
        (1.0, "yyyy-mm-dd dddd", "1900-01-01 Sunday"),
        (59.0, "yyyy-mm-dd", "1900-02-28"),
        (60.0, "yyyy-mm-dd", "1900-02-29"),
        (61.0, "yyyy-mm-dd dddd", "1900-03-01 Thursday"),
        (45292.0, "yyyy-mm-dd", "2024-01-01"),
        (45351.0, "mmmm d, yyyy", "February 29, 2024"),
        (45351.5625, "yyyy-mm-dd hh:mm:ss", "2024-02-29 13:30:00"),
        (1.5, "[h]:mm:ss", "36:00:00"),
        (0.25, "h:mm AM/PM", "6:00 AM"),
        (0.75, "h:mm AM/PM", "6:00 PM"),
    ];

    for (serial, fmt, expected) in cases {
        let got = format_cell_value(
            &CellValue::Number(serial),
            Some(fmt),
            GridLocaleId::EnUs,
            DateSystem::Excel1900,
        );
        assert_eq!(got.text, expected, "serial={serial} fmt={fmt}");
    }

    // Century & leap-year sweep across 1900..=2100
    let milestones = [
        (1900, 3, 1, 61.0),
        (1904, 2, 29, 1521.0),
        (1999, 12, 31, 36525.0),
        (2000, 2, 29, 36585.0),
        (2020, 2, 29, 43890.0),
        (2024, 2, 29, 45351.0),
        (2100, 3, 1, 73110.0),
    ];
    for (y, m, d, expected_serial) in milestones {
        let ser = ymd_to_serial_with_system(y, m, d, DateSystem::Excel1900).unwrap();
        assert_eq!(ser, expected_serial, "{y}-{m:02}-{d:02}");
        let iso = format_cell_value(
            &CellValue::Number(ser),
            Some("yyyy-mm-dd"),
            GridLocaleId::EnUs,
            DateSystem::Excel1900,
        );
        assert_eq!(iso.text, format!("{y:04}-{m:02}-{d:02}"));
    }

    // 1904 epoch shift
    let s1904 = ymd_to_serial_with_system(1904, 1, 1, DateSystem::Excel1904).unwrap();
    assert_eq!(s1904, 0.0);
    assert_eq!(
        format_cell_value(
            &CellValue::Number(0.0),
            Some("yyyy-mm-dd"),
            GridLocaleId::EnUs,
            DateSystem::Excel1904,
        )
        .text,
        "1904-01-01"
    );
}

#[test]
fn fraction_formats_and_stern_brocot_exact_convergents() {
    let frac_cases = [
        (0.5, "# ?/?", " 1/2"),
        (1.25, "# ?/?", "1 1/4"),
        (3.75, "# ?/?", "3 3/4"),
        (-2.5, "# ?/?", "-2 1/2"),
        (0.3333333333, "# ?/?", " 1/3"),
        (0.125, "# ?/8", " 1/8"),
        (2.375, "# ?/8", "2 3/8"),
        (0.625, "# ??/16", " 10/16"),
    ];
    for (val, fmt, expected) in frac_cases {
        let got = format_cell_value(
            &CellValue::Number(val),
            Some(fmt),
            GridLocaleId::EnUs,
            DateSystem::Excel1900,
        );
        assert_eq!(got.text, expected, "val={val} fmt={fmt}");
    }

    // Exhaustive coprime rational sweep p/q for q in 2..=15
    fn gcd(mut a: u64, mut b: u64) -> u64 {
        while b != 0 {
            let t = a % b;
            a = b;
            b = t;
        }
        a
    }
    for q in 2u64..=15 {
        for p in 1..q {
            if gcd(p, q) == 1 {
                let (rp, rq) = approx_rat((p as f64) / (q as f64), q);
                assert_eq!((rp, rq), (p, q), "failed convergent for {p}/{q}");
            }
        }
    }
}

#[test]
fn all_iana_timezones_iso8601_and_utc_roundtrip() {
    assert!(!IANA_TIMEZONES.is_empty());
    let winter_utc = ymd_to_serial_with_system(2026, 1, 15, DateSystem::Excel1900).unwrap() + 0.5;
    let summer_utc = ymd_to_serial_with_system(2026, 7, 15, DateSystem::Excel1900).unwrap() + 0.5;

    for tz in IANA_TIMEZONES {
        let parsed_tz = parse_tz_spec(tz.name)
            .unwrap_or_else(|| panic!("parse_tz_spec failed for {}", tz.name));

        for &utc_serial in &[winter_utc, summer_utc] {
            let off = tz_offset_minutes_at_utc_serial(parsed_tz, utc_serial, DateSystem::Excel1900);
            assert!(
                (-720..=840).contains(&off),
                "out-of-range offset {off} for {}",
                tz.name
            );

            let local = serial_utc_to_tz(utc_serial, parsed_tz, DateSystem::Excel1900);
            let back = serial_tz_to_utc(local, parsed_tz, DateSystem::Excel1900);
            assert!(
                (back - utc_serial).abs() < 1e-6,
                "UTC<->TZ roundtrip drift for {}: {} vs {}",
                tz.name,
                back,
                utc_serial
            );

            let iso = format_iso8601_in_tz(utc_serial, parsed_tz, DateSystem::Excel1900)
                .unwrap_or_else(|| panic!("format_iso8601_in_tz failed for {}", tz.name));
            let reparsed = parse_iso8601_to_utc_serial(&iso, DateSystem::Excel1900)
                .unwrap_or_else(|| panic!("ISO8601 reparse failed for {} -> {iso}", tz.name));
            assert!(
                (reparsed - utc_serial).abs() < 1e-5,
                "ISO8601 roundtrip drift for {}: {iso}",
                tz.name
            );
        }
    }
}
