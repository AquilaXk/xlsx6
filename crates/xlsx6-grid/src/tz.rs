use crate::date_system::{
    civil_to_unix_days, serial_to_ymd_with_system, unix_days_to_civil, ymd_to_serial_with_system,
    DateSystem,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DstRule {
    None,
    UsCanada,
    EuUtc,
    EuWest,
    EuCentral,
    EuEast,
    AustraliaSouthEast,
    AustraliaSouthCentral,
    NewZealand,
    Chile,
    MexicoBorder,
    Cuba,
    Israel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IanaTzEntry {
    pub name: &'static str,
    pub std_offset_mins: i32,
    pub dst_delta_mins: i32,
    pub dst_rule: DstRule,
    pub std_abbrev: &'static str,
    pub dst_abbrev: &'static str,
}

pub static IANA_TIMEZONES: &[IanaTzEntry] = &[
    IanaTzEntry {
        name: "UTC",
        std_offset_mins: 0,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "UTC",
        dst_abbrev: "UTC",
    },
    IanaTzEntry {
        name: "Etc/UTC",
        std_offset_mins: 0,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "UTC",
        dst_abbrev: "UTC",
    },
    IanaTzEntry {
        name: "Etc/GMT",
        std_offset_mins: 0,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "GMT",
        dst_abbrev: "GMT",
    },
    IanaTzEntry {
        name: "GMT",
        std_offset_mins: 0,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "GMT",
        dst_abbrev: "GMT",
    },
    IanaTzEntry {
        name: "Pacific/Midway",
        std_offset_mins: -660,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "SST",
        dst_abbrev: "SST",
    },
    IanaTzEntry {
        name: "Pacific/Pago_Pago",
        std_offset_mins: -660,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "SST",
        dst_abbrev: "SST",
    },
    IanaTzEntry {
        name: "Pacific/Honolulu",
        std_offset_mins: -600,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "HST",
        dst_abbrev: "HST",
    },
    IanaTzEntry {
        name: "America/Anchorage",
        std_offset_mins: -540,
        dst_delta_mins: 60,
        dst_rule: DstRule::UsCanada,
        std_abbrev: "AKST",
        dst_abbrev: "AKDT",
    },
    IanaTzEntry {
        name: "America/Juneau",
        std_offset_mins: -540,
        dst_delta_mins: 60,
        dst_rule: DstRule::UsCanada,
        std_abbrev: "AKST",
        dst_abbrev: "AKDT",
    },
    IanaTzEntry {
        name: "America/Los_Angeles",
        std_offset_mins: -480,
        dst_delta_mins: 60,
        dst_rule: DstRule::UsCanada,
        std_abbrev: "PST",
        dst_abbrev: "PDT",
    },
    IanaTzEntry {
        name: "America/Vancouver",
        std_offset_mins: -480,
        dst_delta_mins: 60,
        dst_rule: DstRule::UsCanada,
        std_abbrev: "PST",
        dst_abbrev: "PDT",
    },
    IanaTzEntry {
        name: "America/Tijuana",
        std_offset_mins: -480,
        dst_delta_mins: 60,
        dst_rule: DstRule::MexicoBorder,
        std_abbrev: "PST",
        dst_abbrev: "PDT",
    },
    IanaTzEntry {
        name: "America/Phoenix",
        std_offset_mins: -420,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "MST",
        dst_abbrev: "MST",
    },
    IanaTzEntry {
        name: "America/Denver",
        std_offset_mins: -420,
        dst_delta_mins: 60,
        dst_rule: DstRule::UsCanada,
        std_abbrev: "MST",
        dst_abbrev: "MDT",
    },
    IanaTzEntry {
        name: "America/Edmonton",
        std_offset_mins: -420,
        dst_delta_mins: 60,
        dst_rule: DstRule::UsCanada,
        std_abbrev: "MST",
        dst_abbrev: "MDT",
    },
    IanaTzEntry {
        name: "America/Hermosillo",
        std_offset_mins: -420,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "MST",
        dst_abbrev: "MST",
    },
    IanaTzEntry {
        name: "America/Chicago",
        std_offset_mins: -360,
        dst_delta_mins: 60,
        dst_rule: DstRule::UsCanada,
        std_abbrev: "CST",
        dst_abbrev: "CDT",
    },
    IanaTzEntry {
        name: "America/Winnipeg",
        std_offset_mins: -360,
        dst_delta_mins: 60,
        dst_rule: DstRule::UsCanada,
        std_abbrev: "CST",
        dst_abbrev: "CDT",
    },
    IanaTzEntry {
        name: "America/Regina",
        std_offset_mins: -360,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "CST",
        dst_abbrev: "CST",
    },
    IanaTzEntry {
        name: "America/Mexico_City",
        std_offset_mins: -360,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "CST",
        dst_abbrev: "CST",
    },
    IanaTzEntry {
        name: "America/Guatemala",
        std_offset_mins: -360,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "CST",
        dst_abbrev: "CST",
    },
    IanaTzEntry {
        name: "America/Costa_Rica",
        std_offset_mins: -360,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "CST",
        dst_abbrev: "CST",
    },
    IanaTzEntry {
        name: "America/New_York",
        std_offset_mins: -300,
        dst_delta_mins: 60,
        dst_rule: DstRule::UsCanada,
        std_abbrev: "EST",
        dst_abbrev: "EDT",
    },
    IanaTzEntry {
        name: "America/Toronto",
        std_offset_mins: -300,
        dst_delta_mins: 60,
        dst_rule: DstRule::UsCanada,
        std_abbrev: "EST",
        dst_abbrev: "EDT",
    },
    IanaTzEntry {
        name: "America/Detroit",
        std_offset_mins: -300,
        dst_delta_mins: 60,
        dst_rule: DstRule::UsCanada,
        std_abbrev: "EST",
        dst_abbrev: "EDT",
    },
    IanaTzEntry {
        name: "America/Havana",
        std_offset_mins: -300,
        dst_delta_mins: 60,
        dst_rule: DstRule::Cuba,
        std_abbrev: "CST",
        dst_abbrev: "CDT",
    },
    IanaTzEntry {
        name: "America/Bogota",
        std_offset_mins: -300,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "COT",
        dst_abbrev: "COT",
    },
    IanaTzEntry {
        name: "America/Lima",
        std_offset_mins: -300,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "PET",
        dst_abbrev: "PET",
    },
    IanaTzEntry {
        name: "America/Panama",
        std_offset_mins: -300,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "EST",
        dst_abbrev: "EST",
    },
    IanaTzEntry {
        name: "America/Cancun",
        std_offset_mins: -300,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "EST",
        dst_abbrev: "EST",
    },
    IanaTzEntry {
        name: "America/Halifax",
        std_offset_mins: -240,
        dst_delta_mins: 60,
        dst_rule: DstRule::UsCanada,
        std_abbrev: "AST",
        dst_abbrev: "ADT",
    },
    IanaTzEntry {
        name: "America/Caracas",
        std_offset_mins: -240,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "VET",
        dst_abbrev: "VET",
    },
    IanaTzEntry {
        name: "America/La_Paz",
        std_offset_mins: -240,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "BOT",
        dst_abbrev: "BOT",
    },
    IanaTzEntry {
        name: "America/Santiago",
        std_offset_mins: -240,
        dst_delta_mins: 60,
        dst_rule: DstRule::Chile,
        std_abbrev: "CLT",
        dst_abbrev: "CLST",
    },
    IanaTzEntry {
        name: "America/Puerto_Rico",
        std_offset_mins: -240,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "AST",
        dst_abbrev: "AST",
    },
    IanaTzEntry {
        name: "America/St_Johns",
        std_offset_mins: -210,
        dst_delta_mins: 60,
        dst_rule: DstRule::UsCanada,
        std_abbrev: "NST",
        dst_abbrev: "NDT",
    },
    IanaTzEntry {
        name: "America/Sao_Paulo",
        std_offset_mins: -180,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "BRT",
        dst_abbrev: "BRT",
    },
    IanaTzEntry {
        name: "America/Argentina/Buenos_Aires",
        std_offset_mins: -180,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "ART",
        dst_abbrev: "ART",
    },
    IanaTzEntry {
        name: "America/Montevideo",
        std_offset_mins: -180,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "UYT",
        dst_abbrev: "UYT",
    },
    IanaTzEntry {
        name: "Atlantic/Azores",
        std_offset_mins: -60,
        dst_delta_mins: 60,
        dst_rule: DstRule::EuUtc,
        std_abbrev: "AZOT",
        dst_abbrev: "AZOST",
    },
    IanaTzEntry {
        name: "Atlantic/Cape_Verde",
        std_offset_mins: -60,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "CVT",
        dst_abbrev: "CVT",
    },
    IanaTzEntry {
        name: "Atlantic/Reykjavik",
        std_offset_mins: 0,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "GMT",
        dst_abbrev: "GMT",
    },
    IanaTzEntry {
        name: "Europe/London",
        std_offset_mins: 0,
        dst_delta_mins: 60,
        dst_rule: DstRule::EuWest,
        std_abbrev: "GMT",
        dst_abbrev: "BST",
    },
    IanaTzEntry {
        name: "Europe/Dublin",
        std_offset_mins: 0,
        dst_delta_mins: 60,
        dst_rule: DstRule::EuWest,
        std_abbrev: "GMT",
        dst_abbrev: "IST",
    },
    IanaTzEntry {
        name: "Europe/Lisbon",
        std_offset_mins: 0,
        dst_delta_mins: 60,
        dst_rule: DstRule::EuWest,
        std_abbrev: "WET",
        dst_abbrev: "WEST",
    },
    IanaTzEntry {
        name: "Africa/Casablanca",
        std_offset_mins: 60,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "CET",
        dst_abbrev: "CET",
    },
    IanaTzEntry {
        name: "Africa/Lagos",
        std_offset_mins: 60,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "WAT",
        dst_abbrev: "WAT",
    },
    IanaTzEntry {
        name: "Europe/Berlin",
        std_offset_mins: 60,
        dst_delta_mins: 60,
        dst_rule: DstRule::EuCentral,
        std_abbrev: "CET",
        dst_abbrev: "CEST",
    },
    IanaTzEntry {
        name: "Europe/Paris",
        std_offset_mins: 60,
        dst_delta_mins: 60,
        dst_rule: DstRule::EuCentral,
        std_abbrev: "CET",
        dst_abbrev: "CEST",
    },
    IanaTzEntry {
        name: "Europe/Madrid",
        std_offset_mins: 60,
        dst_delta_mins: 60,
        dst_rule: DstRule::EuCentral,
        std_abbrev: "CET",
        dst_abbrev: "CEST",
    },
    IanaTzEntry {
        name: "Europe/Rome",
        std_offset_mins: 60,
        dst_delta_mins: 60,
        dst_rule: DstRule::EuCentral,
        std_abbrev: "CET",
        dst_abbrev: "CEST",
    },
    IanaTzEntry {
        name: "Europe/Amsterdam",
        std_offset_mins: 60,
        dst_delta_mins: 60,
        dst_rule: DstRule::EuCentral,
        std_abbrev: "CET",
        dst_abbrev: "CEST",
    },
    IanaTzEntry {
        name: "Europe/Brussels",
        std_offset_mins: 60,
        dst_delta_mins: 60,
        dst_rule: DstRule::EuCentral,
        std_abbrev: "CET",
        dst_abbrev: "CEST",
    },
    IanaTzEntry {
        name: "Europe/Vienna",
        std_offset_mins: 60,
        dst_delta_mins: 60,
        dst_rule: DstRule::EuCentral,
        std_abbrev: "CET",
        dst_abbrev: "CEST",
    },
    IanaTzEntry {
        name: "Europe/Zurich",
        std_offset_mins: 60,
        dst_delta_mins: 60,
        dst_rule: DstRule::EuCentral,
        std_abbrev: "CET",
        dst_abbrev: "CEST",
    },
    IanaTzEntry {
        name: "Europe/Stockholm",
        std_offset_mins: 60,
        dst_delta_mins: 60,
        dst_rule: DstRule::EuCentral,
        std_abbrev: "CET",
        dst_abbrev: "CEST",
    },
    IanaTzEntry {
        name: "Europe/Oslo",
        std_offset_mins: 60,
        dst_delta_mins: 60,
        dst_rule: DstRule::EuCentral,
        std_abbrev: "CET",
        dst_abbrev: "CEST",
    },
    IanaTzEntry {
        name: "Europe/Copenhagen",
        std_offset_mins: 60,
        dst_delta_mins: 60,
        dst_rule: DstRule::EuCentral,
        std_abbrev: "CET",
        dst_abbrev: "CEST",
    },
    IanaTzEntry {
        name: "Europe/Warsaw",
        std_offset_mins: 60,
        dst_delta_mins: 60,
        dst_rule: DstRule::EuCentral,
        std_abbrev: "CET",
        dst_abbrev: "CEST",
    },
    IanaTzEntry {
        name: "Europe/Prague",
        std_offset_mins: 60,
        dst_delta_mins: 60,
        dst_rule: DstRule::EuCentral,
        std_abbrev: "CET",
        dst_abbrev: "CEST",
    },
    IanaTzEntry {
        name: "Europe/Budapest",
        std_offset_mins: 60,
        dst_delta_mins: 60,
        dst_rule: DstRule::EuCentral,
        std_abbrev: "CET",
        dst_abbrev: "CEST",
    },
    IanaTzEntry {
        name: "Europe/Athens",
        std_offset_mins: 120,
        dst_delta_mins: 60,
        dst_rule: DstRule::EuEast,
        std_abbrev: "EET",
        dst_abbrev: "EEST",
    },
    IanaTzEntry {
        name: "Europe/Helsinki",
        std_offset_mins: 120,
        dst_delta_mins: 60,
        dst_rule: DstRule::EuEast,
        std_abbrev: "EET",
        dst_abbrev: "EEST",
    },
    IanaTzEntry {
        name: "Europe/Bucharest",
        std_offset_mins: 120,
        dst_delta_mins: 60,
        dst_rule: DstRule::EuEast,
        std_abbrev: "EET",
        dst_abbrev: "EEST",
    },
    IanaTzEntry {
        name: "Europe/Sofia",
        std_offset_mins: 120,
        dst_delta_mins: 60,
        dst_rule: DstRule::EuEast,
        std_abbrev: "EET",
        dst_abbrev: "EEST",
    },
    IanaTzEntry {
        name: "Europe/Kyiv",
        std_offset_mins: 120,
        dst_delta_mins: 60,
        dst_rule: DstRule::EuEast,
        std_abbrev: "EET",
        dst_abbrev: "EEST",
    },
    IanaTzEntry {
        name: "Africa/Cairo",
        std_offset_mins: 120,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "EET",
        dst_abbrev: "EET",
    },
    IanaTzEntry {
        name: "Africa/Johannesburg",
        std_offset_mins: 120,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "SAST",
        dst_abbrev: "SAST",
    },
    IanaTzEntry {
        name: "Asia/Jerusalem",
        std_offset_mins: 120,
        dst_delta_mins: 60,
        dst_rule: DstRule::Israel,
        std_abbrev: "IST",
        dst_abbrev: "IDT",
    },
    IanaTzEntry {
        name: "Europe/Istanbul",
        std_offset_mins: 180,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "TRT",
        dst_abbrev: "TRT",
    },
    IanaTzEntry {
        name: "Europe/Moscow",
        std_offset_mins: 180,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "MSK",
        dst_abbrev: "MSK",
    },
    IanaTzEntry {
        name: "Africa/Nairobi",
        std_offset_mins: 180,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "EAT",
        dst_abbrev: "EAT",
    },
    IanaTzEntry {
        name: "Asia/Riyadh",
        std_offset_mins: 180,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "AST",
        dst_abbrev: "AST",
    },
    IanaTzEntry {
        name: "Asia/Qatar",
        std_offset_mins: 180,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "AST",
        dst_abbrev: "AST",
    },
    IanaTzEntry {
        name: "Asia/Baghdad",
        std_offset_mins: 180,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "AST",
        dst_abbrev: "AST",
    },
    IanaTzEntry {
        name: "Asia/Tehran",
        std_offset_mins: 210,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "IRST",
        dst_abbrev: "IRST",
    },
    IanaTzEntry {
        name: "Asia/Dubai",
        std_offset_mins: 240,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "GST",
        dst_abbrev: "GST",
    },
    IanaTzEntry {
        name: "Asia/Baku",
        std_offset_mins: 240,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "AZT",
        dst_abbrev: "AZT",
    },
    IanaTzEntry {
        name: "Asia/Tbilisi",
        std_offset_mins: 240,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "GET",
        dst_abbrev: "GET",
    },
    IanaTzEntry {
        name: "Asia/Kabul",
        std_offset_mins: 270,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "AFT",
        dst_abbrev: "AFT",
    },
    IanaTzEntry {
        name: "Asia/Karachi",
        std_offset_mins: 300,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "PKT",
        dst_abbrev: "PKT",
    },
    IanaTzEntry {
        name: "Asia/Tashkent",
        std_offset_mins: 300,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "UZT",
        dst_abbrev: "UZT",
    },
    IanaTzEntry {
        name: "Asia/Almaty",
        std_offset_mins: 300,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "ALMT",
        dst_abbrev: "ALMT",
    },
    IanaTzEntry {
        name: "Asia/Kolkata",
        std_offset_mins: 330,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "IST",
        dst_abbrev: "IST",
    },
    IanaTzEntry {
        name: "Asia/Calcutta",
        std_offset_mins: 330,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "IST",
        dst_abbrev: "IST",
    },
    IanaTzEntry {
        name: "Asia/Colombo",
        std_offset_mins: 330,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "IST",
        dst_abbrev: "IST",
    },
    IanaTzEntry {
        name: "Asia/Kathmandu",
        std_offset_mins: 345,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "NPT",
        dst_abbrev: "NPT",
    },
    IanaTzEntry {
        name: "Asia/Dhaka",
        std_offset_mins: 360,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "BST",
        dst_abbrev: "BST",
    },
    IanaTzEntry {
        name: "Asia/Yangon",
        std_offset_mins: 390,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "MMT",
        dst_abbrev: "MMT",
    },
    IanaTzEntry {
        name: "Asia/Bangkok",
        std_offset_mins: 420,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "ICT",
        dst_abbrev: "ICT",
    },
    IanaTzEntry {
        name: "Asia/Ho_Chi_Minh",
        std_offset_mins: 420,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "ICT",
        dst_abbrev: "ICT",
    },
    IanaTzEntry {
        name: "Asia/Jakarta",
        std_offset_mins: 420,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "WIB",
        dst_abbrev: "WIB",
    },
    IanaTzEntry {
        name: "Asia/Shanghai",
        std_offset_mins: 480,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "CST",
        dst_abbrev: "CST",
    },
    IanaTzEntry {
        name: "Asia/Hong_Kong",
        std_offset_mins: 480,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "HKT",
        dst_abbrev: "HKT",
    },
    IanaTzEntry {
        name: "Asia/Taipei",
        std_offset_mins: 480,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "CST",
        dst_abbrev: "CST",
    },
    IanaTzEntry {
        name: "Asia/Singapore",
        std_offset_mins: 480,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "SGT",
        dst_abbrev: "SGT",
    },
    IanaTzEntry {
        name: "Asia/Kuala_Lumpur",
        std_offset_mins: 480,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "MYT",
        dst_abbrev: "MYT",
    },
    IanaTzEntry {
        name: "Asia/Manila",
        std_offset_mins: 480,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "PST",
        dst_abbrev: "PST",
    },
    IanaTzEntry {
        name: "Australia/Perth",
        std_offset_mins: 480,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "AWST",
        dst_abbrev: "AWST",
    },
    IanaTzEntry {
        name: "Asia/Seoul",
        std_offset_mins: 540,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "KST",
        dst_abbrev: "KST",
    },
    IanaTzEntry {
        name: "Asia/Tokyo",
        std_offset_mins: 540,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "JST",
        dst_abbrev: "JST",
    },
    IanaTzEntry {
        name: "Australia/Darwin",
        std_offset_mins: 570,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "ACST",
        dst_abbrev: "ACST",
    },
    IanaTzEntry {
        name: "Australia/Adelaide",
        std_offset_mins: 570,
        dst_delta_mins: 60,
        dst_rule: DstRule::AustraliaSouthCentral,
        std_abbrev: "ACST",
        dst_abbrev: "ACDT",
    },
    IanaTzEntry {
        name: "Australia/Brisbane",
        std_offset_mins: 600,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "AEST",
        dst_abbrev: "AEST",
    },
    IanaTzEntry {
        name: "Australia/Sydney",
        std_offset_mins: 600,
        dst_delta_mins: 60,
        dst_rule: DstRule::AustraliaSouthEast,
        std_abbrev: "AEST",
        dst_abbrev: "AEDT",
    },
    IanaTzEntry {
        name: "Australia/Melbourne",
        std_offset_mins: 600,
        dst_delta_mins: 60,
        dst_rule: DstRule::AustraliaSouthEast,
        std_abbrev: "AEST",
        dst_abbrev: "AEDT",
    },
    IanaTzEntry {
        name: "Australia/Hobart",
        std_offset_mins: 600,
        dst_delta_mins: 60,
        dst_rule: DstRule::AustraliaSouthEast,
        std_abbrev: "AEST",
        dst_abbrev: "AEDT",
    },
    IanaTzEntry {
        name: "Pacific/Guam",
        std_offset_mins: 600,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "ChST",
        dst_abbrev: "ChST",
    },
    IanaTzEntry {
        name: "Pacific/Noumea",
        std_offset_mins: 660,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "NCT",
        dst_abbrev: "NCT",
    },
    IanaTzEntry {
        name: "Pacific/Auckland",
        std_offset_mins: 720,
        dst_delta_mins: 60,
        dst_rule: DstRule::NewZealand,
        std_abbrev: "NZST",
        dst_abbrev: "NZDT",
    },
    IanaTzEntry {
        name: "Pacific/Fiji",
        std_offset_mins: 720,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "FJT",
        dst_abbrev: "FJT",
    },
    IanaTzEntry {
        name: "Pacific/Tongatapu",
        std_offset_mins: 780,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "TOT",
        dst_abbrev: "TOT",
    },
    IanaTzEntry {
        name: "Pacific/Kiritimati",
        std_offset_mins: 840,
        dst_delta_mins: 0,
        dst_rule: DstRule::None,
        std_abbrev: "LINT",
        dst_abbrev: "LINT",
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TzSpec {
    Iana(&'static IanaTzEntry),
    FixedOffsetMins(i32),
}

pub fn parse_tz_spec(tz_str: &str) -> Option<TzSpec> {
    let trimmed = tz_str.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.eq_ignore_ascii_case("Z") {
        return Some(TzSpec::FixedOffsetMins(0));
    }
    for entry in IANA_TIMEZONES {
        if entry.name.eq_ignore_ascii_case(trimmed) {
            return Some(TzSpec::Iana(entry));
        }
    }
    let body = if trimmed.len() >= 3
        && (trimmed[..3].eq_ignore_ascii_case("UTC") || trimmed[..3].eq_ignore_ascii_case("GMT"))
    {
        &trimmed[3..]
    } else {
        trimmed
    };
    if body.is_empty() {
        return Some(TzSpec::FixedOffsetMins(0));
    }
    parse_fixed_offset_mins(body).map(TzSpec::FixedOffsetMins)
}

fn parse_fixed_offset_mins(s: &str) -> Option<i32> {
    let s = s.trim();
    let (sign, rest) = if let Some(r) = s.strip_prefix('+') {
        (1, r)
    } else {
        (-1, s.strip_prefix('-')?)
    };
    let (hh, mm) = if let Some((h_str, m_str)) = rest.split_once(':') {
        (h_str.parse::<i32>().ok()?, m_str.parse::<i32>().ok()?)
    } else if rest.len() == 4 {
        (
            rest[..2].parse::<i32>().ok()?,
            rest[2..].parse::<i32>().ok()?,
        )
    } else if rest.len() <= 2 {
        (rest.parse::<i32>().ok()?, 0)
    } else {
        return None;
    };
    if !(0..=14).contains(&hh) || !(0..=59).contains(&mm) {
        return None;
    }
    let total = sign * (hh * 60 + mm);
    (-840..=840).contains(&total).then_some(total)
}

fn days_in_month(year: i32, month: u8) -> u8 {
    let leap = (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0);
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if leap {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

fn weekday_sun0(year: i32, month: u8, day: u8) -> u8 {
    let ud = civil_to_unix_days(year, month as i32, day as i32);
    (ud + 4).rem_euclid(7) as u8
}

fn nth_weekday_of_month(year: i32, month: u8, target_wday_sun0: u8, nth: u8) -> u8 {
    let first_w = weekday_sun0(year, month, 1);
    let diff = (target_wday_sun0 + 7 - first_w) % 7;
    1 + diff + (nth.saturating_sub(1)) * 7
}

fn last_weekday_of_month(year: i32, month: u8, target_wday_sun0: u8) -> u8 {
    let dim = days_in_month(year, month);
    let last_w = weekday_sun0(year, month, dim);
    let back = (last_w + 7 - target_wday_sun0) % 7;
    dim - back
}

fn utc_minutes_of_civil(year: i32, month: u8, day: u8, hour_min: i32) -> i64 {
    civil_to_unix_days(year, month as i32, day as i32) * 1440 + (hour_min as i64)
}

fn is_dst_at_utc_mins(entry: &IanaTzEntry, utc_mins: i64) -> bool {
    if entry.dst_delta_mins == 0 || entry.dst_rule == DstRule::None {
        return false;
    }
    let ud = utc_mins.div_euclid(1440);
    let (year, _, _) = unix_days_to_civil(ud);
    let std = entry.std_offset_mins;
    let dst = std + entry.dst_delta_mins;
    match entry.dst_rule {
        DstRule::None => false,
        DstRule::UsCanada | DstRule::MexicoBorder => {
            let start_day = nth_weekday_of_month(year, 3, 0, 2);
            let end_day = nth_weekday_of_month(year, 11, 0, 1);
            let start_utc = utc_minutes_of_civil(year, 3, start_day, 120 - std);
            let end_utc = utc_minutes_of_civil(year, 11, end_day, 120 - dst);
            utc_mins >= start_utc && utc_mins < end_utc
        }
        DstRule::Cuba => {
            let start_day = nth_weekday_of_month(year, 3, 0, 2);
            let end_day = nth_weekday_of_month(year, 11, 0, 1);
            let start_utc = utc_minutes_of_civil(year, 3, start_day, -std);
            let end_utc = utc_minutes_of_civil(year, 11, end_day, 60 - dst);
            utc_mins >= start_utc && utc_mins < end_utc
        }
        DstRule::EuUtc | DstRule::EuWest | DstRule::EuCentral | DstRule::EuEast => {
            let start_day = last_weekday_of_month(year, 3, 0);
            let end_day = last_weekday_of_month(year, 10, 0);
            let start_utc = utc_minutes_of_civil(year, 3, start_day, 60);
            let end_utc = utc_minutes_of_civil(year, 10, end_day, 60);
            utc_mins >= start_utc && utc_mins < end_utc
        }
        DstRule::Israel => {
            let last_sun_mar = last_weekday_of_month(year, 3, 0);
            let fri_before = if last_sun_mar > 2 {
                last_sun_mar - 2
            } else {
                1
            };
            let end_day = last_weekday_of_month(year, 10, 0);
            let start_utc = utc_minutes_of_civil(year, 3, fri_before, 120 - std);
            let end_utc = utc_minutes_of_civil(year, 10, end_day, 120 - dst);
            utc_mins >= start_utc && utc_mins < end_utc
        }
        DstRule::AustraliaSouthEast | DstRule::AustraliaSouthCentral => {
            let end_day = nth_weekday_of_month(year, 4, 0, 1);
            let start_day = nth_weekday_of_month(year, 10, 0, 1);
            let end_utc = utc_minutes_of_civil(year, 4, end_day, 180 - dst);
            let start_utc = utc_minutes_of_civil(year, 10, start_day, 120 - std);
            utc_mins < end_utc || utc_mins >= start_utc
        }
        DstRule::NewZealand => {
            let end_day = nth_weekday_of_month(year, 4, 0, 1);
            let start_day = last_weekday_of_month(year, 9, 0);
            let end_utc = utc_minutes_of_civil(year, 4, end_day, 180 - dst);
            let start_utc = utc_minutes_of_civil(year, 9, start_day, 120 - std);
            utc_mins < end_utc || utc_mins >= start_utc
        }
        DstRule::Chile => {
            let end_day = nth_weekday_of_month(year, 4, 6, 1);
            let start_day = nth_weekday_of_month(year, 9, 6, 1);
            let end_utc = utc_minutes_of_civil(year, 4, end_day, 1440 - dst);
            let start_utc = utc_minutes_of_civil(year, 9, start_day, 1440 - std);
            utc_mins < end_utc || utc_mins >= start_utc
        }
    }
}

pub fn tz_offset_minutes_at_utc_serial(tz: TzSpec, utc_serial: f64, system: DateSystem) -> i32 {
    match tz {
        TzSpec::FixedOffsetMins(m) => m,
        TzSpec::Iana(entry) => {
            let day_part = utc_serial.floor();
            let frac_mins = ((utc_serial - day_part) * 1440.0).round() as i64;
            let (y, m, d) = match serial_to_ymd_with_system(day_part, system) {
                Ok(v) => v,
                Err(_) => return entry.std_offset_mins,
            };
            let utc_mins = civil_to_unix_days(y, m as i32, d as i32) * 1440 + frac_mins;
            if is_dst_at_utc_mins(entry, utc_mins) {
                entry.std_offset_mins + entry.dst_delta_mins
            } else {
                entry.std_offset_mins
            }
        }
    }
}

pub fn serial_utc_to_tz(utc_serial: f64, tz: TzSpec, system: DateSystem) -> f64 {
    let offset = tz_offset_minutes_at_utc_serial(tz, utc_serial, system);
    utc_serial + (offset as f64) / 1440.0
}

pub fn serial_tz_to_utc(local_serial: f64, tz: TzSpec, system: DateSystem) -> f64 {
    match tz {
        TzSpec::FixedOffsetMins(m) => local_serial - (m as f64) / 1440.0,
        TzSpec::Iana(entry) => {
            let guess1 = local_serial - (entry.std_offset_mins as f64) / 1440.0;
            let off1 = tz_offset_minutes_at_utc_serial(tz, guess1, system);
            let guess2 = local_serial - (off1 as f64) / 1440.0;
            let off2 = tz_offset_minutes_at_utc_serial(tz, guess2, system);
            local_serial - (off2 as f64) / 1440.0
        }
    }
}

pub fn format_iso8601_in_tz(utc_serial: f64, tz: TzSpec, system: DateSystem) -> Option<String> {
    let offset = tz_offset_minutes_at_utc_serial(tz, utc_serial, system);
    let local_serial = utc_serial + (offset as f64) / 1440.0;
    let mut day_part = local_serial.floor();
    let mut rem_secs = ((local_serial - day_part) * 86_400.0).round() as i64;
    if rem_secs >= 86_400 {
        rem_secs -= 86_400;
        day_part += 1.0;
    } else if rem_secs < 0 {
        rem_secs += 86_400;
        day_part -= 1.0;
    }
    let (y, m, d) = serial_to_ymd_with_system(day_part, system).ok()?;
    let hh = rem_secs / 3600;
    let mm = (rem_secs % 3600) / 60;
    let ss = rem_secs % 60;
    if offset == 0 {
        Some(format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
            y, m, d, hh, mm, ss
        ))
    } else {
        let sign = if offset >= 0 { '+' } else { '-' };
        let abs_m = offset.abs();
        Some(format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}{}{:02}:{:02}",
            y,
            m,
            d,
            hh,
            mm,
            ss,
            sign,
            abs_m / 60,
            abs_m % 60
        ))
    }
}

pub fn parse_iso8601_to_utc_serial(iso: &str, system: DateSystem) -> Option<f64> {
    let s = iso.trim();
    let (date_str, time_and_tz) = s.split_once('T').or_else(|| s.split_once('t'))?;
    let mut d_parts = date_str.split('-');
    let year = d_parts.next()?.parse::<i32>().ok()?;
    let month = d_parts.next()?.parse::<u32>().ok()?;
    let day = d_parts.next()?.parse::<u32>().ok()?;
    if d_parts.next().is_some() {
        return None;
    }
    let base_serial = ymd_to_serial_with_system(year, month as i32, day as i32, system).ok()?;
    let (time_str, offset_mins) = if let Some(t) = time_and_tz
        .strip_suffix('Z')
        .or_else(|| time_and_tz.strip_suffix('z'))
    {
        (t, 0i32)
    } else if let Some(pos) = time_and_tz.rfind(['+', '-']) {
        let t = &time_and_tz[..pos];
        let tz_part = &time_and_tz[pos..];
        (t, parse_fixed_offset_mins(tz_part)?)
    } else {
        (time_and_tz, 0i32)
    };
    let mut t_parts = time_str.split(':');
    let hh = t_parts.next()?.parse::<u32>().ok()?;
    let mm = t_parts.next()?.parse::<u32>().ok()?;
    let ss_f = match t_parts.next() {
        Some(sec_s) => sec_s.parse::<f64>().ok()?,
        None => 0.0,
    };
    if hh > 23 || mm > 59 || !(0.0..60.0).contains(&ss_f) {
        return None;
    }
    let frac = ((hh as f64) * 3600.0 + (mm as f64) * 60.0 + ss_f) / 86_400.0;
    Some(base_serial + frac - (offset_mins as f64) / 1440.0)
}
