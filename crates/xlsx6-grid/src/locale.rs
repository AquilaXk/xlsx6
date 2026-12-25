pub mod de;
pub mod en;
pub mod es;
pub mod fr;
pub mod ja;
pub mod ko;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum GridLocaleId {
    #[default]
    EnUs,
    EnGb,
    EnAu,
    EnCa,
    KoKr,
    JaJp,
    DeDe,
    DeAt,
    DeCh,
    FrFr,
    FrCa,
    FrCh,
    EsEs,
    EsMx,
    EsAr,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DateOrder {
    Mdy,
    Dmy,
    Ymd,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CurrencyPlacement {
    PrefixNoSpace,
    PrefixWithSpace,
    SuffixNoSpace,
    SuffixWithSpace,
}

#[derive(Debug, Clone, Copy)]
pub struct LocaleSpec {
    pub id: GridLocaleId,
    pub bcp47: &'static str,
    pub primary_lcid: u32,
    pub decimal_sep: char,
    pub group_sep: char,
    pub alt_group_sep: Option<char>,
    pub list_sep: char,
    pub array_col_sep: char,
    pub array_row_sep: char,
    pub date_sep: char,
    pub time_sep: char,
    pub date_order: DateOrder,
    pub currency_symbol: &'static str,
    pub currency_code: &'static str,
    pub currency_placement: CurrencyPlacement,
    pub bool_true: &'static str,
    pub bool_false: &'static str,
    pub am_text: &'static str,
    pub pm_text: &'static str,
    pub am_short: &'static str,
    pub pm_short: &'static str,
    pub months_full: [&'static str; 12],
    pub months_genitive: [&'static str; 12],
    pub months_short: [&'static str; 12],
    pub months_narrow: [&'static str; 12],
    pub weekdays_full: [&'static str; 7],
    pub weekdays_short: [&'static str; 7],
    pub weekdays_narrow: [&'static str; 7],
    pub short_date_format: &'static str,
    pub long_date_format: &'static str,
    pub short_time_format: &'static str,
    pub long_time_format: &'static str,
    pub datetime_format: &'static str,
}

impl GridLocaleId {
    pub fn spec(self) -> &'static LocaleSpec {
        match self {
            GridLocaleId::EnUs => &en::EN_US_LOCALE,
            GridLocaleId::EnGb => &en::EN_GB_LOCALE,
            GridLocaleId::EnAu => &en::EN_AU_LOCALE,
            GridLocaleId::EnCa => &en::EN_CA_LOCALE,
            GridLocaleId::KoKr => &ko::KO_KR_LOCALE,
            GridLocaleId::JaJp => &ja::JA_JP_LOCALE,
            GridLocaleId::DeDe => &de::DE_DE_LOCALE,
            GridLocaleId::DeAt => &de::DE_AT_LOCALE,
            GridLocaleId::DeCh => &de::DE_CH_LOCALE,
            GridLocaleId::FrFr => &fr::FR_FR_LOCALE,
            GridLocaleId::FrCa => &fr::FR_CA_LOCALE,
            GridLocaleId::FrCh => &fr::FR_CH_LOCALE,
            GridLocaleId::EsEs => &es::ES_ES_LOCALE,
            GridLocaleId::EsMx => &es::ES_MX_LOCALE,
            GridLocaleId::EsAr => &es::ES_AR_LOCALE,
        }
    }

    pub fn from_bcp47(tag: &str) -> Option<Self> {
        let norm = tag.trim().replace('_', "-").to_ascii_lowercase();
        match norm.as_str() {
            "en" | "en-us" => Some(GridLocaleId::EnUs),
            "en-gb" | "en-uk" | "en-ie" => Some(GridLocaleId::EnGb),
            "en-au" | "en-nz" => Some(GridLocaleId::EnAu),
            "en-ca" => Some(GridLocaleId::EnCa),
            "ko" | "ko-kr" => Some(GridLocaleId::KoKr),
            "ja" | "ja-jp" => Some(GridLocaleId::JaJp),
            "de" | "de-de" => Some(GridLocaleId::DeDe),
            "de-at" => Some(GridLocaleId::DeAt),
            "de-ch" | "de-li" => Some(GridLocaleId::DeCh),
            "fr" | "fr-fr" | "fr-be" | "fr-lu" => Some(GridLocaleId::FrFr),
            "fr-ca" => Some(GridLocaleId::FrCa),
            "fr-ch" => Some(GridLocaleId::FrCh),
            "es" | "es-es" => Some(GridLocaleId::EsEs),
            "es-mx" | "es-us" | "es-gt" | "es-cr" | "es-pa" => Some(GridLocaleId::EsMx),
            "es-ar" | "es-cl" | "es-co" | "es-pe" | "es-uy" => Some(GridLocaleId::EsAr),
            _ => None,
        }
    }

    pub fn from_lcid(lcid: u32) -> Option<Self> {
        if let Some(entry) = crate::formatter::catalog::lookup_windows_lcid(lcid) {
            return Some(entry.grid_locale);
        }
        let lang_sub = lcid & 0xFFFF;
        match lang_sub {
            0x0409 => Some(GridLocaleId::EnUs),
            0x0809 | 0x1809 => Some(GridLocaleId::EnGb),
            0x0C09 | 0x1409 => Some(GridLocaleId::EnAu),
            0x1009 => Some(GridLocaleId::EnCa),
            0x0412 => Some(GridLocaleId::KoKr),
            0x0411 => Some(GridLocaleId::JaJp),
            0x0407 => Some(GridLocaleId::DeDe),
            0x0C07 => Some(GridLocaleId::DeAt),
            0x0807 => Some(GridLocaleId::DeCh),
            0x040C | 0x080C => Some(GridLocaleId::FrFr),
            0x0C0C => Some(GridLocaleId::FrCa),
            0x100C => Some(GridLocaleId::FrCh),
            0x0C0A | 0x040A => Some(GridLocaleId::EsEs),
            0x080A => Some(GridLocaleId::EsMx),
            0x2C0A | 0x340A | 0x240A => Some(GridLocaleId::EsAr),
            _ => match lang_sub & 0x03FF {
                0x09 => Some(GridLocaleId::EnUs),
                0x12 => Some(GridLocaleId::KoKr),
                0x11 => Some(GridLocaleId::JaJp),
                0x07 => Some(GridLocaleId::DeDe),
                0x0C => Some(GridLocaleId::FrFr),
                0x0A => Some(GridLocaleId::EsEs),
                _ => None,
            },
        }
    }

    pub fn all() -> &'static [GridLocaleId] {
        &[
            GridLocaleId::EnUs,
            GridLocaleId::EnGb,
            GridLocaleId::EnAu,
            GridLocaleId::EnCa,
            GridLocaleId::KoKr,
            GridLocaleId::JaJp,
            GridLocaleId::DeDe,
            GridLocaleId::DeAt,
            GridLocaleId::DeCh,
            GridLocaleId::FrFr,
            GridLocaleId::FrCa,
            GridLocaleId::FrCh,
            GridLocaleId::EsEs,
            GridLocaleId::EsMx,
            GridLocaleId::EsAr,
        ]
    }

    pub fn builtin_num_fmt(self, id: u16) -> Option<&'static str> {
        match self {
            GridLocaleId::EnUs | GridLocaleId::EnCa => en::builtin_en_us(id),
            GridLocaleId::EnGb | GridLocaleId::EnAu => en::builtin_en_gb(id),
            GridLocaleId::KoKr => ko::builtin_ko_kr(id),
            GridLocaleId::JaJp => ja::builtin_ja_jp(id),
            GridLocaleId::DeDe | GridLocaleId::DeAt | GridLocaleId::DeCh => de::builtin_de_de(id),
            GridLocaleId::FrFr | GridLocaleId::FrCa | GridLocaleId::FrCh => fr::builtin_fr_fr(id),
            GridLocaleId::EsEs => es::builtin_es_es(id),
            GridLocaleId::EsMx | GridLocaleId::EsAr => es::builtin_es_latam(id),
        }
    }

    pub fn match_month_name(self, token: &str) -> Option<u8> {
        let cleaned = token.trim().trim_end_matches('.');
        if cleaned.is_empty() {
            return None;
        }
        let lower = cleaned.to_lowercase();
        let spec = self.spec();
        for idx in 0..12 {
            let mf = spec.months_full[idx].to_lowercase();
            let mg = spec.months_genitive[idx].to_lowercase();
            let ms = spec.months_short[idx].trim_end_matches('.').to_lowercase();
            if lower == mf || lower == mg || lower == ms {
                return Some((idx + 1) as u8);
            }
        }
        let en_spec = GridLocaleId::EnUs.spec();
        for idx in 0..12 {
            if lower == en_spec.months_full[idx].to_lowercase()
                || lower == en_spec.months_short[idx].to_lowercase()
            {
                return Some((idx + 1) as u8);
            }
        }
        None
    }

    pub fn match_boolean_literal(self, token: &str) -> Option<bool> {
        let t = token.trim();
        let spec = self.spec();
        if t.eq_ignore_ascii_case("TRUE") || t.to_lowercase() == spec.bool_true.to_lowercase() {
            return Some(true);
        }
        if t.eq_ignore_ascii_case("FALSE") || t.to_lowercase() == spec.bool_false.to_lowercase() {
            return Some(false);
        }
        None
    }
}
