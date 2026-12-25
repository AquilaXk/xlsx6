use crate::cf::types::{Cfvo, CfvoType};
use crate::style::{ColorSpec, ThemePalette};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DataBarDirection {
    Context,
    LeftToRight,
    RightToLeft,
}

impl DataBarDirection {
    pub fn from_ooxml_str(s: &str) -> Self {
        match s {
            "leftToRight" => DataBarDirection::LeftToRight,
            "rightToLeft" => DataBarDirection::RightToLeft,
            _ => DataBarDirection::Context,
        }
    }

    pub fn as_ooxml_str(self) -> &'static str {
        match self {
            DataBarDirection::Context => "context",
            DataBarDirection::LeftToRight => "leftToRight",
            DataBarDirection::RightToLeft => "rightToLeft",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DataBarAxisPosition {
    Automatic,
    Midpoint,
    None,
}

impl DataBarAxisPosition {
    pub fn from_ooxml_str(s: &str) -> Self {
        match s {
            "middle" | "midpoint" => DataBarAxisPosition::Midpoint,
            "none" => DataBarAxisPosition::None,
            _ => DataBarAxisPosition::Automatic,
        }
    }

    pub fn as_ooxml_str(self) -> &'static str {
        match self {
            DataBarAxisPosition::Automatic => "automatic",
            DataBarAxisPosition::Midpoint => "middle",
            DataBarAxisPosition::None => "none",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataBarSpec {
    pub min_cfvo: Cfvo,
    pub max_cfvo: Cfvo,
    pub fill_color: ColorSpec,
    pub border_color: Option<ColorSpec>,
    pub negative_fill_color: Option<ColorSpec>,
    pub negative_border_color: Option<ColorSpec>,
    pub axis_color: Option<ColorSpec>,
    pub min_length_pct: u8,
    pub max_length_pct: u8,
    pub show_value: bool,
    pub gradient: bool,
    pub border: bool,
    pub negative_fill_same_as_positive: bool,
    pub negative_border_same_as_positive: bool,
    pub direction: DataBarDirection,
    pub axis_position: DataBarAxisPosition,
    pub x14_id: Option<String>,
}

impl DataBarSpec {
    pub fn new(min_cfvo: Cfvo, max_cfvo: Cfvo, fill_color: ColorSpec) -> Self {
        Self {
            min_cfvo,
            max_cfvo,
            fill_color,
            border_color: None,
            negative_fill_color: Some(ColorSpec::Argb(0xFFFF_0000)),
            negative_border_color: None,
            axis_color: Some(ColorSpec::Argb(0xFF00_0000)),
            min_length_pct: 10,
            max_length_pct: 90,
            show_value: true,
            gradient: true,
            border: false,
            negative_fill_same_as_positive: false,
            negative_border_same_as_positive: true,
            direction: DataBarDirection::Context,
            axis_position: DataBarAxisPosition::Automatic,
            x14_id: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DataBarRangeBounds {
    pub effective_min: f64,
    pub effective_max: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedDataBar {
    pub bar_length_ratio: f64,
    pub axis_ratio: f64,
    pub is_negative: bool,
    pub fill_argb: u32,
    pub border_argb: Option<u32>,
    pub axis_argb: Option<u32>,
    pub gradient: bool,
    pub show_value: bool,
    pub direction: DataBarDirection,
}

pub fn resolve_data_bar_cell(
    value: f64,
    spec: &DataBarSpec,
    bounds: DataBarRangeBounds,
    theme: &ThemePalette,
) -> Option<ResolvedDataBar> {
    if !value.is_finite() {
        return None;
    }
    let mut lo = bounds.effective_min;
    let mut hi = bounds.effective_max;
    if matches!(spec.min_cfvo.kind, CfvoType::AutoMin) && lo > 0.0 {
        lo = 0.0;
    }
    if matches!(spec.max_cfvo.kind, CfvoType::AutoMax) && hi < 0.0 {
        hi = 0.0;
    }
    if hi < lo {
        std::mem::swap(&mut lo, &mut hi);
    }

    let min_frac = (spec.min_length_pct as f64 / 100.0).clamp(0.0, 1.0);
    let max_frac = (spec.max_length_pct as f64 / 100.0).clamp(min_frac, 1.0);

    let pos_fill = spec.fill_color.resolve_argb(theme).unwrap_or(0xFF63_8EC6);
    let neg_fill = if spec.negative_fill_same_as_positive {
        pos_fill
    } else {
        spec.negative_fill_color
            .and_then(|c| c.resolve_argb(theme))
            .unwrap_or(0xFFFF_0000)
    };

    let pos_border = if spec.border {
        Some(
            spec.border_color
                .and_then(|c| c.resolve_argb(theme))
                .unwrap_or(pos_fill),
        )
    } else {
        None
    };

    let neg_border = if spec.border {
        if spec.negative_border_same_as_positive {
            pos_border
        } else {
            Some(
                spec.negative_border_color
                    .and_then(|c| c.resolve_argb(theme))
                    .unwrap_or(neg_fill),
            )
        }
    } else {
        None
    };

    let has_negative_domain = match spec.axis_position {
        DataBarAxisPosition::None => false,
        DataBarAxisPosition::Midpoint => lo < 0.0,
        DataBarAxisPosition::Automatic => lo < 0.0,
    };

    let is_negative = has_negative_domain && value < 0.0;
    let (axis_ratio, bar_length_ratio, axis_argb) = if !has_negative_domain {
        let clamped = value.clamp(lo, hi);
        let ratio = if (hi - lo).abs() < 1e-12 {
            max_frac
        } else {
            let norm = ((clamped - lo) / (hi - lo)).clamp(0.0, 1.0);
            min_frac + norm * (max_frac - min_frac)
        };
        (0.0, ratio, None)
    } else {
        let eff_lo = lo.min(0.0);
        let eff_hi = hi.max(0.0);
        let span = eff_hi - eff_lo;
        let ax = match spec.axis_position {
            DataBarAxisPosition::Midpoint => 0.5,
            _ => {
                if span.abs() < 1e-12 {
                    0.5
                } else {
                    (-eff_lo / span).clamp(0.0, 1.0)
                }
            }
        };
        let clamped = value.clamp(eff_lo, eff_hi);
        let len = if value >= 0.0 {
            if eff_hi <= 1e-12 {
                0.0
            } else {
                (clamped / eff_hi) * (1.0 - ax) * max_frac
            }
        } else if eff_lo >= -1e-12 {
            0.0
        } else {
            (clamped / eff_lo) * ax * max_frac
        };
        let ax_col = spec
            .axis_color
            .and_then(|c| c.resolve_argb(theme))
            .or(Some(0xFF00_0000));
        (ax, len.clamp(0.0, 1.0), ax_col)
    };

    Some(ResolvedDataBar {
        bar_length_ratio,
        axis_ratio,
        is_negative,
        fill_argb: if is_negative { neg_fill } else { pos_fill },
        border_argb: if is_negative { neg_border } else { pos_border },
        axis_argb,
        gradient: spec.gradient,
        show_value: spec.show_value,
        direction: spec.direction,
    })
}
