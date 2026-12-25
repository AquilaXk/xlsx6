#![allow(clippy::needless_range_loop)]
use std::f64::consts::PI;
use std::fmt::Write;

use xlsx6_grid::{argb_to_rgb_hex, CellAddr, CellRect, CellValue, ColorSpec, SheetId};

use crate::{EngineError, IntoSheetSelector, WorkbookEngine};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SparklineKind {
    Line,
    Column,
    WinLoss,
}

impl SparklineKind {
    pub fn ooxml_str(self) -> &'static str {
        match self {
            SparklineKind::Line => "line",
            SparklineKind::Column => "column",
            SparklineKind::WinLoss => "stacked",
        }
    }

    pub fn from_ooxml_str(s: &str) -> Self {
        match s.trim() {
            "column" => SparklineKind::Column,
            "stacked" | "winloss" => SparklineKind::WinLoss,
            _ => SparklineKind::Line,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SparklineEmptyMode {
    Gaps,
    Zero,
    Span,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SparklineAxisMode {
    Individual,
    Group,
    Custom(f64),
}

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SparklineItemSpec {
    pub data_sheet: Option<String>,
    pub data_rect: CellRect,
    pub location: CellAddr,
}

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

#[derive(Debug, Clone, PartialEq)]
pub struct EvaluatedSparkline {
    pub location: CellAddr,
    pub kind: SparklineKind,
    pub y_min: f64,
    pub y_max: f64,
    pub zero_y_norm: f64,
    pub points: Vec<EvaluatedSparklinePoint>,
}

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
    Pie,
    Doughnut,
    Radar,
    Waterfall,
    Histogram,
    BoxWhisker,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrendlineKind {
    Linear,
    Exponential,
    Logarithmic,
    Power,
    Polynomial { degree: usize },
    MovingAverage { period: usize },
}

#[derive(Debug, Clone, PartialEq)]
pub struct TrendlineSpec {
    pub kind: TrendlineKind,
    pub forward_periods: f64,
    pub backward_periods: f64,
    pub display_equation: bool,
    pub display_r_squared: bool,
    pub stroke_argb: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FittedTrendline {
    pub equation_text: String,
    pub r_squared: Option<f64>,
    pub coefficients: Vec<f64>,
    pub sampled_curve: Vec<(f64, f64)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AxisScaleKind {
    Linear,
    Log10,
}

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LegendPlacement {
    None,
    Right,
    Bottom,
    Top,
    Left,
}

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

#[derive(Debug, Clone, PartialEq)]
pub struct ComputedAxisTicks {
    pub min: f64,
    pub max: f64,
    pub step: f64,
    pub ticks: Vec<f64>,
}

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
        for r in (col + 1)..n {
            if a[r][col].abs() > best {
                best = a[r][col].abs();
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
        for j in col..n {
            a[col][j] /= diag;
        }
        b[col] /= diag;
        for r in 0..n {
            if r != col {
                let f = a[r][col];
                for j in col..n {
                    a[r][j] -= f * a[col][j];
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

impl WorkbookEngine {
    pub fn add_sparkline_group(
        &mut self,
        sheet: impl IntoSheetSelector,
        group: SparklineGroupSpec,
    ) -> Result<(), EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        self.run_checkpointed_edit(|eng| {
            let list = eng.editor_meta.sparkline_groups.entry(sid).or_default();
            list.retain(|g| g.uid != group.uid);
            list.push(group);
            Ok(())
        })
    }

    pub fn remove_sparkline_group(
        &mut self,
        sheet: impl IntoSheetSelector,
        uid: &str,
    ) -> Result<bool, EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        self.run_checkpointed_edit(|eng| {
            if let Some(list) = eng.editor_meta.sparkline_groups.get_mut(&sid) {
                let before = list.len();
                list.retain(|g| g.uid != uid);
                Ok(list.len() < before)
            } else {
                Ok(false)
            }
        })
    }

    pub fn sparkline_groups(
        &self,
        sheet: impl IntoSheetSelector,
    ) -> Result<&[SparklineGroupSpec], EngineError> {
        let sid = sheet.resolve_sheet(self)?;
        Ok(self
            .editor_meta
            .sparkline_groups
            .get(&sid)
            .map(|v| v.as_slice())
            .unwrap_or(&[]))
    }

    pub fn evaluate_sparkline_group(
        &self,
        host_sheet: impl IntoSheetSelector,
        group: &SparklineGroupSpec,
    ) -> Result<Vec<EvaluatedSparkline>, EngineError> {
        let host_sid = host_sheet.resolve_sheet(self)?;

        let mut raw_series_list: Vec<Vec<Option<f64>>> = Vec::with_capacity(group.items.len());
        let mut group_min = f64::INFINITY;
        let mut group_max = f64::NEG_INFINITY;

        for item in &group.items {
            let data_sid = match &item.data_sheet {
                Some(sn) => self
                    .sheet_id(sn)
                    .ok_or_else(|| EngineError::SheetNotFound(sn.clone()))?,
                None => host_sid,
            };
            let sh = &self.sheets[data_sid.0 as usize];
            let mut vals: Vec<Option<f64>> = Vec::new();

            for r in item.data_rect.min_row..=item.data_rect.max_row {
                if !group.display_hidden && sh.is_row_hidden(r) {
                    continue;
                }
                for c in item.data_rect.min_col..=item.data_rect.max_col {
                    if !group.display_hidden
                        && sh.col_widths.iter().any(|cw| {
                            c >= cw.min_col && c <= cw.max_col && (cw.hidden || cw.width <= 0.0)
                        })
                    {
                        continue;
                    }
                    let v_opt = match sh.get_value(CellAddr { row: r, col: c }) {
                        CellValue::Number(n) if n.is_finite() => Some(n),
                        CellValue::Blank => match group.empty_mode {
                            SparklineEmptyMode::Zero => Some(0.0),
                            SparklineEmptyMode::Gaps | SparklineEmptyMode::Span => None,
                        },
                        _ => None,
                    };
                    if let Some(v) = v_opt {
                        group_min = group_min.min(v);
                        group_max = group_max.max(v);
                    }
                    vals.push(v_opt);
                }
            }

            if group.right_to_left {
                vals.reverse();
            }
            if group.empty_mode == SparklineEmptyMode::Span {
                vals.retain(|x| x.is_some());
            }
            raw_series_list.push(vals);
        }

        if !group_min.is_finite() {
            group_min = 0.0;
            group_max = 1.0;
        }

        let mut out = Vec::with_capacity(group.items.len());
        for (item, vals) in group.items.iter().zip(raw_series_list) {
            let mut ind_min = f64::INFINITY;
            let mut ind_max = f64::NEG_INFINITY;
            let mut first_idx = None;
            let mut last_idx = None;

            for (idx, &vo) in vals.iter().enumerate() {
                if let Some(v) = vo {
                    if first_idx.is_none() {
                        first_idx = Some(idx);
                    }
                    last_idx = Some(idx);
                    ind_min = ind_min.min(v);
                    ind_max = ind_max.max(v);
                }
            }
            if !ind_min.is_finite() {
                ind_min = 0.0;
                ind_max = 1.0;
            }

            let mut y_min = match group.min_axis_mode {
                SparklineAxisMode::Individual => ind_min,
                SparklineAxisMode::Group => group_min,
                SparklineAxisMode::Custom(v) => v,
            };
            let mut y_max = match group.max_axis_mode {
                SparklineAxisMode::Individual => ind_max,
                SparklineAxisMode::Group => group_max,
                SparklineAxisMode::Custom(v) => v,
            };
            if group.kind == SparklineKind::Column {
                y_min = y_min.min(0.0);
                y_max = y_max.max(0.0);
            } else if group.kind == SparklineKind::WinLoss {
                y_min = -1.0;
                y_max = 1.0;
            }
            if (y_max - y_min).abs() < 1e-12 {
                y_min -= 0.5;
                y_max += 0.5;
            }

            let zero_y_norm = ((0.0 - y_min) / (y_max - y_min)).clamp(0.0, 1.0);
            let denom_x = (vals.len().saturating_sub(1)).max(1) as f64;
            let mut points = Vec::with_capacity(vals.len());

            for (idx, vo) in vals.into_iter().enumerate() {
                let is_first = Some(idx) == first_idx;
                let is_last = Some(idx) == last_idx;
                let is_high = vo.is_some_and(|v| (v - ind_max).abs() <= 1e-11);
                let is_low = vo.is_some_and(|v| (v - ind_min).abs() <= 1e-11);
                let is_neg = vo.is_some_and(|v| v < 0.0);

                let color = if group.show_high && is_high {
                    group.palette.high_argb
                } else if group.show_low && is_low {
                    group.palette.low_argb
                } else if group.show_first && is_first {
                    group.palette.first_argb
                } else if group.show_last && is_last {
                    group.palette.last_argb
                } else if group.show_negative && is_neg {
                    group.palette.negative_argb
                } else if group.show_markers && group.kind == SparklineKind::Line {
                    group.palette.markers_argb
                } else {
                    group.palette.series_argb
                };

                points.push(EvaluatedSparklinePoint {
                    index: idx,
                    x_norm: (idx as f64) / denom_x,
                    value: vo,
                    is_first,
                    is_last,
                    is_high,
                    is_low,
                    is_negative: is_neg,
                    color_argb: color,
                });
            }

            out.push(EvaluatedSparkline {
                location: item.location,
                kind: group.kind,
                y_min,
                y_max,
                zero_y_norm,
                points,
            });
        }

        Ok(out)
    }

    pub fn upsert_chart(&mut self, chart: ChartSpec) -> Result<(), EngineError> {
        if chart.id.trim().is_empty() {
            return Err(EngineError::InvalidActionPayload(
                "chart id cannot be empty".to_owned(),
            ));
        }
        self.run_checkpointed_edit(|eng| {
            eng.editor_meta.charts.insert(chart.id.clone(), chart);
            Ok(())
        })
    }

    pub fn remove_chart(&mut self, chart_id: &str) -> Result<bool, EngineError> {
        self.run_checkpointed_edit(|eng| Ok(eng.editor_meta.charts.remove(chart_id).is_some()))
    }

    pub fn charts(&self) -> Vec<&ChartSpec> {
        self.editor_meta.charts.values().collect()
    }

    fn collect_range_numbers(&self, sid: SheetId, rect: CellRect) -> Vec<f64> {
        let sh = match self.sheets.get(sid.0 as usize) {
            Some(s) => s,
            None => return Vec::new(),
        };
        let mut out = Vec::new();
        for r in rect.min_row..=rect.max_row {
            for c in rect.min_col..=rect.max_col {
                match sh.get_value(CellAddr { row: r, col: c }) {
                    CellValue::Number(n) if n.is_finite() => out.push(n),
                    _ => out.push(0.0),
                }
            }
        }
        out
    }

    fn collect_range_labels(&self, sid: SheetId, rect: CellRect) -> Vec<String> {
        let sh = match self.sheets.get(sid.0 as usize) {
            Some(s) => s,
            None => return Vec::new(),
        };
        let mut out = Vec::new();
        for r in rect.min_row..=rect.max_row {
            for c in rect.min_col..=rect.max_col {
                let s = match sh.get_value(CellAddr { row: r, col: c }) {
                    CellValue::Text(t) => t,
                    CellValue::Number(n) => {
                        if n.fract() == 0.0 && n.abs() < 1e15 {
                            format!("{}", n as i64)
                        } else {
                            format!("{}", n)
                        }
                    }
                    CellValue::Bool(b) => if b { "TRUE" } else { "FALSE" }.to_owned(),
                    CellValue::Error(e) => e.as_excel_str().to_owned(),
                    CellValue::Blank => String::new(),
                };
                out.push(s);
            }
        }
        out
    }

    pub fn build_chart_scene(&self, chart: &ChartSpec) -> ChartSceneGraph {
        let w = chart.width_px.max(240.0);
        let h = chart.height_px.max(160.0);

        let top_pad = if chart.title.is_some() { 40.0 } else { 20.0 };
        let bottom_pad = if chart.legend == LegendPlacement::Bottom {
            54.0
        } else {
            34.0
        };
        let left_pad = 54.0;
        let right_pad = if chart.legend == LegendPlacement::Right {
            110.0
        } else {
            24.0
        };

        let plot_x = left_pad;
        let plot_y = top_pad;
        let plot_w = (w - left_pad - right_pad).max(60.0);
        let plot_h = (h - top_pad - bottom_pad).max(50.0);

        let accent_palette: [u32; 6] = [
            0xFF44_72C4,
            0xFFED_7D31,
            0xFFA5_A5A5,
            0xFFFF_C000,
            0xFF5B_9BD5,
            0xFF70_AD47,
        ];

        let mut series_vals: Vec<Vec<f64>> = Vec::with_capacity(chart.series.len());
        let mut series_xs: Vec<Option<Vec<f64>>> = Vec::with_capacity(chart.series.len());
        let mut series_colors: Vec<u32> = Vec::with_capacity(chart.series.len());
        let mut categories: Vec<String> = Vec::new();

        for (idx, s) in chart.series.iter().enumerate() {
            if categories.is_empty() {
                if let Some((csid, crect)) = s.categories_range {
                    categories = self.collect_range_labels(csid, crect);
                }
            }
            let ys = self.collect_range_numbers(s.values_range.0, s.values_range.1);
            let xs = s
                .x_values_range
                .map(|(xsid, xrect)| self.collect_range_numbers(xsid, xrect));
            let col = s
                .color
                .and_then(|c| c.resolve_argb(&self.styles.theme))
                .unwrap_or(accent_palette[idx % accent_palette.len()]);
            series_vals.push(ys);
            series_xs.push(xs);
            series_colors.push(col);
        }

        let max_pts = series_vals.iter().map(|v| v.len()).max().unwrap_or(0);
        while categories.len() < max_pts {
            categories.push(format!("{}", categories.len() + 1));
        }

        let mut prims: Vec<ChartPrimitive> = Vec::new();
        prims.push(ChartPrimitive::Rect {
            x: 0.0,
            y: 0.0,
            w,
            h,
            fill_argb: 0xFFFF_FFFF,
            stroke_argb: Some(0xFFD9_D9D9),
        });

        if let Some(ref title) = chart.title {
            prims.push(ChartPrimitive::Text {
                x: w * 0.5,
                y: 24.0,
                text: title.clone(),
                font_size_px: 15.0,
                bold: true,
                color_argb: 0xFF26_2626,
                anchor: "middle",
            });
        }

        if matches!(chart.kind, ChartKind::Pie | ChartKind::Doughnut) {
            let vals = series_vals.first().cloned().unwrap_or_default();
            let total: f64 = vals.iter().map(|v| v.max(0.0)).sum();
            let cx = plot_x + plot_w * 0.5;
            let cy = plot_y + plot_h * 0.5;
            let outer_r = (plot_w.min(plot_h) * 0.42).max(20.0);
            let inner_r = if chart.kind == ChartKind::Doughnut {
                outer_r * 0.52
            } else {
                0.0
            };

            if total > 1e-12 {
                let mut angle = -PI * 0.5;
                for (i, &v) in vals.iter().enumerate() {
                    if v <= 0.0 {
                        continue;
                    }
                    let sweep = (v / total) * 2.0 * PI;
                    prims.push(ChartPrimitive::PieSlice {
                        cx,
                        cy,
                        outer_r,
                        inner_r,
                        start_rad: angle,
                        end_rad: angle + sweep,
                        fill_argb: accent_palette[i % accent_palette.len()],
                    });
                    angle += sweep;
                }
            }

            return ChartSceneGraph {
                width_px: w,
                height_px: h,
                plot_box: (plot_x, plot_y, plot_w, plot_h),
                y_ticks: ComputedAxisTicks {
                    min: 0.0,
                    max: total.max(1.0),
                    step: total.max(1.0),
                    ticks: vec![0.0, total.max(1.0)],
                },
                fitted_trendlines: Vec::new(),
                primitives: prims,
            };
        }

        let is_percent_stacked = matches!(
            chart.kind,
            ChartKind::ColumnPercentStacked | ChartKind::BarPercentStacked
        );
        let is_stacked = is_percent_stacked
            || matches!(
                chart.kind,
                ChartKind::ColumnStacked | ChartKind::BarStacked | ChartKind::AreaStacked
            );

        let (data_min, data_max) = if is_percent_stacked {
            (0.0, 100.0)
        } else if is_stacked {
            let mut hi = 0.0f64;
            let mut lo = 0.0f64;
            for pt_i in 0..max_pts {
                let mut pos_sum = 0.0;
                let mut neg_sum = 0.0;
                for sv in &series_vals {
                    let v = sv.get(pt_i).copied().unwrap_or(0.0);
                    if v >= 0.0 {
                        pos_sum += v;
                    } else {
                        neg_sum += v;
                    }
                }
                hi = hi.max(pos_sum);
                lo = lo.min(neg_sum);
            }
            (lo, hi)
        } else if chart.kind == ChartKind::Waterfall {
            let mut run = 0.0;
            let mut lo = 0.0f64;
            let mut hi = 0.0f64;
            if let Some(sv) = series_vals.first() {
                for &v in sv {
                    run += v;
                    lo = lo.min(run);
                    hi = hi.max(run);
                }
            }
            (lo, hi)
        } else {
            let mut lo = f64::INFINITY;
            let mut hi = f64::NEG_INFINITY;
            for sv in &series_vals {
                for &v in sv {
                    lo = lo.min(v);
                    hi = hi.max(v);
                }
            }
            if !lo.is_finite() {
                (0.0, 1.0)
            } else {
                (lo, hi)
            }
        };

        let y_ticks = compute_nice_axis_ticks(data_min, data_max, &chart.y_axis, 6);
        let y_span = (y_ticks.max - y_ticks.min).abs().max(1e-9);
        let map_y = |v: f64| -> f64 {
            let ratio = if chart.y_axis.scale == AxisScaleKind::Log10 {
                let lv = v.max(y_ticks.min.max(1e-9)).log10();
                let lmin = y_ticks.min.max(1e-9).log10();
                let lmax = y_ticks.max.max(1.0).log10();
                (lv - lmin) / (lmax - lmin).max(1e-9)
            } else {
                (v - y_ticks.min) / y_span
            };
            plot_y + plot_h * (1.0 - ratio.clamp(0.0, 1.0))
        };

        if chart.y_axis.show_major_gridlines {
            for &tk in &y_ticks.ticks {
                let gy = map_y(tk);
                prims.push(ChartPrimitive::Polyline {
                    points: vec![(plot_x, gy), (plot_x + plot_w, gy)],
                    stroke_argb: 0xFFE6_E6E6,
                    stroke_width: 1.0,
                    dashed: false,
                });
                prims.push(ChartPrimitive::Text {
                    x: plot_x - 6.0,
                    y: gy + 4.0,
                    text: format_compact_tick(tk),
                    font_size_px: 10.5,
                    bold: false,
                    color_argb: 0xFF59_5959,
                    anchor: "end",
                });
            }
        }

        let zero_y = map_y(0.0);
        let mut fitted_trendlines = Vec::new();

        match chart.kind {
            ChartKind::ColumnClustered
            | ChartKind::ColumnStacked
            | ChartKind::ColumnPercentStacked => {
                let s_cnt = series_vals.len().max(1);
                let cat_w = plot_w / (max_pts.max(1) as f64);

                for pt_i in 0..max_pts {
                    let cx = plot_x + (pt_i as f64 + 0.5) * cat_w;
                    prims.push(ChartPrimitive::Text {
                        x: cx,
                        y: plot_y + plot_h + 15.0,
                        text: categories[pt_i].clone(),
                        font_size_px: 10.5,
                        bold: false,
                        color_argb: 0xFF59_5959,
                        anchor: "middle",
                    });

                    if is_stacked {
                        let abs_sum: f64 = series_vals
                            .iter()
                            .map(|sv| sv.get(pt_i).copied().unwrap_or(0.0).abs())
                            .sum();
                        let bar_w = (cat_w * 0.58).max(2.0);
                        let bx = cx - 0.5 * bar_w;
                        let mut pos_base = 0.0;
                        let mut neg_base = 0.0;

                        for (s_i, sv) in series_vals.iter().enumerate() {
                            let mut v = sv.get(pt_i).copied().unwrap_or(0.0);
                            if is_percent_stacked {
                                v = if abs_sum > 1e-12 {
                                    (v / abs_sum) * 100.0
                                } else {
                                    0.0
                                };
                            }
                            if v.abs() < 1e-12 {
                                continue;
                            }
                            let (v0, v1) = if v >= 0.0 {
                                let start = pos_base;
                                pos_base += v;
                                (start, pos_base)
                            } else {
                                let start = neg_base;
                                neg_base += v;
                                (start, neg_base)
                            };
                            let y0 = map_y(v0);
                            let y1 = map_y(v1);
                            prims.push(ChartPrimitive::Rect {
                                x: bx,
                                y: y0.min(y1),
                                w: bar_w,
                                h: (y0 - y1).abs().max(1.0),
                                fill_argb: series_colors[s_i],
                                stroke_argb: None,
                            });
                        }
                    } else {
                        let group_w = cat_w * 0.74;
                        let bar_w = (group_w / (s_cnt as f64)).max(1.5);
                        let group_left = cx - 0.5 * group_w;
                        for (s_i, sv) in series_vals.iter().enumerate() {
                            let v = sv.get(pt_i).copied().unwrap_or(0.0);
                            let yv = map_y(v);
                            prims.push(ChartPrimitive::Rect {
                                x: group_left + (s_i as f64) * bar_w,
                                y: yv.min(zero_y),
                                w: (bar_w - 1.0).max(1.0),
                                h: (yv - zero_y).abs().max(1.0),
                                fill_argb: series_colors[s_i],
                                stroke_argb: None,
                            });
                        }
                    }
                }
            }

            ChartKind::Pie | ChartKind::Doughnut => {}

            ChartKind::BarClustered | ChartKind::BarStacked | ChartKind::BarPercentStacked => {
                let s_cnt = series_vals.len().max(1);
                let cat_h = plot_h / (max_pts.max(1) as f64);
                let map_x = |v: f64| -> f64 {
                    plot_x + plot_w * ((v - y_ticks.min) / y_span).clamp(0.0, 1.0)
                };
                let zero_x = map_x(0.0);

                for pt_i in 0..max_pts {
                    let cy = plot_y + (pt_i as f64 + 0.5) * cat_h;
                    let group_h = cat_h * 0.72;
                    let bar_h = (group_h / (s_cnt as f64)).max(1.5);
                    let group_top = cy - 0.5 * group_h;
                    for (s_i, sv) in series_vals.iter().enumerate() {
                        let v = sv.get(pt_i).copied().unwrap_or(0.0);
                        let xv = map_x(v);
                        prims.push(ChartPrimitive::Rect {
                            x: xv.min(zero_x),
                            y: group_top + (s_i as f64) * bar_h,
                            w: (xv - zero_x).abs().max(1.0),
                            h: (bar_h - 1.0).max(1.0),
                            fill_argb: series_colors[s_i],
                            stroke_argb: None,
                        });
                    }
                }
            }

            ChartKind::Waterfall => {
                if let Some(sv) = series_vals.first() {
                    let cat_w = plot_w / (sv.len().max(1) as f64);
                    let bar_w = (cat_w * 0.6).max(2.0);
                    let mut running = 0.0;
                    for (i, &v) in sv.iter().enumerate() {
                        let next_run = running + v;
                        let y0 = map_y(running);
                        let y1 = map_y(next_run);
                        let col = if v >= 0.0 { 0xFF44_72C4 } else { 0xFFED_7D31 };
                        let bx = plot_x + (i as f64 + 0.5) * cat_w - 0.5 * bar_w;
                        prims.push(ChartPrimitive::Rect {
                            x: bx,
                            y: y0.min(y1),
                            w: bar_w,
                            h: (y0 - y1).abs().max(1.5),
                            fill_argb: col,
                            stroke_argb: None,
                        });
                        running = next_run;
                    }
                }
            }

            ChartKind::Line
            | ChartKind::LineMarkers
            | ChartKind::Area
            | ChartKind::AreaStacked
            | ChartKind::Scatter
            | ChartKind::Radar
            | ChartKind::Histogram
            | ChartKind::BoxWhisker => {
                let x_bounds = if chart.kind == ChartKind::Scatter {
                    let mut xlo = f64::INFINITY;
                    let mut xhi = f64::NEG_INFINITY;
                    for (s_i, sv) in series_vals.iter().enumerate() {
                        if let Some(ref xs) = series_xs[s_i] {
                            for &xv in xs {
                                xlo = xlo.min(xv);
                                xhi = xhi.max(xv);
                            }
                        } else {
                            xlo = xlo.min(1.0);
                            xhi = xhi.max(sv.len().max(1) as f64);
                        }
                    }
                    if !xlo.is_finite() || (xhi - xlo).abs() < 1e-12 {
                        (0.0, 1.0)
                    } else {
                        (xlo, xhi)
                    }
                } else {
                    (1.0, max_pts.max(2) as f64)
                };

                let map_x = |xv: f64| -> f64 {
                    plot_x
                        + plot_w
                            * ((xv - x_bounds.0) / (x_bounds.1 - x_bounds.0).max(1e-9))
                                .clamp(0.0, 1.0)
                };

                for (s_i, sv) in series_vals.iter().enumerate() {
                    let mut data_xy: Vec<(f64, f64)> = Vec::with_capacity(sv.len());
                    let mut screen_pts: Vec<(f64, f64)> = Vec::with_capacity(sv.len());

                    for (i, &yv) in sv.iter().enumerate() {
                        let xv = series_xs[s_i]
                            .as_ref()
                            .and_then(|xs| xs.get(i).copied())
                            .unwrap_or((i + 1) as f64);
                        data_xy.push((xv, yv));
                        screen_pts.push((map_x(xv), map_y(yv)));
                    }

                    if matches!(chart.kind, ChartKind::Area | ChartKind::AreaStacked)
                        && screen_pts.len() >= 2
                    {
                        let mut poly = screen_pts.clone();
                        if let Some(&(lx, _)) = screen_pts.last() {
                            poly.push((lx, zero_y));
                        }
                        poly.push((screen_pts[0].0, zero_y));
                        prims.push(ChartPrimitive::Polygon {
                            points: poly,
                            fill_argb: series_colors[s_i],
                            fill_opacity: 0.32,
                            stroke_argb: Some(series_colors[s_i]),
                        });
                    }

                    if chart.kind != ChartKind::Scatter && screen_pts.len() >= 2 {
                        prims.push(ChartPrimitive::Polyline {
                            points: screen_pts.clone(),
                            stroke_argb: series_colors[s_i],
                            stroke_width: 2.0,
                            dashed: false,
                        });
                    }

                    if matches!(chart.kind, ChartKind::LineMarkers | ChartKind::Scatter) {
                        for &(px, py) in &screen_pts {
                            prims.push(ChartPrimitive::Circle {
                                cx: px,
                                cy: py,
                                r: 3.2,
                                fill_argb: series_colors[s_i],
                            });
                        }
                    }

                    if let Some(ref tl_spec) = chart.series[s_i].trendline {
                        if let Some(fitted) = fit_series_trendline(&data_xy, tl_spec) {
                            let curve_screen: Vec<(f64, f64)> = fitted
                                .sampled_curve
                                .iter()
                                .map(|&(tx, ty)| (map_x(tx), map_y(ty)))
                                .collect();
                            prims.push(ChartPrimitive::Polyline {
                                points: curve_screen,
                                stroke_argb: tl_spec.stroke_argb,
                                stroke_width: 1.5,
                                dashed: true,
                            });
                            fitted_trendlines.push((s_i, fitted));
                        }
                    }
                }
            }
        }

        if chart.legend != LegendPlacement::None && !chart.series.is_empty() {
            for (s_i, s) in chart.series.iter().enumerate() {
                let (lx, ly) = match chart.legend {
                    LegendPlacement::Right => {
                        (plot_x + plot_w + 12.0, plot_y + 14.0 + (s_i as f64) * 18.0)
                    }
                    _ => (plot_x + (s_i as f64) * 110.0, h - 16.0),
                };
                prims.push(ChartPrimitive::Rect {
                    x: lx,
                    y: ly - 8.0,
                    w: 10.0,
                    h: 10.0,
                    fill_argb: series_colors[s_i],
                    stroke_argb: None,
                });
                prims.push(ChartPrimitive::Text {
                    x: lx + 14.0,
                    y: ly + 1.0,
                    text: s.name.clone(),
                    font_size_px: 10.5,
                    bold: false,
                    color_argb: 0xFF40_4040,
                    anchor: "start",
                });
            }
        }

        ChartSceneGraph {
            width_px: w,
            height_px: h,
            plot_box: (plot_x, plot_y, plot_w, plot_h),
            y_ticks,
            fitted_trendlines,
            primitives: prims,
        }
    }

    pub fn serialize_chart_ooxml(&self, chart: &ChartSpec) -> String {
        let tag = match chart.kind {
            ChartKind::BarClustered | ChartKind::BarStacked | ChartKind::BarPercentStacked => {
                "c:barChart"
            }
            ChartKind::Line | ChartKind::LineMarkers => "c:lineChart",
            ChartKind::Area | ChartKind::AreaStacked => "c:areaChart",
            ChartKind::Pie => "c:pieChart",
            ChartKind::Doughnut => "c:doughnutChart",
            ChartKind::Scatter => "c:scatterChart",
            ChartKind::Radar => "c:radarChart",
            _ => "c:barChart",
        };
        let mut xml = String::from(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><c:chartSpace xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"><c:chart>",
        );
        if let Some(ref t) = chart.title {
            let _ = write!(xml,
                "<c:title><c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p><a:r><a:t>{}</a:t></a:r></a:p></c:rich></c:tx></c:title>",
                escape_svg(t)
            );
        }
        let _ = write!(xml, "<c:plotArea><{}>", tag);
        for (idx, s) in chart.series.iter().enumerate() {
            let sh_name = self
                .sheets
                .get(s.values_range.0 .0 as usize)
                .map(|sh| sh.name.as_str())
                .unwrap_or("Sheet1");
            let formula = format!(
                "'{}'!{}",
                sh_name.replace('\'', "''"),
                s.values_range.1.to_a1_range()
            );
            let _ = write!(xml,
                "<c:ser><c:idx val=\"{}\"/><c:order val=\"{}\"/><c:tx><c:v>{}</c:v></c:tx><c:val><c:numRef><c:f>{}</c:f></c:numRef></c:val></c:ser>",
                idx,
                idx,
                escape_svg(&s.name),
                escape_svg(&formula)
            );
        }
        let _ = write!(xml, "</{}></c:plotArea></c:chart></c:chartSpace>", tag);
        xml
    }
}

fn format_compact_tick(v: f64) -> String {
    if v.abs() < 1e-12 {
        return "0".to_owned();
    }
    if v.fract().abs() < 1e-9 && v.abs() < 1e12 {
        format!("{}", v.round() as i64)
    } else {
        format!("{:.2}", v)
    }
}
