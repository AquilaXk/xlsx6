#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FnDomain {
    MathTrig,
    DateTime,
    Financial,
    Statistical,
    Engineering,
    Text,
    Logical,
    LookupRef,
    Information,
    Database,
    DynamicArray,
    Compatibility,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OoxmlPrefixKind {
    None,
    Xlfn,
    XlfnXlws,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FormulaLocale {
    EnUs,
    EnGb,
    KoKr,
    JaJp,
    DeDe,
    FrFr,
    EsEs,
}

impl FormulaLocale {
    pub fn from_code(code: &str) -> Self {
        let lower = code.trim().to_ascii_lowercase();
        if lower.starts_with("en-gb") || lower.starts_with("en_gb") {
            FormulaLocale::EnGb
        } else if lower.starts_with("ko") {
            FormulaLocale::KoKr
        } else if lower.starts_with("ja") {
            FormulaLocale::JaJp
        } else if lower.starts_with("de") {
            FormulaLocale::DeDe
        } else if lower.starts_with("fr") {
            FormulaLocale::FrFr
        } else if lower.starts_with("es") {
            FormulaLocale::EsEs
        } else {
            FormulaLocale::EnUs
        }
    }

    pub fn arg_separator(self) -> char {
        match self {
            FormulaLocale::DeDe | FormulaLocale::FrFr | FormulaLocale::EsEs => ';',
            FormulaLocale::EnUs
            | FormulaLocale::EnGb
            | FormulaLocale::KoKr
            | FormulaLocale::JaJp => ',',
        }
    }

    pub fn decimal_separator(self) -> char {
        match self {
            FormulaLocale::DeDe | FormulaLocale::FrFr | FormulaLocale::EsEs => ',',
            FormulaLocale::EnUs
            | FormulaLocale::EnGb
            | FormulaLocale::KoKr
            | FormulaLocale::JaJp => '.',
        }
    }

    pub fn array_col_separator(self) -> char {
        match self {
            FormulaLocale::DeDe => '.',
            FormulaLocale::FrFr | FormulaLocale::EsEs => '\\',
            FormulaLocale::EnUs
            | FormulaLocale::EnGb
            | FormulaLocale::KoKr
            | FormulaLocale::JaJp => ',',
        }
    }

    pub fn array_row_separator(self) -> char {
        ';'
    }

    pub fn bool_literals(self) -> (&'static str, &'static str) {
        match self {
            FormulaLocale::DeDe => ("WAHR", "FALSCH"),
            FormulaLocale::FrFr => ("VRAI", "FAUX"),
            FormulaLocale::EsEs => ("VERDADERO", "FALSO"),
            FormulaLocale::EnUs
            | FormulaLocale::EnGb
            | FormulaLocale::KoKr
            | FormulaLocale::JaJp => ("TRUE", "FALSE"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FnMeta {
    pub canonical: &'static str,
    pub domain: FnDomain,
    pub ooxml_prefix: OoxmlPrefixKind,
    pub min_args: u16,
    pub max_args: u16,
    pub is_volatile: bool,
    pub returns_reference: bool,
    pub returns_array: bool,
    pub name_ko: &'static str,
    pub name_ja: &'static str,
    pub name_de: &'static str,
    pub name_fr: &'static str,
    pub name_es: &'static str,
}

impl FnMeta {
    pub fn accepts_arity(&self, argc: usize) -> bool {
        argc >= (self.min_args as usize) && argc <= (self.max_args as usize)
    }

    pub fn ooxml_qualified_name(&self) -> String {
        match self.ooxml_prefix {
            OoxmlPrefixKind::None => self.canonical.to_owned(),
            OoxmlPrefixKind::Xlfn => format!("_xlfn.{}", self.canonical),
            OoxmlPrefixKind::XlfnXlws => format!("_xlfn._xlws.{}", self.canonical),
        }
    }

    pub fn localized_name(&self, locale: FormulaLocale) -> &'static str {
        match locale {
            FormulaLocale::EnUs | FormulaLocale::EnGb => self.canonical,
            FormulaLocale::KoKr => self.name_ko,
            FormulaLocale::JaJp => self.name_ja,
            FormulaLocale::DeDe => self.name_de,
            FormulaLocale::FrFr => self.name_fr,
            FormulaLocale::EsEs => self.name_es,
        }
    }
}

mod part1;
mod part2;
mod part3;
mod part4;
mod part5;
mod part6;

const fn build_excel_fn_catalog() -> [FnMeta; 514] {
    let mut out = [part1::ENTRIES[0]; 514];
    let parts: [&[FnMeta]; 6] = [
        &part1::ENTRIES,
        &part2::ENTRIES,
        &part3::ENTRIES,
        &part4::ENTRIES,
        &part5::ENTRIES,
        &part6::ENTRIES,
    ];
    let mut idx = 0usize;
    let mut p = 0usize;
    while p < parts.len() {
        let mut i = 0usize;
        while i < parts[p].len() {
            out[idx] = parts[p][i];
            idx += 1;
            i += 1;
        }
        p += 1;
    }
    out
}

#[allow(unknown_lints, clippy::large_const_arrays)]
pub const EXCEL_FN_CATALOG: [FnMeta; 514] = build_excel_fn_catalog();

pub fn lookup_fn_meta(raw_name: &str) -> Option<&'static FnMeta> {
    let clean = raw_name
        .trim()
        .trim_start_matches("_xlfn.")
        .trim_start_matches("_XLFN.")
        .trim_start_matches("_xlws.")
        .trim_start_matches("_XLWS.")
        .to_ascii_uppercase();
    EXCEL_FN_CATALOG
        .binary_search_by(|m| m.canonical.cmp(clean.as_str()))
        .ok()
        .map(|idx| &EXCEL_FN_CATALOG[idx])
}

pub fn validate_fn_arity(raw_name: &str, argc: usize) -> Option<bool> {
    lookup_fn_meta(raw_name).map(|m| m.accepts_arity(argc))
}

pub fn qualify_ooxml_fn_name(raw_name: &str) -> String {
    match lookup_fn_meta(raw_name) {
        Some(meta) => meta.ooxml_qualified_name(),
        None => raw_name.to_ascii_uppercase(),
    }
}

pub fn localize_fn_name(raw_name: &str, locale: FormulaLocale) -> String {
    match lookup_fn_meta(raw_name) {
        Some(meta) => meta.localized_name(locale).to_owned(),
        None => raw_name.to_owned(),
    }
}

pub fn canonicalize_localized_fn_name(
    localized: &str,
    locale: FormulaLocale,
) -> Option<&'static str> {
    let target = localized
        .trim()
        .trim_start_matches("_xlfn.")
        .trim_start_matches("_XLFN.")
        .trim_start_matches("_xlws.")
        .trim_start_matches("_XLWS.");
    for m in &EXCEL_FN_CATALOG {
        if m.localized_name(locale).eq_ignore_ascii_case(target) {
            return Some(m.canonical);
        }
    }
    if let Some(m) = lookup_fn_meta(target) {
        return Some(m.canonical);
    }
    None
}

pub fn list_functions_in_domain(domain: FnDomain) -> Vec<&'static FnMeta> {
    EXCEL_FN_CATALOG
        .iter()
        .filter(|m| m.domain == domain)
        .collect()
}

pub fn list_volatile_functions() -> Vec<&'static str> {
    EXCEL_FN_CATALOG
        .iter()
        .filter(|m| m.is_volatile)
        .map(|m| m.canonical)
        .collect()
}
