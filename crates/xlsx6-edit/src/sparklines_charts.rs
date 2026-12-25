use std::f64::consts::PI;
use std::fmt::Write;

use xlsx6_grid::{argb_to_rgb_hex, CellAddr, CellRect, ColorSpec, SheetId};

mod engine_ops;

/// Visual style of a cell sparkline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SparklineKind {
    Line,
    Column,
    WinLoss,
}

impl SparklineKind {
    /// Returns the OOXML `x14:sparklineGroup` type attribute string for this sparkline kind.
    pub fn ooxml_str(self) -> &'static str {
        match self {
            SparklineKind::Line => "line",
            SparklineKind::Column => "column",
            SparklineKind::WinLoss => "stacked",
        }
    }

    /// Parses an OOXML sparkline type attribute string into a `SparklineKind`.
    pub fn from_ooxml_str(s: &str) -> Self {
        match s.trim() {
            "column" => SparklineKind::Column,
            "stacked" | "winloss" => SparklineKind::WinLoss,
            _ => SparklineKind::Line,
        }
    }
}

/// Handling policy for blank or non-numeric cells in a sparkline series.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SparklineEmptyMode {
    Gaps,
    Zero,
    Span,
}

/// Vertical axis scaling mode for sparkline groups.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SparklineAxisMode {
    Individual,
    Group,
    Custom(f64),
}

/// ARGB color palette controlling sparkline series, markers, and accent points.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SparklinePalette {
    pub series_argb: u32,
    pub negative_argb: u32,
    pub axis_argb: u32,
    pub markers_argb: u32,
    pub first_argb: u32,
    pub last_argb: u32,
    pub high_argb: u32,
    pub low_argb: u32,
}

impl Default for SparklinePalette {
    fn default() -> Self {
        Self {
            series_argb: 0xFF37_6092,
            negative_argb: 0xFFD0_0000,
            axis_argb: 0xFF00_0000,
            markers_argb: 0xFF37_6092,
            first_argb: 0xFF2F_5597,
            last_argb: 0xFF2F_5597,
            high_argb: 0xFFC0_0000,
            low_argb: 0xFF70_30A0,
        }
    }
}

/// Binding between a sparkline's source data range and its target anchor cell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SparklineItemSpec {
    pub data_sheet: Option<String>,
    pub data_rect: CellRect,
    pub location: CellAddr,
}

/// Group of sparklines sharing formatting, axis scaling, and display flags.
#[derive(Debug, Clone, PartialEq)]
pub struct SparklineGroupSpec {
    pub uid: String,
    pub kind: SparklineKind,
    pub empty_mode: SparklineEmptyMode,
    pub min_axis_mode: SparklineAxisMode,
    pub max_axis_mode: SparklineAxisMode,
    pub line_weight_pt: f64,
    pub show_markers: bool,
    pub show_high: bool,
    pub show_low: bool,
    pub show_first: bool,
    pub show_last: bool,
    pub show_negative: bool,
    pub display_x_axis: bool,
    pub display_hidden: bool,
    pub right_to_left: bool,
    pub date_axis_rect: Option<(Option<String>, CellRect)>,
    pub palette: SparklinePalette,
    pub items: Vec<SparklineItemSpec>,
}

impl SparklineGroupSpec {
    /// Creates a default line sparkline group containing `items`.
    pub fn new_line(uid: impl Into<String>, items: Vec<SparklineItemSpec>) -> Self {
        Self {
            uid: uid.into(),
            kind: SparklineKind::Line,
            empty_mode: SparklineEmptyMode::Gaps,
            min_axis_mode: SparklineAxisMode::Individual,
            max_axis_mode: SparklineAxisMode::Individual,
            line_weight_pt: 0.75,
            show_markers: false,
            show_high: false,
            show_low: false,
            show_first: false,
            show_last: false,
            show_negative: false,
            display_x_axis: false,
            display_hidden: false,
            right_to_left: false,
            date_axis_rect: None,
            palette: SparklinePalette::default(),
            items,
        }
    }
}

/// Normalized data point produced when evaluating a sparkline against sheet data.
#[derive(Debug, Clone, PartialEq)]
pub struct EvaluatedSparklinePoint {
    pub index: usize,
    pub x_norm: f64,
    pub value: Option<f64>,
    pub is_first: bool,
    pub is_last: bool,
    pub is_high: bool,
    pub is_low: bool,
    pub is_negative: bool,
    pub color_argb: u32,
}

/// Fully evaluated sparkline geometry ready for SVG or canvas rendering.
#[derive(Debug, Clone, PartialEq)]
pub struct EvaluatedSparkline {
    pub location: CellAddr,
    pub kind: SparklineKind,
    pub y_min: f64,
    pub y_max: f64,
    pub zero_y_norm: f64,
    pub points: Vec<EvaluatedSparklinePoint>,
}

/// Supported spreadsheet chart types (1:1 aligned with `xlsx6_ooxml::OoxmlChartPlotKind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChartKind {
    ColumnClustered,
    ColumnStacked,
    ColumnPercentStacked,
    BarClustered,
    BarStacked,
    BarPercentStacked,
    Line,
    LineMarkers,
    Area,
    AreaStacked,
    Scatter,
    Bubble,
    Pie,
    Doughnut,
    Radar,
    Waterfall,
    Histogram,
    BoxWhisker,
}

impl ChartKind {
    /// Maps an OOXML `OoxmlChartPlotKind` losslessly to its `ChartKind` counterpart.
    pub fn from_ooxml_plot_kind(kind: xlsx6_ooxml::OoxmlChartPlotKind) -> Self {
        use xlsx6_ooxml::OoxmlChartPlotKind as P;
        match kind {
            P::BarColClustered => Self::ColumnClustered,
            P::BarColStacked => Self::ColumnStacked,
            P::BarColPercentStacked => Self::ColumnPercentStacked,
            P::BarRowClustered => Self::BarClustered,
            P::BarRowStacked => Self::BarStacked,
            P::BarRowPercentStacked => Self::BarPercentStacked,
            P::Line => Self::Line,
            P::LineMarkers => Self::LineMarkers,
            P::Area => Self::Area,
            P::AreaStacked => Self::AreaStacked,
            P::Pie => Self::Pie,
            P::Doughnut => Self::Doughnut,
            P::Scatter => Self::Scatter,
            P::Radar => Self::Radar,
            P::Bubble => Self::Bubble,
            P::Waterfall => Self::Waterfall,
            P::Histogram => Self::Histogram,
            P::BoxWhisker => Self::BoxWhisker,
            _ => Self::ColumnClustered,
        }
    }

    /// Maps this `ChartKind` losslessly to its OOXML `OoxmlChartPlotKind` counterpart.
    pub fn to_ooxml_plot_kind(self) -> xlsx6_ooxml::OoxmlChartPlotKind {
        use xlsx6_ooxml::OoxmlChartPlotKind as P;
        match self {
            Self::ColumnClustered => P::BarColClustered,
            Self::ColumnStacked => P::BarColStacked,
            Self::ColumnPercentStacked => P::BarColPercentStacked,
            Self::BarClustered => P::BarRowClustered,
            Self::BarStacked => P::BarRowStacked,
            Self::BarPercentStacked => P::BarRowPercentStacked,
            Self::Line => P::Line,
            Self::LineMarkers => P::LineMarkers,
            Self::Area => P::Area,
            Self::AreaStacked => P::AreaStacked,
            Self::Scatter => P::Scatter,
            Self::Bubble => P::Bubble,
            Self::Pie => P::Pie,
            Self::Doughnut => P::Doughnut,
            Self::Radar => P::Radar,
            Self::Waterfall => P::Waterfall,
            Self::Histogram => P::Histogram,
            Self::BoxWhisker => P::BoxWhisker,
        }
    }
}

/// Regression or smoothing curve model for a chart series trendline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrendlineKind {
    Linear,
    Exponential,
    Logarithmic,
    Power,
    Polynomial { degree: usize },
    MovingAverage { period: usize },
}

/// Configuration for fitting and rendering a trendline on a chart series.
#[derive(Debug, Clone, PartialEq)]
pub struct TrendlineSpec {
    pub kind: TrendlineKind,
    pub forward_periods: f64,
    pub backward_periods: f64,
    pub display_equation: bool,
    pub display_r_squared: bool,
    pub stroke_argb: u32,
}

/// Fitted trendline equation, R-squared statistic, coefficients, and sampled curve points.
#[derive(Debug, Clone, PartialEq)]
pub struct FittedTrendline {
    pub equation_text: String,
    pub r_squared: Option<f64>,
    pub coefficients: Vec<f64>,
    pub sampled_curve: Vec<(f64, f64)>,
}

/// Scale transformation applied to a chart value axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AxisScaleKind {
    Linear,
    Log10,
}

/// Axis title, bounds, scaling, and gridline configuration for a chart.
#[derive(Debug, Clone, PartialEq)]
pub struct ChartAxisSpec {
    pub title: Option<String>,
    pub scale: AxisScaleKind,
    pub min_override: Option<f64>,
    pub max_override: Option<f64>,
    pub major_unit_override: Option<f64>,
    pub show_major_gridlines: bool,
    pub num_fmt: Option<String>,
}

impl Default for ChartAxisSpec {
    fn default() -> Self {
        Self {
            title: None,
            scale: AxisScaleKind::Linear,
            min_override: None,
            max_override: None,
            major_unit_override: None,
            show_major_gridlines: true,
            num_fmt: None,
        }
    }
}

/// Data binding and visual properties for one series within a chart.
#[derive(Debug, Clone, PartialEq)]
pub struct ChartSeriesSpec {
    pub name: String,
    pub categories_range: Option<(SheetId, CellRect)>,
    pub values_range: (SheetId, CellRect),
    pub x_values_range: Option<(SheetId, CellRect)>,
    pub color: Option<ColorSpec>,
    pub show_data_labels: bool,
    pub trendline: Option<TrendlineSpec>,
}

/// Legend placement around a chart plot area.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LegendPlacement {
    None,
    Right,
    Bottom,
    Top,
    Left,
}

/// Complete specification of an embedded worksheet chart.
#[derive(Debug, Clone, PartialEq)]
pub struct ChartSpec {
    pub id: String,
    pub title: Option<String>,
    pub kind: ChartKind,
    pub anchor_sheet: SheetId,
    pub anchor_rect: CellRect,
    pub width_px: f64,
    pub height_px: f64,
    pub x_axis: ChartAxisSpec,
    pub y_axis: ChartAxisSpec,
    pub legend: LegendPlacement,
    pub series: Vec<ChartSeriesSpec>,
}

/// Nice-number axis bounds, step size, and tick positions computed for a chart axis.
#[derive(Debug, Clone, PartialEq)]
pub struct ComputedAxisTicks {
    pub min: f64,
    pub max: f64,
    pub step: f64,
    pub ticks: Vec<f64>,
}

/// Low-level vector drawing primitive emitted into a `ChartSceneGraph`.
#[derive(Debug, Clone, PartialEq)]
pub enum ChartPrimitive {
    Rect {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        fill_argb: u32,
        stroke_argb: Option<u32>,
    },
    Polyline {
        points: Vec<(f64, f64)>,
        stroke_argb: u32,
        stroke_width: f64,
        dashed: bool,
    },
    Polygon {
        points: Vec<(f64, f64)>,
        fill_argb: u32,
        fill_opacity: f64,
        stroke_argb: Option<u32>,
    },
    Circle {
        cx: f64,
        cy: f64,
        r: f64,
        fill_argb: u32,
    },
    PieSlice {
        cx: f64,
        cy: f64,
        outer_r: f64,
        inner_r: f64,
        start_rad: f64,
        end_rad: f64,
        fill_argb: u32,
    },
    Text {
        x: f64,
        y: f64,
        text: String,
        font_size_px: f64,
        bold: bool,
        color_argb: u32,
        anchor: &'static str,
    },
}

/// Resolved vector scene graph for a chart ready for SVG or raster rendering.
#[derive(Debug, Clone, PartialEq)]
pub struct ChartSceneGraph {
    pub width_px: f64,
    pub height_px: f64,
    pub plot_box: (f64, f64, f64, f64),
    pub y_ticks: ComputedAxisTicks,
    pub fitted_trendlines: Vec<(usize, FittedTrendline)>,
    pub primitives: Vec<ChartPrimitive>,
}

fn heckbert_nice_num(range: f64, round: bool) -> f64 {
    if range <= 0.0 || !range.is_finite() {
        return 1.0;
    }
    let exponent = range.log10().floor();
    let fraction = range / 10.0f64.powf(exponent);
    let nice_frac = if round {
        if fraction < 1.5 {
            1.0
        } else if fraction < 3.0 {
            2.0
        } else if fraction < 7.0 {
            5.0
        } else {
            10.0
        }
    } else if fraction <= 1.0 {
        1.0
    } else if fraction <= 2.0 {
        2.0
    } else if fraction <= 5.0 {
        5.0
    } else {
        10.0
    };
    nice_frac * 10.0f64.powf(exponent)
}

/// Computes human-friendly axis bounds and tick marks spanning `data_min..=data_max`.
pub fn compute_nice_axis_ticks(
    data_min: f64,
    data_max: f64,
    axis: &ChartAxisSpec,
    target_tick_count: usize,
) -> ComputedAxisTicks {
    let raw_min = axis.min_override.unwrap_or(data_min);
    let raw_max = axis.max_override.unwrap_or(data_max);

    if axis.scale == AxisScaleKind::Log10 {
        let pos_min = if raw_min > 0.0 { raw_min } else { 1.0 };
        let pos_max = if raw_max > pos_min {
            raw_max
        } else {
            pos_min * 10.0
        };
        let e_min = pos_min.log10().floor() as i32;
        let e_max = pos_max.log10().ceil().max((e_min + 1) as f64) as i32;
        let mut ticks = Vec::new();
        for e in e_min..=e_max {
            ticks.push(10.0f64.powi(e));
        }
        return ComputedAxisTicks {
            min: 10.0f64.powi(e_min),
            max: 10.0f64.powi(e_max),
            step: 10.0,
            ticks,
        };
    }

    let (mut lo, mut hi) = if (raw_max - raw_min).abs() < 1e-12 {
        if raw_min.abs() < 1e-12 {
            (0.0, 1.0)
        } else if raw_min > 0.0 {
            (0.0, raw_min * 1.2)
        } else {
            (raw_min * 1.2, 0.0)
        }
    } else {
        (raw_min.min(raw_max), raw_min.max(raw_max))
    };

    if axis.min_override.is_none() && lo > 0.0 && lo < 0.85 * hi {
        lo = 0.0;
    }
    if axis.max_override.is_none() && hi < 0.0 && hi > 0.85 * lo {
        hi = 0.0;
    }

    let n_ticks = target_tick_count.max(3) as f64;
    let range = heckbert_nice_num(hi - lo, false);
    let step = axis
        .major_unit_override
        .filter(|&u| u > 0.0)
        .unwrap_or_else(|| heckbert_nice_num(range / (n_ticks - 1.0), true));

    let graph_min = axis
        .min_override
        .unwrap_or_else(|| (lo / step).floor() * step);
    let graph_max = axis
        .max_override
        .unwrap_or_else(|| (hi / step).ceil() * step);

    let mut ticks = Vec::new();
    let mut cur = graph_min;
    let limit = graph_max + 0.5 * step;
    let mut guard = 0usize;
    while cur <= limit && guard < 128 {
        let snapped = if cur.abs() < 1e-11 * step { 0.0 } else { cur };
        ticks.push(snapped);
        cur += step;
        guard += 1;
    }
    if ticks.len() < 2 {
        ticks = vec![graph_min, graph_max];
    }

    ComputedAxisTicks {
        min: graph_min,
        max: ticks.last().copied().unwrap_or(graph_max),
        step,
        ticks,
    }
}

fn solve_small_linear_system(mut a: Vec<Vec<f64>>, mut b: Vec<f64>) -> Option<Vec<f64>> {
    let n = b.len();
    for col in 0..n {
        let mut piv = col;
        let mut best = a[col][col].abs();
        for (r, row) in a.iter().enumerate().skip(col + 1) {
            if row[col].abs() > best {
                best = row[col].abs();
                piv = r;
            }
        }
        if best < 1e-13 {
            return None;
        }
        if piv != col {
            a.swap(col, piv);
            b.swap(col, piv);
        }
        let diag = a[col][col];
        for v in &mut a[col][col..n] {
            *v /= diag;
        }
        b[col] /= diag;
        let piv_slice = a[col][col..n].to_vec();
        for (r, row) in a.iter_mut().enumerate() {
            if r != col {
                let f = row[col];
                for (dst, &pv) in row[col..n].iter_mut().zip(&piv_slice) {
                    *dst -= f * pv;
                }
                b[r] -= f * b[col];
            }
        }
    }
    Some(b)
}

fn ols_simple(xs: &[f64], ys: &[f64]) -> Option<(f64, f64, f64)> {
    if xs.len() < 2 || xs.len() != ys.len() {
        return None;
    }
    let nf = xs.len() as f64;
    let mx = xs.iter().sum::<f64>() / nf;
    let my = ys.iter().sum::<f64>() / nf;
    let mut sxx = 0.0;
    let mut sxy = 0.0;
    let mut syy = 0.0;
    for (&x, &y) in xs.iter().zip(ys.iter()) {
        sxx += (x - mx).powi(2);
        sxy += (x - mx) * (y - my);
        syy += (y - my).powi(2);
    }
    if sxx < 1e-15 {
        return None;
    }
    let slope = sxy / sxx;
    let intercept = my - slope * mx;
    let r2 = if syy > 1e-15 {
        ((sxy * sxy) / (sxx * syy)).clamp(0.0, 1.0)
    } else {
        1.0
    };
    Some((intercept, slope, r2))
}

/// Fits the requested trendline model to `(x, y)` data points and samples its curve.
pub fn fit_series_trendline(
    points: &[(f64, f64)],
    spec: &TrendlineSpec,
) -> Option<FittedTrendline> {
    let clean: Vec<(f64, f64)> = points
        .iter()
        .copied()
        .filter(|&(x, y)| x.is_finite() && y.is_finite())
        .collect();
    if clean.len() < 2 {
        return None;
    }

    let min_x =
        clean.iter().map(|p| p.0).fold(f64::INFINITY, f64::min) - spec.backward_periods.max(0.0);
    let max_x =
        clean.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max) + spec.forward_periods.max(0.0);

    let sample_curve = |f: &dyn Fn(f64) -> f64, steps: usize| -> Vec<(f64, f64)> {
        let mut out = Vec::with_capacity(steps + 1);
        for i in 0..=steps {
            let t = (i as f64) / (steps as f64);
            let x = min_x + t * (max_x - min_x);
            let y = f(x);
            if y.is_finite() {
                out.push((x, y));
            }
        }
        out
    };

    match spec.kind {
        TrendlineKind::Linear => {
            let xs: Vec<f64> = clean.iter().map(|p| p.0).collect();
            let ys: Vec<f64> = clean.iter().map(|p| p.1).collect();
            let (b0, b1, r2) = ols_simple(&xs, &ys)?;
            let sign = if b0 >= 0.0 { "+" } else { "-" };
            let eq = format!("y = {:.4}x {} {:.4}", b1, sign, b0.abs());
            Some(FittedTrendline {
                equation_text: eq,
                r_squared: Some(r2),
                coefficients: vec![b0, b1],
                sampled_curve: sample_curve(&|x| b0 + b1 * x, 32),
            })
        }
        TrendlineKind::Exponential => {
            let pos: Vec<(f64, f64)> = clean.into_iter().filter(|&(_, y)| y > 0.0).collect();
            let xs: Vec<f64> = pos.iter().map(|p| p.0).collect();
            let lny: Vec<f64> = pos.iter().map(|p| p.1.ln()).collect();
            let (ln_a, b, r2) = ols_simple(&xs, &lny)?;
            let a = ln_a.exp();
            let eq = format!("y = {:.4}e^({:.4}x)", a, b);
            Some(FittedTrendline {
                equation_text: eq,
                r_squared: Some(r2),
                coefficients: vec![a, b],
                sampled_curve: sample_curve(&|x| a * (b * x).exp(), 40),
            })
        }
        TrendlineKind::Logarithmic => {
            let pos: Vec<(f64, f64)> = clean.into_iter().filter(|&(x, _)| x > 0.0).collect();
            let lnx: Vec<f64> = pos.iter().map(|p| p.0.ln()).collect();
            let ys: Vec<f64> = pos.iter().map(|p| p.1).collect();
            let (b0, b1, r2) = ols_simple(&lnx, &ys)?;
            let sign = if b0 >= 0.0 { "+" } else { "-" };
            let eq = format!("y = {:.4}ln(x) {} {:.4}", b1, sign, b0.abs());
            Some(FittedTrendline {
                equation_text: eq,
                r_squared: Some(r2),
                coefficients: vec![b0, b1],
                sampled_curve: sample_curve(
                    &|x| if x > 0.0 { b0 + b1 * x.ln() } else { f64::NAN },
                    40,
                ),
            })
        }
        TrendlineKind::Power => {
            let pos: Vec<(f64, f64)> = clean
                .into_iter()
                .filter(|&(x, y)| x > 0.0 && y > 0.0)
                .collect();
            let lnx: Vec<f64> = pos.iter().map(|p| p.0.ln()).collect();
            let lny: Vec<f64> = pos.iter().map(|p| p.1.ln()).collect();
            let (ln_a, b, r2) = ols_simple(&lnx, &lny)?;
            let a = ln_a.exp();
            let eq = format!("y = {:.4}x^{:.4}", a, b);
            Some(FittedTrendline {
                equation_text: eq,
                r_squared: Some(r2),
                coefficients: vec![a, b],
                sampled_curve: sample_curve(
                    &|x| if x > 0.0 { a * x.powf(b) } else { f64::NAN },
                    40,
                ),
            })
        }
        TrendlineKind::Polynomial { degree } => {
            let deg = degree.clamp(2, 6);
            if clean.len() <= deg {
                return None;
            }
            let m = deg + 1;
            let mut ata = vec![vec![0.0; m]; m];
            let mut aty = vec![0.0; m];
            for &(x, y) in &clean {
                let mut xp = vec![1.0; 2 * deg + 1];
                for p in 1..xp.len() {
                    xp[p] = xp[p - 1] * x;
                }
                for i in 0..m {
                    aty[i] += xp[i] * y;
                    for j in 0..m {
                        ata[i][j] += xp[i + j];
                    }
                }
            }
            let coeffs = solve_small_linear_system(ata, aty)?;
            let eval_poly = |x: f64| -> f64 {
                let mut acc = 0.0;
                let mut xp = 1.0;
                for &c in &coeffs {
                    acc += c * xp;
                    xp *= x;
                }
                acc
            };
            let mean_y = clean.iter().map(|p| p.1).sum::<f64>() / (clean.len() as f64);
            let ss_tot: f64 = clean.iter().map(|p| (p.1 - mean_y).powi(2)).sum();
            let ss_res: f64 = clean.iter().map(|p| (p.1 - eval_poly(p.0)).powi(2)).sum();
            let r2 = if ss_tot > 1e-15 {
                (1.0 - ss_res / ss_tot).clamp(0.0, 1.0)
            } else {
                1.0
            };

            let mut terms = Vec::new();
            for p in (0..m).rev() {
                let c = coeffs[p];
                if p == 0 {
                    terms.push(format!("{:+.4}", c));
                } else if p == 1 {
                    terms.push(format!("{:+.4}x", c));
                } else {
                    terms.push(format!("{:+.4}x^{}", c, p));
                }
            }
            let eq = format!("y = {}", terms.join(" ").trim_start_matches('+'));
            Some(FittedTrendline {
                equation_text: eq,
                r_squared: Some(r2),
                coefficients: coeffs.clone(),
                sampled_curve: sample_curve(&eval_poly, 48),
            })
        }
        TrendlineKind::MovingAverage { period } => {
            let win = period.max(2);
            if clean.len() < win {
                return None;
            }
            let mut curve = Vec::with_capacity(clean.len() - win + 1);
            for i in (win - 1)..clean.len() {
                let sum: f64 = clean[(i + 1 - win)..=i].iter().map(|p| p.1).sum();
                curve.push((clean[i].0, sum / (win as f64)));
            }
            Some(FittedTrendline {
                equation_text: format!("{}-period Moving Avg", win),
                r_squared: None,
                coefficients: Vec::new(),
                sampled_curve: curve,
            })
        }
    }
}

fn escape_svg(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Renders an `EvaluatedSparkline` as a standalone SVG string.
pub fn render_sparkline_svg(spark: &EvaluatedSparkline, width_px: f64, height_px: f64) -> String {
    let w = width_px.max(24.0);
    let h = height_px.max(12.0);
    let pad_x = 3.0;
    let pad_y = 3.0;
    let plot_w = (w - 2.0 * pad_x).max(4.0);
    let plot_h = (h - 2.0 * pad_y).max(4.0);

    let span_y = (spark.y_max - spark.y_min).abs().max(1e-9);
    let map_y =
        |v: f64| -> f64 { pad_y + plot_h * (1.0 - ((v - spark.y_min) / span_y).clamp(0.0, 1.0)) };
    let zero_y = pad_y + plot_h * (1.0 - spark.zero_y_norm.clamp(0.0, 1.0));

    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{:.1}\" height=\"{:.1}\" viewBox=\"0 0 {:.1} {:.1}\">",
        w, h, w, h
    );

    let n = spark.points.len();
    if n == 0 {
        svg.push_str("</svg>");
        return svg;
    }

    match spark.kind {
        SparklineKind::Line => {
            let mut cur_seg: Vec<(f64, f64)> = Vec::new();
            let mut line_hex = "376092".to_owned();
            for pt in &spark.points {
                if !pt.is_high && !pt.is_low && !pt.is_first && !pt.is_last && !pt.is_negative {
                    line_hex = argb_to_rgb_hex(pt.color_argb);
                }
                match pt.value {
                    Some(v) => {
                        let px = pad_x + pt.x_norm * plot_w;
                        let py = map_y(v);
                        cur_seg.push((px, py));
                    }
                    None => {
                        if cur_seg.len() >= 2 {
                            let pts_str = cur_seg
                                .iter()
                                .map(|&(x, y)| format!("{:.2},{:.2}", x, y))
                                .collect::<Vec<_>>()
                                .join(" ");
                            let _ = write!(svg,
                                "<polyline fill=\"none\" stroke=\"#{}\" stroke-width=\"1.3\" points=\"{}\"/>",
                                line_hex, pts_str
                            );
                        }
                        cur_seg.clear();
                    }
                }
            }
            if cur_seg.len() >= 2 {
                let pts_str = cur_seg
                    .iter()
                    .map(|&(x, y)| format!("{:.2},{:.2}", x, y))
                    .collect::<Vec<_>>()
                    .join(" ");
                let _ =
                    write!(svg,
                    "<polyline fill=\"none\" stroke=\"#{}\" stroke-width=\"1.3\" points=\"{}\"/>",
                    line_hex, pts_str
                );
            }
            for pt in &spark.points {
                if let Some(v) = pt.value {
                    if pt.is_high || pt.is_low || pt.is_first || pt.is_last || pt.is_negative {
                        let px = pad_x + pt.x_norm * plot_w;
                        let py = map_y(v);
                        let _ = write!(
                            svg,
                            "<circle cx=\"{:.2}\" cy=\"{:.2}\" r=\"2.2\" fill=\"#{}\"/>",
                            px,
                            py,
                            argb_to_rgb_hex(pt.color_argb)
                        );
                    }
                }
            }
        }
        SparklineKind::Column | SparklineKind::WinLoss => {
            let slot_w = plot_w / (n.max(1) as f64);
            let bar_w = (slot_w * 0.68).max(1.0);
            for (idx, pt) in spark.points.iter().enumerate() {
                if let Some(v) = pt.value {
                    if spark.kind == SparklineKind::WinLoss && v.abs() < 1e-12 {
                        continue;
                    }
                    let x = pad_x + (idx as f64) * slot_w + 0.5 * (slot_w - bar_w);
                    let target_v = if spark.kind == SparklineKind::WinLoss {
                        if v > 0.0 {
                            1.0
                        } else {
                            -1.0
                        }
                    } else {
                        v
                    };
                    let y_val = map_y(target_v);
                    let top = y_val.min(zero_y);
                    let bh = (y_val - zero_y).abs().max(1.0);
                    let _ = write!(svg,
                        "<rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" fill=\"#{}\"/>",
                        x,
                        top,
                        bar_w,
                        bh,
                        argb_to_rgb_hex(pt.color_argb)
                    );
                }
            }
        }
    }

    svg.push_str("</svg>");
    svg
}

/// Serializes sparkline groups into an OOXML `<x14:sparklineGroups>` extension XML fragment.
pub fn serialize_sparkline_groups_ooxml(groups: &[SparklineGroupSpec]) -> String {
    if groups.is_empty() {
        return String::new();
    }
    let mut xml = String::from(
        "<x14:sparklineGroups xmlns:x14=\"http://schemas.microsoft.com/office/spreadsheetml/2009/9/main\" xmlns:xm=\"http://schemas.microsoft.com/office/excel/2006/main\">",
    );
    for g in groups {
        let emp = match g.empty_mode {
            SparklineEmptyMode::Gaps => "gap",
            SparklineEmptyMode::Zero => "zero",
            SparklineEmptyMode::Span => "span",
        };
        let _ = write!(
            xml,
            "<x14:sparklineGroup type=\"{}\" displayEmptyCellsAs=\"{}\"",
            g.kind.ooxml_str(),
            emp
        );
        if g.show_markers {
            xml.push_str(" markers=\"1\"");
        }
        if g.show_high {
            xml.push_str(" high=\"1\"");
        }
        if g.show_low {
            xml.push_str(" low=\"1\"");
        }
        if g.show_first {
            xml.push_str(" first=\"1\"");
        }
        if g.show_last {
            xml.push_str(" last=\"1\"");
        }
        if g.show_negative {
            xml.push_str(" negative=\"1\"");
        }
        if g.display_x_axis {
            xml.push_str(" displayXAxis=\"1\"");
        }
        if g.right_to_left {
            xml.push_str(" rightToLeft=\"1\"");
        }
        xml.push('>');
        let _ = write!(
            xml,
            "<x14:colorSeries rgb=\"FF{}\"/>",
            argb_to_rgb_hex(g.palette.series_argb)
        );
        let _ = write!(
            xml,
            "<x14:colorNegative rgb=\"FF{}\"/>",
            argb_to_rgb_hex(g.palette.negative_argb)
        );
        let _ = write!(
            xml,
            "<x14:colorHigh rgb=\"FF{}\"/>",
            argb_to_rgb_hex(g.palette.high_argb)
        );
        let _ = write!(
            xml,
            "<x14:colorLow rgb=\"FF{}\"/>",
            argb_to_rgb_hex(g.palette.low_argb)
        );
        xml.push_str("<x14:sparklines>");
        for item in &g.items {
            let f_str = match &item.data_sheet {
                Some(sn) => format!(
                    "'{}'!{}",
                    sn.replace('\'', "''"),
                    item.data_rect.to_a1_range()
                ),
                None => item.data_rect.to_a1_range(),
            };
            let _ = write!(
                xml,
                "<x14:sparkline><xm:f>{}</xm:f><xm:sqref>{}</xm:sqref></x14:sparkline>",
                escape_svg(&f_str),
                item.location.to_a1()
            );
        }
        xml.push_str("</x14:sparklines></x14:sparklineGroup>");
    }
    xml.push_str("</x14:sparklineGroups>");
    xml
}

/// Renders a `ChartSceneGraph` into a standalone SVG document string.
pub fn render_chart_svg(scene: &ChartSceneGraph) -> String {
    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{:.1}\" height=\"{:.1}\" viewBox=\"0 0 {:.1} {:.1}\">\n",
        scene.width_px, scene.height_px, scene.width_px, scene.height_px
    );

    for prim in &scene.primitives {
        match prim {
            ChartPrimitive::Rect {
                x,
                y,
                w,
                h,
                fill_argb,
                stroke_argb,
            } => {
                let stroke = match stroke_argb {
                    Some(sa) => format!(" stroke=\"#{}\" stroke-width=\"1\"", argb_to_rgb_hex(*sa)),
                    None => String::new(),
                };
                let _ = writeln!(svg,
                    "  <rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" fill=\"#{}\"{}/>",
                    x,
                    y,
                    w,
                    h,
                    argb_to_rgb_hex(*fill_argb),
                    stroke
                );
            }
            ChartPrimitive::Polyline {
                points,
                stroke_argb,
                stroke_width,
                dashed,
            } => {
                if points.len() >= 2 {
                    let pts = points
                        .iter()
                        .map(|&(px, py)| format!("{:.2},{:.2}", px, py))
                        .collect::<Vec<_>>()
                        .join(" ");
                    let dash = if *dashed {
                        " stroke-dasharray=\"5,4\""
                    } else {
                        ""
                    };
                    let _ = writeln!(svg,
                        "  <polyline fill=\"none\" stroke=\"#{}\" stroke-width=\"{:.2}\"{} points=\"{}\"/>",
                        argb_to_rgb_hex(*stroke_argb),
                        stroke_width,
                        dash,
                        pts
                    );
                }
            }
            ChartPrimitive::Polygon {
                points,
                fill_argb,
                fill_opacity,
                stroke_argb,
            } => {
                if points.len() >= 3 {
                    let pts = points
                        .iter()
                        .map(|&(px, py)| format!("{:.2},{:.2}", px, py))
                        .collect::<Vec<_>>()
                        .join(" ");
                    let stroke = match stroke_argb {
                        Some(sa) => {
                            format!(" stroke=\"#{}\" stroke-width=\"1\"", argb_to_rgb_hex(*sa))
                        }
                        None => String::new(),
                    };
                    let _ = writeln!(
                        svg,
                        "  <polygon fill=\"#{}\" fill-opacity=\"{:.2}\"{} points=\"{}\"/>",
                        argb_to_rgb_hex(*fill_argb),
                        fill_opacity,
                        stroke,
                        pts
                    );
                }
            }
            ChartPrimitive::Circle {
                cx,
                cy,
                r,
                fill_argb,
            } => {
                let _ = writeln!(
                    svg,
                    "  <circle cx=\"{:.2}\" cy=\"{:.2}\" r=\"{:.2}\" fill=\"#{}\"/>",
                    cx,
                    cy,
                    r,
                    argb_to_rgb_hex(*fill_argb)
                );
            }
            ChartPrimitive::PieSlice {
                cx,
                cy,
                outer_r,
                inner_r,
                start_rad,
                end_rad,
                fill_argb,
            } => {
                let sweep = (end_rad - start_rad).clamp(0.0, 2.0 * PI);
                if sweep >= 2.0 * PI - 1e-5 && *inner_r <= 0.1 {
                    let _ = writeln!(
                        svg,
                        "  <circle cx=\"{:.2}\" cy=\"{:.2}\" r=\"{:.2}\" fill=\"#{}\"/>",
                        cx,
                        cy,
                        outer_r,
                        argb_to_rgb_hex(*fill_argb)
                    );
                } else if sweep > 1e-6 {
                    let large_arc = if sweep > PI { 1 } else { 0 };
                    let x0 = cx + outer_r * start_rad.cos();
                    let y0 = cy + outer_r * start_rad.sin();
                    let x1 = cx + outer_r * end_rad.cos();
                    let y1 = cy + outer_r * end_rad.sin();
                    let d = if *inner_r > 0.5 {
                        let ix1 = cx + inner_r * end_rad.cos();
                        let iy1 = cy + inner_r * end_rad.sin();
                        let ix0 = cx + inner_r * start_rad.cos();
                        let iy0 = cy + inner_r * start_rad.sin();
                        format!(
                            "M {:.2} {:.2} A {:.2} {:.2} 0 {} 1 {:.2} {:.2} L {:.2} {:.2} A {:.2} {:.2} 0 {} 0 {:.2} {:.2} Z",
                            x0, y0, outer_r, outer_r, large_arc, x1, y1, ix1, iy1, inner_r, inner_r, large_arc, ix0, iy0
                        )
                    } else {
                        format!(
                            "M {:.2} {:.2} L {:.2} {:.2} A {:.2} {:.2} 0 {} 1 {:.2} {:.2} Z",
                            cx, cy, x0, y0, outer_r, outer_r, large_arc, x1, y1
                        )
                    };
                    let _ = writeln!(
                        svg,
                        "  <path d=\"{}\" fill=\"#{}\" stroke=\"#FFFFFF\" stroke-width=\"1\"/>",
                        d,
                        argb_to_rgb_hex(*fill_argb)
                    );
                }
            }
            ChartPrimitive::Text {
                x,
                y,
                text,
                font_size_px,
                bold,
                color_argb,
                anchor,
            } => {
                let fw = if *bold { " font-weight=\"bold\"" } else { "" };
                let _ = writeln!(svg,
                    "  <text x=\"{:.2}\" y=\"{:.2}\" font-family=\"Liberation Sans,sans-serif\" font-size=\"{:.1}\" fill=\"#{}\" text-anchor=\"{}\"{}>{}</text>",
                    x,
                    y,
                    font_size_px,
                    argb_to_rgb_hex(*color_argb),
                    anchor,
                    fw,
                    escape_svg(text)
                );
            }
        }
    }

    svg.push_str("</svg>");
    svg
}
