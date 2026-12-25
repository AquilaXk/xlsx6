use super::parser::{compile_num_fmt, DecorativePiece, DigitSlot, SectionBody};
use crate::builtin_styles::BuiltinNumFmtCategory;
use crate::locale::{CurrencyPlacement, GridLocaleId};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NegativeDisplayStyle {
    LeadingMinus,
    RedLeadingMinus,
    Parentheses,
    RedParentheses,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IsoCurrencySpec {
    pub iso_code: &'static str,
    pub symbol: &'static str,
    pub minor_digits: u8,
    pub default_lcid: u32,
    pub placement: CurrencyPlacement,
}

pub static ISO_4217_CURRENCIES: &[IsoCurrencySpec] = &[
    IsoCurrencySpec {
        iso_code: "USD",
        symbol: "$",
        minor_digits: 2,
        default_lcid: 0x0409,
        placement: CurrencyPlacement::PrefixNoSpace,
    },
    IsoCurrencySpec {
        iso_code: "EUR",
        symbol: "€",
        minor_digits: 2,
        default_lcid: 0x0407,
        placement: CurrencyPlacement::SuffixWithSpace,
    },
    IsoCurrencySpec {
        iso_code: "GBP",
        symbol: "£",
        minor_digits: 2,
        default_lcid: 0x0809,
        placement: CurrencyPlacement::PrefixNoSpace,
    },
    IsoCurrencySpec {
        iso_code: "KRW",
        symbol: "₩",
        minor_digits: 0,
        default_lcid: 0x0412,
        placement: CurrencyPlacement::PrefixNoSpace,
    },
    IsoCurrencySpec {
        iso_code: "JPY",
        symbol: "¥",
        minor_digits: 0,
        default_lcid: 0x0411,
        placement: CurrencyPlacement::PrefixNoSpace,
    },
    IsoCurrencySpec {
        iso_code: "CNY",
        symbol: "¥",
        minor_digits: 2,
        default_lcid: 0x0804,
        placement: CurrencyPlacement::PrefixNoSpace,
    },
    IsoCurrencySpec {
        iso_code: "HKD",
        symbol: "HK$",
        minor_digits: 2,
        default_lcid: 0x0C04,
        placement: CurrencyPlacement::PrefixNoSpace,
    },
    IsoCurrencySpec {
        iso_code: "TWD",
        symbol: "NT$",
        minor_digits: 2,
        default_lcid: 0x0404,
        placement: CurrencyPlacement::PrefixNoSpace,
    },
    IsoCurrencySpec {
        iso_code: "CAD",
        symbol: "CA$",
        minor_digits: 2,
        default_lcid: 0x1009,
        placement: CurrencyPlacement::PrefixNoSpace,
    },
    IsoCurrencySpec {
        iso_code: "AUD",
        symbol: "A$",
        minor_digits: 2,
        default_lcid: 0x0C09,
        placement: CurrencyPlacement::PrefixNoSpace,
    },
    IsoCurrencySpec {
        iso_code: "NZD",
        symbol: "NZ$",
        minor_digits: 2,
        default_lcid: 0x1409,
        placement: CurrencyPlacement::PrefixNoSpace,
    },
    IsoCurrencySpec {
        iso_code: "SGD",
        symbol: "S$",
        minor_digits: 2,
        default_lcid: 0x1004,
        placement: CurrencyPlacement::PrefixNoSpace,
    },
    IsoCurrencySpec {
        iso_code: "CHF",
        symbol: "CHF",
        minor_digits: 2,
        default_lcid: 0x0807,
        placement: CurrencyPlacement::PrefixWithSpace,
    },
    IsoCurrencySpec {
        iso_code: "SEK",
        symbol: "kr",
        minor_digits: 2,
        default_lcid: 0x041D,
        placement: CurrencyPlacement::SuffixWithSpace,
    },
    IsoCurrencySpec {
        iso_code: "NOK",
        symbol: "kr",
        minor_digits: 2,
        default_lcid: 0x0414,
        placement: CurrencyPlacement::PrefixWithSpace,
    },
    IsoCurrencySpec {
        iso_code: "DKK",
        symbol: "kr.",
        minor_digits: 2,
        default_lcid: 0x0406,
        placement: CurrencyPlacement::SuffixWithSpace,
    },
    IsoCurrencySpec {
        iso_code: "ISK",
        symbol: "kr",
        minor_digits: 0,
        default_lcid: 0x040F,
        placement: CurrencyPlacement::SuffixWithSpace,
    },
    IsoCurrencySpec {
        iso_code: "PLN",
        symbol: "zł",
        minor_digits: 2,
        default_lcid: 0x0415,
        placement: CurrencyPlacement::SuffixWithSpace,
    },
    IsoCurrencySpec {
        iso_code: "CZK",
        symbol: "Kč",
        minor_digits: 2,
        default_lcid: 0x0405,
        placement: CurrencyPlacement::SuffixWithSpace,
    },
    IsoCurrencySpec {
        iso_code: "HUF",
        symbol: "Ft",
        minor_digits: 0,
        default_lcid: 0x040E,
        placement: CurrencyPlacement::SuffixWithSpace,
    },
    IsoCurrencySpec {
        iso_code: "RON",
        symbol: "lei",
        minor_digits: 2,
        default_lcid: 0x0418,
        placement: CurrencyPlacement::SuffixWithSpace,
    },
    IsoCurrencySpec {
        iso_code: "BGN",
        symbol: "лв.",
        minor_digits: 2,
        default_lcid: 0x0402,
        placement: CurrencyPlacement::SuffixWithSpace,
    },
    IsoCurrencySpec {
        iso_code: "TRY",
        symbol: "₺",
        minor_digits: 2,
        default_lcid: 0x041F,
        placement: CurrencyPlacement::PrefixNoSpace,
    },
    IsoCurrencySpec {
        iso_code: "RUB",
        symbol: "₽",
        minor_digits: 2,
        default_lcid: 0x0419,
        placement: CurrencyPlacement::SuffixWithSpace,
    },
    IsoCurrencySpec {
        iso_code: "UAH",
        symbol: "₴",
        minor_digits: 2,
        default_lcid: 0x0422,
        placement: CurrencyPlacement::SuffixWithSpace,
    },
    IsoCurrencySpec {
        iso_code: "ILS",
        symbol: "₪",
        minor_digits: 2,
        default_lcid: 0x040D,
        placement: CurrencyPlacement::PrefixWithSpace,
    },
    IsoCurrencySpec {
        iso_code: "AED",
        symbol: "AED",
        minor_digits: 2,
        default_lcid: 0x3801,
        placement: CurrencyPlacement::PrefixWithSpace,
    },
    IsoCurrencySpec {
        iso_code: "SAR",
        symbol: "SAR",
        minor_digits: 2,
        default_lcid: 0x0401,
        placement: CurrencyPlacement::PrefixWithSpace,
    },
    IsoCurrencySpec {
        iso_code: "QAR",
        symbol: "QAR",
        minor_digits: 2,
        default_lcid: 0x4001,
        placement: CurrencyPlacement::PrefixWithSpace,
    },
    IsoCurrencySpec {
        iso_code: "KWD",
        symbol: "KD",
        minor_digits: 3,
        default_lcid: 0x3401,
        placement: CurrencyPlacement::PrefixWithSpace,
    },
    IsoCurrencySpec {
        iso_code: "BHD",
        symbol: "BD",
        minor_digits: 3,
        default_lcid: 0x3C01,
        placement: CurrencyPlacement::PrefixWithSpace,
    },
    IsoCurrencySpec {
        iso_code: "OMR",
        symbol: "OMR",
        minor_digits: 3,
        default_lcid: 0x2001,
        placement: CurrencyPlacement::PrefixWithSpace,
    },
    IsoCurrencySpec {
        iso_code: "JOD",
        symbol: "JD",
        minor_digits: 3,
        default_lcid: 0x2C01,
        placement: CurrencyPlacement::PrefixWithSpace,
    },
    IsoCurrencySpec {
        iso_code: "INR",
        symbol: "₹",
        minor_digits: 2,
        default_lcid: 0x4009,
        placement: CurrencyPlacement::PrefixNoSpace,
    },
    IsoCurrencySpec {
        iso_code: "PKR",
        symbol: "Rs",
        minor_digits: 2,
        default_lcid: 0x0420,
        placement: CurrencyPlacement::PrefixWithSpace,
    },
    IsoCurrencySpec {
        iso_code: "BDT",
        symbol: "৳",
        minor_digits: 2,
        default_lcid: 0x0845,
        placement: CurrencyPlacement::PrefixNoSpace,
    },
    IsoCurrencySpec {
        iso_code: "LKR",
        symbol: "Rs.",
        minor_digits: 2,
        default_lcid: 0x045B,
        placement: CurrencyPlacement::PrefixWithSpace,
    },
    IsoCurrencySpec {
        iso_code: "NPR",
        symbol: "रू",
        minor_digits: 2,
        default_lcid: 0x0461,
        placement: CurrencyPlacement::PrefixWithSpace,
    },
    IsoCurrencySpec {
        iso_code: "THB",
        symbol: "฿",
        minor_digits: 2,
        default_lcid: 0x041E,
        placement: CurrencyPlacement::PrefixNoSpace,
    },
    IsoCurrencySpec {
        iso_code: "VND",
        symbol: "₫",
        minor_digits: 0,
        default_lcid: 0x042A,
        placement: CurrencyPlacement::SuffixWithSpace,
    },
    IsoCurrencySpec {
        iso_code: "IDR",
        symbol: "Rp",
        minor_digits: 0,
        default_lcid: 0x0421,
        placement: CurrencyPlacement::PrefixNoSpace,
    },
    IsoCurrencySpec {
        iso_code: "MYR",
        symbol: "RM",
        minor_digits: 2,
        default_lcid: 0x043E,
        placement: CurrencyPlacement::PrefixNoSpace,
    },
    IsoCurrencySpec {
        iso_code: "PHP",
        symbol: "₱",
        minor_digits: 2,
        default_lcid: 0x3409,
        placement: CurrencyPlacement::PrefixNoSpace,
    },
    IsoCurrencySpec {
        iso_code: "MXN",
        symbol: "$",
        minor_digits: 2,
        default_lcid: 0x080A,
        placement: CurrencyPlacement::PrefixNoSpace,
    },
    IsoCurrencySpec {
        iso_code: "BRL",
        symbol: "R$",
        minor_digits: 2,
        default_lcid: 0x0416,
        placement: CurrencyPlacement::PrefixWithSpace,
    },
    IsoCurrencySpec {
        iso_code: "ARS",
        symbol: "$",
        minor_digits: 2,
        default_lcid: 0x2C0A,
        placement: CurrencyPlacement::PrefixWithSpace,
    },
    IsoCurrencySpec {
        iso_code: "CLP",
        symbol: "$",
        minor_digits: 0,
        default_lcid: 0x340A,
        placement: CurrencyPlacement::PrefixNoSpace,
    },
    IsoCurrencySpec {
        iso_code: "COP",
        symbol: "$",
        minor_digits: 0,
        default_lcid: 0x240A,
        placement: CurrencyPlacement::PrefixWithSpace,
    },
    IsoCurrencySpec {
        iso_code: "PEN",
        symbol: "S/",
        minor_digits: 2,
        default_lcid: 0x280A,
        placement: CurrencyPlacement::PrefixWithSpace,
    },
    IsoCurrencySpec {
        iso_code: "UYU",
        symbol: "$U",
        minor_digits: 2,
        default_lcid: 0x380A,
        placement: CurrencyPlacement::PrefixWithSpace,
    },
    IsoCurrencySpec {
        iso_code: "CRC",
        symbol: "₡",
        minor_digits: 2,
        default_lcid: 0x140A,
        placement: CurrencyPlacement::PrefixNoSpace,
    },
    IsoCurrencySpec {
        iso_code: "GTQ",
        symbol: "Q",
        minor_digits: 2,
        default_lcid: 0x100A,
        placement: CurrencyPlacement::PrefixNoSpace,
    },
    IsoCurrencySpec {
        iso_code: "ZAR",
        symbol: "R",
        minor_digits: 2,
        default_lcid: 0x1C09,
        placement: CurrencyPlacement::PrefixWithSpace,
    },
    IsoCurrencySpec {
        iso_code: "NGN",
        symbol: "₦",
        minor_digits: 2,
        default_lcid: 0x4C09,
        placement: CurrencyPlacement::PrefixNoSpace,
    },
    IsoCurrencySpec {
        iso_code: "KES",
        symbol: "KSh",
        minor_digits: 2,
        default_lcid: 0x0441,
        placement: CurrencyPlacement::PrefixWithSpace,
    },
    IsoCurrencySpec {
        iso_code: "GHS",
        symbol: "GH₵",
        minor_digits: 2,
        default_lcid: 0x0409,
        placement: CurrencyPlacement::PrefixNoSpace,
    },
    IsoCurrencySpec {
        iso_code: "EGP",
        symbol: "E£",
        minor_digits: 2,
        default_lcid: 0x0C01,
        placement: CurrencyPlacement::PrefixWithSpace,
    },
    IsoCurrencySpec {
        iso_code: "MAD",
        symbol: "MAD",
        minor_digits: 2,
        default_lcid: 0x1801,
        placement: CurrencyPlacement::SuffixWithSpace,
    },
    IsoCurrencySpec {
        iso_code: "TND",
        symbol: "DT",
        minor_digits: 3,
        default_lcid: 0x1C01,
        placement: CurrencyPlacement::SuffixWithSpace,
    },
    IsoCurrencySpec {
        iso_code: "KZT",
        symbol: "₸",
        minor_digits: 2,
        default_lcid: 0x043F,
        placement: CurrencyPlacement::SuffixWithSpace,
    },
];

pub fn lookup_iso_currency(iso_code: &str) -> Option<&'static IsoCurrencySpec> {
    let trimmed = iso_code.trim();
    ISO_4217_CURRENCIES
        .iter()
        .find(|c| c.iso_code.eq_ignore_ascii_case(trimmed))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LcidEntry {
    pub lcid: u32,
    pub bcp47: &'static str,
    pub english_name: &'static str,
    pub grid_locale: GridLocaleId,
}

pub static WINDOWS_LCID_CATALOG: &[LcidEntry] = &[
    LcidEntry {
        lcid: 0x0409,
        bcp47: "en-US",
        english_name: "English (United States)",
        grid_locale: GridLocaleId::EnUs,
    },
    LcidEntry {
        lcid: 0x0809,
        bcp47: "en-GB",
        english_name: "English (United Kingdom)",
        grid_locale: GridLocaleId::EnGb,
    },
    LcidEntry {
        lcid: 0x0C09,
        bcp47: "en-AU",
        english_name: "English (Australia)",
        grid_locale: GridLocaleId::EnAu,
    },
    LcidEntry {
        lcid: 0x1009,
        bcp47: "en-CA",
        english_name: "English (Canada)",
        grid_locale: GridLocaleId::EnCa,
    },
    LcidEntry {
        lcid: 0x1409,
        bcp47: "en-NZ",
        english_name: "English (New Zealand)",
        grid_locale: GridLocaleId::EnAu,
    },
    LcidEntry {
        lcid: 0x1809,
        bcp47: "en-IE",
        english_name: "English (Ireland)",
        grid_locale: GridLocaleId::EnGb,
    },
    LcidEntry {
        lcid: 0x1C09,
        bcp47: "en-ZA",
        english_name: "English (South Africa)",
        grid_locale: GridLocaleId::EnGb,
    },
    LcidEntry {
        lcid: 0x3409,
        bcp47: "en-PH",
        english_name: "English (Philippines)",
        grid_locale: GridLocaleId::EnUs,
    },
    LcidEntry {
        lcid: 0x4009,
        bcp47: "en-IN",
        english_name: "English (India)",
        grid_locale: GridLocaleId::EnGb,
    },
    LcidEntry {
        lcid: 0x4409,
        bcp47: "en-MY",
        english_name: "English (Malaysia)",
        grid_locale: GridLocaleId::EnGb,
    },
    LcidEntry {
        lcid: 0x4809,
        bcp47: "en-SG",
        english_name: "English (Singapore)",
        grid_locale: GridLocaleId::EnGb,
    },
    LcidEntry {
        lcid: 0x0412,
        bcp47: "ko-KR",
        english_name: "Korean (Korea)",
        grid_locale: GridLocaleId::KoKr,
    },
    LcidEntry {
        lcid: 0x0411,
        bcp47: "ja-JP",
        english_name: "Japanese (Japan)",
        grid_locale: GridLocaleId::JaJp,
    },
    LcidEntry {
        lcid: 0x0407,
        bcp47: "de-DE",
        english_name: "German (Germany)",
        grid_locale: GridLocaleId::DeDe,
    },
    LcidEntry {
        lcid: 0x0807,
        bcp47: "de-CH",
        english_name: "German (Switzerland)",
        grid_locale: GridLocaleId::DeCh,
    },
    LcidEntry {
        lcid: 0x0C07,
        bcp47: "de-AT",
        english_name: "German (Austria)",
        grid_locale: GridLocaleId::DeAt,
    },
    LcidEntry {
        lcid: 0x1007,
        bcp47: "de-LU",
        english_name: "German (Luxembourg)",
        grid_locale: GridLocaleId::DeDe,
    },
    LcidEntry {
        lcid: 0x1407,
        bcp47: "de-LI",
        english_name: "German (Liechtenstein)",
        grid_locale: GridLocaleId::DeCh,
    },
    LcidEntry {
        lcid: 0x040C,
        bcp47: "fr-FR",
        english_name: "French (France)",
        grid_locale: GridLocaleId::FrFr,
    },
    LcidEntry {
        lcid: 0x080C,
        bcp47: "fr-BE",
        english_name: "French (Belgium)",
        grid_locale: GridLocaleId::FrFr,
    },
    LcidEntry {
        lcid: 0x0C0C,
        bcp47: "fr-CA",
        english_name: "French (Canada)",
        grid_locale: GridLocaleId::FrCa,
    },
    LcidEntry {
        lcid: 0x100C,
        bcp47: "fr-CH",
        english_name: "French (Switzerland)",
        grid_locale: GridLocaleId::FrCh,
    },
    LcidEntry {
        lcid: 0x140C,
        bcp47: "fr-LU",
        english_name: "French (Luxembourg)",
        grid_locale: GridLocaleId::FrFr,
    },
    LcidEntry {
        lcid: 0x180C,
        bcp47: "fr-MC",
        english_name: "French (Monaco)",
        grid_locale: GridLocaleId::FrFr,
    },
    LcidEntry {
        lcid: 0x040A,
        bcp47: "es-ES-tradnl",
        english_name: "Spanish (Spain, Traditional)",
        grid_locale: GridLocaleId::EsEs,
    },
    LcidEntry {
        lcid: 0x0C0A,
        bcp47: "es-ES",
        english_name: "Spanish (Spain)",
        grid_locale: GridLocaleId::EsEs,
    },
    LcidEntry {
        lcid: 0x080A,
        bcp47: "es-MX",
        english_name: "Spanish (Mexico)",
        grid_locale: GridLocaleId::EsMx,
    },
    LcidEntry {
        lcid: 0x100A,
        bcp47: "es-GT",
        english_name: "Spanish (Guatemala)",
        grid_locale: GridLocaleId::EsMx,
    },
    LcidEntry {
        lcid: 0x140A,
        bcp47: "es-CR",
        english_name: "Spanish (Costa Rica)",
        grid_locale: GridLocaleId::EsMx,
    },
    LcidEntry {
        lcid: 0x180A,
        bcp47: "es-PA",
        english_name: "Spanish (Panama)",
        grid_locale: GridLocaleId::EsMx,
    },
    LcidEntry {
        lcid: 0x1C0A,
        bcp47: "es-DO",
        english_name: "Spanish (Dominican Republic)",
        grid_locale: GridLocaleId::EsMx,
    },
    LcidEntry {
        lcid: 0x200A,
        bcp47: "es-VE",
        english_name: "Spanish (Venezuela)",
        grid_locale: GridLocaleId::EsAr,
    },
    LcidEntry {
        lcid: 0x240A,
        bcp47: "es-CO",
        english_name: "Spanish (Colombia)",
        grid_locale: GridLocaleId::EsAr,
    },
    LcidEntry {
        lcid: 0x280A,
        bcp47: "es-PE",
        english_name: "Spanish (Peru)",
        grid_locale: GridLocaleId::EsAr,
    },
    LcidEntry {
        lcid: 0x2C0A,
        bcp47: "es-AR",
        english_name: "Spanish (Argentina)",
        grid_locale: GridLocaleId::EsAr,
    },
    LcidEntry {
        lcid: 0x300A,
        bcp47: "es-EC",
        english_name: "Spanish (Ecuador)",
        grid_locale: GridLocaleId::EsMx,
    },
    LcidEntry {
        lcid: 0x340A,
        bcp47: "es-CL",
        english_name: "Spanish (Chile)",
        grid_locale: GridLocaleId::EsAr,
    },
    LcidEntry {
        lcid: 0x380A,
        bcp47: "es-UY",
        english_name: "Spanish (Uruguay)",
        grid_locale: GridLocaleId::EsAr,
    },
    LcidEntry {
        lcid: 0x3C0A,
        bcp47: "es-PY",
        english_name: "Spanish (Paraguay)",
        grid_locale: GridLocaleId::EsAr,
    },
    LcidEntry {
        lcid: 0x400A,
        bcp47: "es-BO",
        english_name: "Spanish (Bolivia)",
        grid_locale: GridLocaleId::EsAr,
    },
    LcidEntry {
        lcid: 0x440A,
        bcp47: "es-SV",
        english_name: "Spanish (El Salvador)",
        grid_locale: GridLocaleId::EsMx,
    },
    LcidEntry {
        lcid: 0x480A,
        bcp47: "es-HN",
        english_name: "Spanish (Honduras)",
        grid_locale: GridLocaleId::EsMx,
    },
    LcidEntry {
        lcid: 0x4C0A,
        bcp47: "es-NI",
        english_name: "Spanish (Nicaragua)",
        grid_locale: GridLocaleId::EsMx,
    },
    LcidEntry {
        lcid: 0x500A,
        bcp47: "es-PR",
        english_name: "Spanish (Puerto Rico)",
        grid_locale: GridLocaleId::EsMx,
    },
    LcidEntry {
        lcid: 0x540A,
        bcp47: "es-US",
        english_name: "Spanish (United States)",
        grid_locale: GridLocaleId::EsMx,
    },
];

pub fn lookup_windows_lcid(lcid: u32) -> Option<&'static LcidEntry> {
    let low = lcid & 0xFFFF;
    WINDOWS_LCID_CATALOG.iter().find(|e| e.lcid == low)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NumFmtDescriptor {
    pub category: BuiltinNumFmtCategory,
    pub decimal_places: usize,
    pub use_grouping: bool,
    pub percent_count: u32,
    pub trailing_comma_divisors: u32,
    pub currency_symbol: Option<String>,
    pub has_negative_red: bool,
    pub has_negative_parens: bool,
    pub section_count: usize,
}

pub fn inspect_num_fmt(code: &str, locale: GridLocaleId) -> NumFmtDescriptor {
    let compiled = compile_num_fmt(code, locale);
    let section_count = compiled.sections.len();
    let has_negative_red = compiled
        .sections
        .get(1)
        .and_then(|s| s.color)
        .map(|c| c.color_index_1_to_56 == 3)
        .unwrap_or(false);

    let has_negative_parens = compiled
        .sections
        .get(1)
        .map(|s| section_contains_parens(&s.body))
        .unwrap_or(false);

    let first = match compiled.sections.first() {
        Some(s) => s,
        None => {
            return NumFmtDescriptor {
                category: BuiltinNumFmtCategory::General,
                decimal_places: 0,
                use_grouping: false,
                percent_count: 0,
                trailing_comma_divisors: 0,
                currency_symbol: None,
                has_negative_red: false,
                has_negative_parens: false,
                section_count: 0,
            };
        }
    };

    match &first.body {
        SectionBody::General { .. } | SectionBody::Empty => NumFmtDescriptor {
            category: BuiltinNumFmtCategory::General,
            decimal_places: 0,
            use_grouping: false,
            percent_count: 0,
            trailing_comma_divisors: 0,
            currency_symbol: None,
            has_negative_red,
            has_negative_parens,
            section_count,
        },
        SectionBody::TextTemplate(_) => NumFmtDescriptor {
            category: BuiltinNumFmtCategory::Text,
            decimal_places: 0,
            use_grouping: false,
            percent_count: 0,
            trailing_comma_divisors: 0,
            currency_symbol: None,
            has_negative_red,
            has_negative_parens,
            section_count,
        },
        SectionBody::Scientific(pat) => NumFmtDescriptor {
            category: BuiltinNumFmtCategory::Scientific,
            decimal_places: pat.frac_slots.len(),
            use_grouping: false,
            percent_count: 0,
            trailing_comma_divisors: 0,
            currency_symbol: None,
            has_negative_red,
            has_negative_parens,
            section_count,
        },
        SectionBody::Fraction(_) => NumFmtDescriptor {
            category: BuiltinNumFmtCategory::Fraction,
            decimal_places: 0,
            use_grouping: false,
            percent_count: 0,
            trailing_comma_divisors: 0,
            currency_symbol: None,
            has_negative_red,
            has_negative_parens,
            section_count,
        },
        SectionBody::DateTime { pieces, .. } => {
            let has_elapsed = pieces.iter().any(|p| {
                matches!(
                    p,
                    super::parser::DatePiece::ElapsedHours(_)
                        | super::parser::DatePiece::ElapsedMinutes(_)
                        | super::parser::DatePiece::ElapsedSeconds(_)
                )
            });
            let has_ymd = pieces.iter().any(|p| {
                matches!(
                    p,
                    super::parser::DatePiece::Year2
                        | super::parser::DatePiece::Year4
                        | super::parser::DatePiece::EraYear(_)
                        | super::parser::DatePiece::MonthNum1
                        | super::parser::DatePiece::MonthNum2
                        | super::parser::DatePiece::MonthShort
                        | super::parser::DatePiece::MonthFull
                        | super::parser::DatePiece::DayNum1
                        | super::parser::DatePiece::DayNum2
                )
            });
            let has_hms = pieces.iter().any(|p| {
                matches!(
                    p,
                    super::parser::DatePiece::Hour1
                        | super::parser::DatePiece::Hour2
                        | super::parser::DatePiece::Minute1
                        | super::parser::DatePiece::Minute2
                        | super::parser::DatePiece::Second1
                        | super::parser::DatePiece::Second2
                )
            });
            let category = if has_elapsed {
                BuiltinNumFmtCategory::ElapsedTime
            } else if has_ymd && has_hms {
                BuiltinNumFmtCategory::DateTime
            } else if has_hms {
                BuiltinNumFmtCategory::Time
            } else {
                BuiltinNumFmtCategory::Date
            };
            NumFmtDescriptor {
                category,
                decimal_places: 0,
                use_grouping: false,
                percent_count: 0,
                trailing_comma_divisors: 0,
                currency_symbol: None,
                has_negative_red,
                has_negative_parens,
                section_count,
            }
        }
        SectionBody::Numeric(pat) => {
            let decimal_places = pat.frac_slots.len();
            let has_fill = pat
                .prefix
                .iter()
                .chain(pat.suffix.iter())
                .any(|p| matches!(p, DecorativePiece::FillRepeat(_)));
            let currency_symbol = detect_currency_in_pieces(&pat.prefix)
                .or_else(|| detect_currency_in_pieces(&pat.suffix));
            let category = if pat.percent_count > 0 {
                BuiltinNumFmtCategory::Percentage
            } else if has_fill && currency_symbol.is_some() {
                BuiltinNumFmtCategory::Accounting
            } else if currency_symbol.is_some() {
                BuiltinNumFmtCategory::Currency
            } else if pat.use_grouping {
                BuiltinNumFmtCategory::Grouped
            } else if decimal_places > 0 {
                BuiltinNumFmtCategory::FixedDecimal
            } else {
                BuiltinNumFmtCategory::Integer
            };
            NumFmtDescriptor {
                category,
                decimal_places,
                use_grouping: pat.use_grouping,
                percent_count: pat.percent_count,
                trailing_comma_divisors: pat.trailing_comma_divisors,
                currency_symbol,
                has_negative_red,
                has_negative_parens,
                section_count,
            }
        }
    }
}

fn section_contains_parens(body: &SectionBody) -> bool {
    match body {
        SectionBody::Numeric(pat) => {
            let has_open = pat
                .prefix
                .iter()
                .any(|p| matches!(p, DecorativePiece::Literal(s) if s.contains('(')));
            let has_close = pat
                .suffix
                .iter()
                .any(|p| matches!(p, DecorativePiece::Literal(s) if s.contains(')')));
            has_open && has_close
        }
        _ => false,
    }
}

fn detect_currency_in_pieces(pieces: &[DecorativePiece]) -> Option<String> {
    let known = [
        "$", "€", "£", "₩", "¥", "₹", "₽", "₺", "₪", "₫", "₱", "฿", "₴", "₦", "₸", "₡", "CHF",
        "HK$", "NT$", "CA$", "A$", "NZ$", "S$", "R$",
    ];
    for p in pieces {
        match p {
            DecorativePiece::Currency(s) => return Some(s.clone()),
            DecorativePiece::Literal(s) => {
                for &k in &known {
                    if s.contains(k) {
                        return Some(k.to_owned());
                    }
                }
            }
            _ => {}
        }
    }
    None
}

pub fn build_currency_format_code(
    iso_code: &str,
    decimals_override: Option<usize>,
    neg_style: NegativeDisplayStyle,
) -> String {
    let spec = lookup_iso_currency(iso_code).unwrap_or(&ISO_4217_CURRENCIES[0]);
    let decimals = decimals_override.unwrap_or(spec.minor_digits as usize);
    let frac = if decimals == 0 {
        String::new()
    } else {
        format!(".{}", "0".repeat(decimals))
    };
    let core = format!("#,##0{}", frac);
    let sym_tok = if spec.symbol == "$" && spec.default_lcid == 0x0409 {
        "$".to_owned()
    } else {
        format!("[${}-{:X}]", spec.symbol, spec.default_lcid)
    };
    let pos = match spec.placement {
        CurrencyPlacement::PrefixNoSpace => format!("{}{}", sym_tok, core),
        CurrencyPlacement::PrefixWithSpace => format!("{} {}", sym_tok, core),
        CurrencyPlacement::SuffixNoSpace => format!("{}{}", core, sym_tok),
        CurrencyPlacement::SuffixWithSpace => format!("{} {}", core, sym_tok),
    };
    match neg_style {
        NegativeDisplayStyle::LeadingMinus => format!("{};-{}", pos, pos),
        NegativeDisplayStyle::RedLeadingMinus => format!("{};[Red]-{}", pos, pos),
        NegativeDisplayStyle::Parentheses => format!("{}_);({})", pos, pos),
        NegativeDisplayStyle::RedParentheses => format!("{}_);[Red]({})", pos, pos),
    }
}

pub fn build_accounting_format_code(iso_code: &str, decimals_override: Option<usize>) -> String {
    let spec = lookup_iso_currency(iso_code).unwrap_or(&ISO_4217_CURRENCIES[0]);
    let decimals = decimals_override.unwrap_or(spec.minor_digits as usize);
    let frac = if decimals == 0 {
        String::new()
    } else {
        format!(".{}", "0".repeat(decimals))
    };
    let zero_q = "?".repeat(decimals);
    let zero_dash = if decimals == 0 {
        "\"-\"".to_owned()
    } else {
        format!("\"-\"{}", zero_q)
    };
    let sym_tok = if spec.symbol == "$" && spec.default_lcid == 0x0409 {
        "$".to_owned()
    } else {
        format!("[${}-{:X}]", spec.symbol, spec.default_lcid)
    };
    match spec.placement {
        CurrencyPlacement::PrefixNoSpace | CurrencyPlacement::PrefixWithSpace => format!(
            "_({}* #,##0{}_);_({}* (#,##0{});_({}* {}_);_(@_)",
            sym_tok, frac, sym_tok, frac, sym_tok, zero_dash
        ),
        CurrencyPlacement::SuffixNoSpace | CurrencyPlacement::SuffixWithSpace => format!(
            "_(* #,##0{} {}_);_(* (#,##0{} {});_(* {} {}_);_(@_)",
            frac, sym_tok, frac, sym_tok, zero_dash, sym_tok
        ),
    }
}

pub fn adjust_format_decimal_places(
    current_code: Option<&str>,
    sample_value: Option<f64>,
    delta: i32,
    locale: GridLocaleId,
) -> String {
    let code = current_code.unwrap_or("General");
    let desc = inspect_num_fmt(code, locale);
    let cur_dec = if desc.category == BuiltinNumFmtCategory::General {
        if let Some(v) = sample_value {
            let s = super::number::format_general_number(v, locale, None);
            let sep = locale.spec().decimal_sep;
            s.split_once(sep).map(|(_, f)| f.len()).unwrap_or(0)
        } else {
            0
        }
    } else {
        desc.decimal_places
    };

    let next_dec = ((cur_dec as i32) + delta).clamp(0, 30) as usize;
    let frac = if next_dec == 0 {
        String::new()
    } else {
        format!(".{}", "0".repeat(next_dec))
    };

    match desc.category {
        BuiltinNumFmtCategory::Percentage => format!("0{}%", frac),
        BuiltinNumFmtCategory::Scientific => format!("0{}E+00", frac),
        BuiltinNumFmtCategory::Currency => {
            let sym = desc.currency_symbol.as_deref().unwrap_or("$");
            let q_sym = if sym == "$" {
                "$".to_owned()
            } else {
                format!("\"{}\"", sym)
            };
            let pos = format!("{}#,##0{}", q_sym, frac);
            match (desc.has_negative_red, desc.has_negative_parens) {
                (true, true) => format!("{}_);[Red]({})", pos, pos),
                (false, true) => format!("{}_);({})", pos, pos),
                (true, false) => format!("{};[Red]-{}", pos, pos),
                (false, false) => format!("{};-{}", pos, pos),
            }
        }
        BuiltinNumFmtCategory::Accounting => {
            let sym = desc.currency_symbol.as_deref().unwrap_or("$");
            let iso = ISO_4217_CURRENCIES
                .iter()
                .find(|c| c.symbol == sym)
                .map(|c| c.iso_code)
                .unwrap_or("USD");
            build_accounting_format_code(iso, Some(next_dec))
        }
        _ => {
            let _ = DigitSlot::Zero;
            if desc.use_grouping {
                format!("#,##0{}", frac)
            } else {
                format!("0{}", frac)
            }
        }
    }
}
