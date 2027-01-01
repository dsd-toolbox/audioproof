//! Deterministic SVG plot rendering using `plotters` (behind the `plots` feature).
//!
//! Renders the plot data arrays produced by [`crate::measure::measure_device`] (and
//! `metrics.rates` for the rate table) to standalone SVGs using `plotters-svg`, with
//! no system font library dependency.

use crate::error::{Error, Result};
use crate::levels::db_of;
use plotters::coord::ranged1d::Ranged;
use plotters::prelude::*;
use serde_json::Value;
use std::path::{Path, PathBuf};

/// Default SVG width in pixels (matches Python `7.5 in` at 100 dpi).
pub const PLOT_WIDTH: u32 = 750;
/// Default SVG height in pixels (matches Python `3.9 in` at 100 dpi).
pub const PLOT_HEIGHT: u32 = 390;

/// Colour palette matching the Python report module (colour-blind-safe Okabe-Ito set).
pub const PALETTE: [RGBColor; 8] = [
    RGBColor(0x00, 0x72, 0xB2),
    RGBColor(0xE6, 0x9F, 0x00),
    RGBColor(0x00, 0x9E, 0x73),
    RGBColor(0xD5, 0x5E, 0x00),
    RGBColor(0xCC, 0x79, 0xA7),
    RGBColor(0x56, 0xB4, 0xE9),
    RGBColor(0x7A, 0x7A, 0x7A),
    RGBColor(0x8C, 0x56, 0x4B),
];

const REF_LINE: RGBColor = RGBColor(0x99, 0x99, 0x99);
const FLOOR_LINE: RGBColor = RGBColor(0xB3, 0x26, 0x1E);
const GRID_COLOR: RGBColor = RGBColor(0xE2, 0xE6, 0xEC);
const FOOTER_COLOR: RGBColor = RGBColor(0x7A, 0x7A, 0x7A);
const PROJECT_URL: &str = "https://github.com/dsd-toolbox/audioproof";

/// Ordered list of plot keys rendered by [`render_all`] when present in a result object.
pub const PLOT_KEYS: &[&str] = &[
    "fr",
    "impulse",
    "noise",
    "levels",
    "multitone",
    "spectrum_1k",
    "filter",
    "step",
    "group_delay",
    "thdn_freq",
    "linearity",
    "imd_sweep",
    "alias",
    "image_rejection",
    "overload",
    "imd_smpte",
    "imd_ccif",
    "tone_15k",
    "jtest",
    "noise_wide",
    "density",
    "rate_table",
];

fn err(msg: impl std::fmt::Display) -> Error {
    Error::Format(format!("plot error: {msg}"))
}

/// The numbers of an array. A missing value (`null`) stays in its place as NaN, so that two arrays still belong together
/// value by value; [`pairs`] leaves such a point out. Exact silence is far below every axis.
fn f64_vec(v: &Value, key: &str) -> Result<Vec<f64>> {
    let arr = v
        .get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| err(format!("missing array `{key}`")))?;
    Ok(arr
        .iter()
        .map(|x| db_of(x).map_or(f64::NAN, |v| v.max(-3000.0)))
        .collect())
}

fn pairs(xs: &[f64], ys: &[f64], positive_x: bool) -> Vec<(f64, f64)> {
    xs.iter()
        .zip(ys.iter())
        .map(|(&x, &y)| (x, y))
        .filter(|(x, y)| x.is_finite() && y.is_finite() && (!positive_x || *x > 0.0))
        .collect()
}

fn x_bounds(
    pts: &[(f64, f64)],
    lo: Option<f64>,
    hi: Option<f64>,
    fallback: (f64, f64),
) -> (f64, f64) {
    let min_x = lo.unwrap_or_else(|| pts.iter().map(|p| p.0).fold(f64::INFINITY, f64::min));
    let max_x = hi.unwrap_or_else(|| pts.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max));
    if !min_x.is_finite() || !max_x.is_finite() || min_x >= max_x {
        fallback
    } else {
        (min_x, max_x)
    }
}

fn y_bounds(pts: &[(f64, f64)], lo: Option<f64>, hi: Option<f64>, pad: f64) -> (f64, f64) {
    let min_y = lo.unwrap_or_else(|| pts.iter().map(|p| p.1).fold(f64::INFINITY, f64::min) - pad);
    let max_y =
        hi.unwrap_or_else(|| pts.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max) + pad);
    if !min_y.is_finite() || !max_y.is_finite() {
        (-1.0, 1.0)
    } else if (max_y - min_y).abs() < 1e-12 {
        (min_y - 1.0, max_y + 1.0)
    } else {
        (min_y, max_y)
    }
}

fn fmt_hz(v: &f64) -> String {
    if *v >= 1000.0 {
        let khz = *v / 1000.0;
        if (khz - khz.round()).abs() < 1e-6 {
            format!("{}kHz", khz.round() as i64)
        } else {
            format!("{khz:.1}kHz")
        }
    } else {
        format!("{}Hz", v.round() as i64)
    }
}

fn footer_text() -> String {
    format!(
        "Measured with audioproof {}, {PROJECT_URL}",
        env!("CARGO_PKG_VERSION")
    )
}

thread_local! {
    /// (points outside the axes, points) of the plot that is being drawn.
    static OUTSIDE: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) };
}

fn with_svg<F>(draw: F) -> Result<String>
where
    F: FnOnce(&DrawingArea<SVGBackend<'_>, plotters::coord::Shift>) -> Result<()>,
{
    let mut svg = String::new();
    {
        let root = SVGBackend::with_string(&mut svg, (PLOT_WIDTH, PLOT_HEIGHT)).into_drawing_area();
        root.fill(&WHITE).map_err(err)?;
        let (body, foot) = root.split_vertically(PLOT_HEIGHT - 16);
        OUTSIDE.with(|c| c.set((0, 0)));
        draw(&body)?;
        let (outside, points) = OUTSIDE.with(std::cell::Cell::get);
        foot.draw_text(
            &footer_text(),
            &("sans-serif", 9)
                .into_text_style(&foot)
                .color(&FOOTER_COLOR),
            (10, 2),
        )
        .map_err(err)?;
        if outside > 0 {
            foot.draw_text(
                &format!("{outside} of {points} points lie outside the axes and are not drawn"),
                &("sans-serif", 9).into_text_style(&foot).color(&RED),
                (PLOT_WIDTH as i32 - 330, 2),
            )
            .map_err(err)?;
        }
        root.present().map_err(err)?;
    }
    Ok(svg)
}

/// The axes of a chart, to cut a series at them before it is drawn.
///
/// `plotters` does not clip: it moves a point outside the axes to the nearest edge, where it
/// looks like a measured value (plotters issue 429). The Python plots cut at the axes too.
#[derive(Clone, Copy)]
struct Frame {
    x: (f64, f64),
    y: (f64, f64),
    log_x: bool,
}

impl Frame {
    fn of<X, Y>(chart: &ChartContext<'_, SVGBackend<'_>, Cartesian2d<X, Y>>, log_x: bool) -> Self
    where
        X: Ranged<ValueType = f64>,
        Y: Ranged<ValueType = f64>,
    {
        let (x, y) = (chart.x_range(), chart.y_range());
        Frame {
            x: (x.start, x.end),
            y: (y.start, y.end),
            log_x,
        }
    }

    fn contains(&self, p: (f64, f64)) -> bool {
        p.0 >= self.x.0 && p.0 <= self.x.1 && p.1 >= self.y.0 && p.1 <= self.y.1
    }

    /// Remember how many points of a series lie outside the axes; `with_svg` writes it under the plot.
    fn count(&self, pts: &[(f64, f64)]) {
        let out = pts.iter().filter(|p| !self.contains(**p)).count();
        OUTSIDE.with(|c| {
            let (n, of) = c.get();
            c.set((n + out, of + pts.len()));
        });
    }

    /// Markers for the points inside the axes.
    fn dots(&self, pts: &[(f64, f64)], size: i32, color: RGBColor) -> Vec<Circle<(f64, f64), i32>> {
        pts.iter()
            .filter(|p| self.contains(**p))
            .map(|p| Circle::new(*p, size, color.filled()))
            .collect()
    }

    /// The parts of the line through `pts` that lie inside the axes.
    fn line(&self, pts: &[(f64, f64)], style: ShapeStyle) -> Vec<PathElement<(f64, f64)>> {
        self.count(pts);
        self.cut(pts)
            .into_iter()
            .map(|run| PathElement::new(run, style))
            .collect()
    }

    fn cut(&self, pts: &[(f64, f64)]) -> Vec<Vec<(f64, f64)>> {
        if let [p] = pts {
            return if self.contains(*p) {
                vec![vec![*p]]
            } else {
                Vec::new()
            };
        }
        let mut runs: Vec<Vec<(f64, f64)>> = Vec::new();
        // True while the last run ends at the start of the next segment.
        let mut open = false;
        for seg in pts.windows(2) {
            let (a, b) = (seg[0], seg[1]);
            let Some((t0, t1)) = self.visible_part(a, b) else {
                open = false;
                continue;
            };
            if !open {
                runs.push(vec![self.point_at(a, b, t0)]);
            }
            if let Some(run) = runs.last_mut() {
                run.push(self.point_at(a, b, t1));
            }
            open = t1 >= 1.0;
        }
        runs
    }

    /// Position on the x axis as drawn: a straight line on a log axis is straight in `ln x`.
    fn ux(&self, x: f64) -> f64 {
        if self.log_x {
            x.ln()
        } else {
            x
        }
    }

    /// Start and end (0 to 1) of the part of segment `a`-`b` inside the axes (Liang-Barsky).
    fn visible_part(&self, a: (f64, f64), b: (f64, f64)) -> Option<(f64, f64)> {
        let (ax, bx) = (self.ux(a.0), self.ux(b.0));
        let (mut t0, mut t1) = (0.0f64, 1.0f64);
        for (from, to, lo, hi) in [
            (ax, bx, self.ux(self.x.0), self.ux(self.x.1)),
            (a.1, b.1, self.y.0, self.y.1),
        ] {
            let d = to - from;
            if d == 0.0 {
                if from < lo || from > hi {
                    return None;
                }
                continue;
            }
            let (enter, leave) = if d > 0.0 { (lo, hi) } else { (hi, lo) };
            t0 = t0.max((enter - from) / d);
            t1 = t1.min((leave - from) / d);
        }
        (t0 < t1).then_some((t0, t1))
    }

    fn point_at(&self, a: (f64, f64), b: (f64, f64), t: f64) -> (f64, f64) {
        if t <= 0.0 {
            return a;
        }
        if t >= 1.0 {
            return b;
        }
        let u = self.ux(a.0) + t * (self.ux(b.0) - self.ux(a.0));
        let x = if self.log_x { u.exp() } else { u };
        let y = a.1 + t * (b.1 - a.1);
        // Rounding must not put a cut end outside again.
        (x.clamp(self.x.0, self.x.1), y.clamp(self.y.0, self.y.1))
    }
}

fn style_line(color: RGBColor, stroke_width: u32) -> ShapeStyle {
    color.stroke_width(stroke_width)
}

fn draw_vline_log(
    chart: &mut ChartContext<
        '_,
        SVGBackend<'_>,
        Cartesian2d<
            plotters::coord::combinators::LogCoord<f64>,
            plotters::coord::types::RangedCoordf64,
        >,
    >,
    x: f64,
    y_range: (f64, f64),
    color: RGBColor,
) -> Result<()> {
    let x_range = chart.x_range();
    if x >= x_range.start && x <= x_range.end {
        chart
            .draw_series(LineSeries::new(
                vec![(x, y_range.0), (x, y_range.1)],
                color.stroke_width(1),
            ))
            .map_err(err)?;
    }
    Ok(())
}

fn draw_hline_lin(
    chart: &mut ChartContext<
        '_,
        SVGBackend<'_>,
        Cartesian2d<plotters::coord::types::RangedCoordf64, plotters::coord::types::RangedCoordf64>,
    >,
    y: f64,
    x_range: (f64, f64),
    color: RGBColor,
    label: Option<&str>,
) -> Result<()> {
    let y_range = chart.y_range();
    if y < y_range.start || y > y_range.end {
        return Ok(());
    }
    let series = chart
        .draw_series(LineSeries::new(
            vec![(x_range.0, y), (x_range.1, y)],
            color.stroke_width(1),
        ))
        .map_err(err)?;
    if let Some(lab) = label {
        series.label(lab).legend(move |(lx, ly)| {
            PathElement::new(vec![(lx, ly), (lx + 16, ly)], color.stroke_width(2))
        });
    }
    Ok(())
}

fn draw_hline_log(
    chart: &mut ChartContext<
        '_,
        SVGBackend<'_>,
        Cartesian2d<
            plotters::coord::combinators::LogCoord<f64>,
            plotters::coord::types::RangedCoordf64,
        >,
    >,
    y: f64,
    x_range: (f64, f64),
    color: RGBColor,
    label: Option<&str>,
) -> Result<()> {
    let y_range = chart.y_range();
    if y < y_range.start || y > y_range.end {
        return Ok(());
    }
    let series = chart
        .draw_series(LineSeries::new(
            vec![(x_range.0, y), (x_range.1, y)],
            color.stroke_width(1),
        ))
        .map_err(err)?;
    if let Some(lab) = label {
        series.label(lab).legend(move |(lx, ly)| {
            PathElement::new(vec![(lx, ly), (lx + 16, ly)], color.stroke_width(2))
        });
    }
    Ok(())
}

fn reference_floor_db(result: &Value) -> Option<f64> {
    let m = result.get("metrics")?;
    let fl = m.get("reference_floor")?;
    let klass = m.get("device_class").and_then(Value::as_str).unwrap_or("A");
    let bucket = if klass == "A" || klass == "C" {
        "chain"
    } else {
        "decoder_alone"
    };
    fl.get(bucket)?.get("thdn_db")?.as_f64()
}

/// Frequency response (log x, 20 Hz to top tone, -3..1 dB).
pub fn plot_fr(data: &Value) -> Result<String> {
    let f = f64_vec(data, "f")?;
    let m = f64_vec(data, "mag_db")?;
    let pts = pairs(&f, &m, true);
    if pts.is_empty() {
        return Err(err("fr has no finite points"));
    }
    let (x0, x1) = x_bounds(&pts, Some(20.0), None, (20.0, 20_000.0));
    let (y0, y1) = (-3.0, 1.0);
    with_svg(|area| {
        let mut chart = ChartBuilder::on(area)
            .caption("Frequency response", ("sans-serif", 15).into_font())
            .margin(12)
            .x_label_area_size(34)
            .y_label_area_size(52)
            .build_cartesian_2d((x0..x1).log_scale(), y0..y1)
            .map_err(err)?;
        let frame = Frame::of(&chart, true);
        chart
            .configure_mesh()
            .light_line_style(GRID_COLOR)
            .x_desc("Frequency (Hz)")
            .y_desc("Level re 1 kHz (dB)")
            .x_label_formatter(&fmt_hz)
            .draw()
            .map_err(err)?;
        draw_vline_log(&mut chart, 20_000.0, (y0, y1), REF_LINE)?;
        chart
            .draw_series(frame.line(&pts, style_line(PALETTE[0], 2)))
            .map_err(err)?;
        chart
            .draw_series(frame.dots(&pts, 2, PALETTE[0]))
            .map_err(err)?;
        Ok(())
    })
}

/// Noise floor (log x, dBFS/Hz, optional 24-bit dither reference line).
pub fn plot_noise(data: &Value) -> Result<String> {
    let f = f64_vec(data, "f")?;
    let y = f64_vec(data, "dbfs_hz")?;
    let pts = pairs(&f, &y, true);
    if pts.is_empty() {
        return Err(err("noise has no finite points"));
    }
    let (x0, x1) = x_bounds(&pts, Some(20.0), None, (20.0, 20_000.0));
    let (y0, y1) = (-190.0, -90.0);
    let ref24 = data.get("ref_24bit_tpdf").and_then(Value::as_f64);
    with_svg(|area| {
        let mut chart = ChartBuilder::on(area)
            .caption("Noise floor", ("sans-serif", 15).into_font())
            .margin(12)
            .x_label_area_size(34)
            .y_label_area_size(56)
            .build_cartesian_2d((x0..x1).log_scale(), y0..y1)
            .map_err(err)?;
        let frame = Frame::of(&chart, true);
        chart
            .configure_mesh()
            .light_line_style(GRID_COLOR)
            .x_desc("Frequency (Hz)")
            .y_desc("Noise (dBFS per Hz)")
            .x_label_formatter(&fmt_hz)
            .draw()
            .map_err(err)?;
        draw_vline_log(&mut chart, 20_000.0, (y0, y1), REF_LINE)?;
        if let Some(r) = ref24 {
            draw_hline_log(
                &mut chart,
                r,
                (x0, x1),
                REF_LINE,
                Some("24-bit dither (PCM reference)"),
            )?;
        }
        chart
            .draw_series(frame.line(&pts, style_line(PALETTE[0], 1)))
            .map_err(err)?
            .label("noise floor")
            .legend(|(lx, ly)| {
                PathElement::new(vec![(lx, ly), (lx + 16, ly)], style_line(PALETTE[0], 2))
            });
        chart
            .configure_series_labels()
            .position(SeriesLabelPosition::UpperLeft)
            .background_style(WHITE.mix(0.85))
            .border_style(GRID_COLOR)
            .draw()
            .map_err(err)?;
        Ok(())
    })
}

/// Wideband ultrasonic noise floor (1 kHz and above, -190..-40 dBFS/Hz).
pub fn plot_noise_wide(data: &Value) -> Result<String> {
    let f = f64_vec(data, "f")?;
    let y = f64_vec(data, "dbfs_hz")?;
    let pts = pairs(&f, &y, true);
    if pts.is_empty() {
        return Err(err("noise_wide has no finite points"));
    }
    let rate = data
        .get("decode_rate")
        .and_then(Value::as_f64)
        .unwrap_or(705_600.0);
    let title = format!("Ultrasonic noise ({:.0} kHz decode)", rate / 1000.0);
    let (x0, x1) = x_bounds(&pts, Some(1000.0), None, (1000.0, rate / 2.0));
    with_svg(|area| {
        let mut chart = ChartBuilder::on(area)
            .caption(title, ("sans-serif", 15).into_font())
            .margin(12)
            .x_label_area_size(34)
            .y_label_area_size(56)
            .build_cartesian_2d((x0..x1).log_scale(), -190.0f64..-40.0f64)
            .map_err(err)?;
        let frame = Frame::of(&chart, true);
        chart
            .configure_mesh()
            .light_line_style(GRID_COLOR)
            .x_desc("Frequency (Hz)")
            .y_desc("dBFS per Hz")
            .x_label_formatter(&fmt_hz)
            .draw()
            .map_err(err)?;
        chart
            .draw_series(frame.line(&pts, style_line(PALETTE[0], 1)))
            .map_err(err)?;
        Ok(())
    })
}

/// THD+N against input level (1 kHz staircase), with optional reference floor line.
pub fn plot_levels(data: &Value, floor_db: Option<f64>) -> Result<String> {
    let x = f64_vec(data, "level")?;
    let y = f64_vec(data, "thdn_db")?;
    let pts = pairs(&x, &y, false);
    if pts.is_empty() {
        return Err(err("levels has no finite points"));
    }
    with_svg(|area| {
        let mut chart = ChartBuilder::on(area)
            .caption("THD+N against level, 1 kHz", ("sans-serif", 15).into_font())
            .margin(12)
            .x_label_area_size(34)
            .y_label_area_size(56)
            .build_cartesian_2d(-130.0f64..0.0f64, -170.0f64..0.0f64)
            .map_err(err)?;
        let frame = Frame::of(&chart, false);
        chart
            .configure_mesh()
            .light_line_style(GRID_COLOR)
            .x_desc("Input level (dBFS; 0 dB SACD is -6.02 dBFS)")
            .y_desc("THD+N (dB re signal)")
            .draw()
            .map_err(err)?;
        if let Some(fl) = floor_db {
            draw_hline_lin(
                &mut chart,
                fl,
                (-130.0, 0.0),
                FLOOR_LINE,
                Some("reference floor at 0 dB SACD"),
            )?;
        }
        chart
            .draw_series(frame.line(&pts, style_line(PALETTE[0], 2)))
            .map_err(err)?
            .label("THD+N")
            .legend(|(lx, ly)| {
                PathElement::new(vec![(lx, ly), (lx + 16, ly)], style_line(PALETTE[0], 2))
            });
        chart
            .draw_series(frame.dots(&pts, 2, PALETTE[0]))
            .map_err(err)?;
        if floor_db.is_some() {
            chart
                .configure_series_labels()
                .background_style(WHITE.mix(0.85))
                .border_style(GRID_COLOR)
                .draw()
                .map_err(err)?;
        }
        Ok(())
    })
}

/// Linearity error against input level (from the `levels` plot object).
pub fn plot_linearity(data: &Value) -> Result<String> {
    let x = f64_vec(data, "level")?;
    let y = f64_vec(data, "error_db")?;
    let pts = pairs(&x, &y, false);
    if pts.is_empty() {
        return Err(err("linearity has no finite points"));
    }
    with_svg(|area| {
        let mut chart = ChartBuilder::on(area)
            .caption("Linearity, 1 kHz", ("sans-serif", 15).into_font())
            .margin(12)
            .x_label_area_size(34)
            .y_label_area_size(52)
            .build_cartesian_2d(-130.0f64..0.0f64, -3.0f64..3.0f64)
            .map_err(err)?;
        let frame = Frame::of(&chart, false);
        chart
            .configure_mesh()
            .light_line_style(GRID_COLOR)
            .x_desc("Input level (dBFS)")
            .y_desc("Level error (dB)")
            .draw()
            .map_err(err)?;
        chart
            .draw_series(frame.line(&pts, style_line(PALETTE[0], 2)))
            .map_err(err)?;
        chart
            .draw_series(frame.dots(&pts, 2, PALETTE[0]))
            .map_err(err)?;
        Ok(())
    })
}

/// THD+N against frequency (20 Hz to 20 kHz, log x), with optional reference floor line.
pub fn plot_thdn_freq(data: &Value, floor_db: Option<f64>) -> Result<String> {
    let f = f64_vec(data, "f")?;
    let y = f64_vec(data, "thdn_db")?;
    let pts = pairs(&f, &y, true);
    if pts.is_empty() {
        return Err(err("thdn_freq has no finite points"));
    }
    with_svg(|area| {
        let mut chart = ChartBuilder::on(area)
            .caption(
                "THD+N against frequency, 0 dB SACD",
                ("sans-serif", 15).into_font(),
            )
            .margin(12)
            .x_label_area_size(34)
            .y_label_area_size(56)
            .build_cartesian_2d((20.0f64..20_000.0f64).log_scale(), -170.0f64..-60.0f64)
            .map_err(err)?;
        let frame = Frame::of(&chart, true);
        chart
            .configure_mesh()
            .light_line_style(GRID_COLOR)
            .x_desc("Frequency (Hz)")
            .y_desc("THD+N (dB re signal)")
            .x_label_formatter(&fmt_hz)
            .draw()
            .map_err(err)?;
        if let Some(fl) = floor_db {
            draw_hline_log(
                &mut chart,
                fl,
                (20.0, 20_000.0),
                FLOOR_LINE,
                Some("reference floor at 1 kHz"),
            )?;
        }
        chart
            .draw_series(frame.line(&pts, style_line(PALETTE[0], 2)))
            .map_err(err)?
            .label("THD+N")
            .legend(|(lx, ly)| {
                PathElement::new(vec![(lx, ly), (lx + 16, ly)], style_line(PALETTE[0], 2))
            });
        chart
            .draw_series(frame.dots(&pts, 2, PALETTE[0]))
            .map_err(err)?;
        if floor_db.is_some() {
            chart
                .configure_series_labels()
                .background_style(WHITE.mix(0.85))
                .border_style(GRID_COLOR)
                .draw()
                .map_err(err)?;
        }
        Ok(())
    })
}

/// Spectrum plot in kHz (used by `spectrum_1k`, `multitone`, `imd_smpte`, `imd_ccif`, `tone_15k`, `jtest`).
pub fn plot_spectrum(
    data: &Value,
    title: &str,
    fmin: f64,
    fmax: Option<f64>,
    ylim: (f64, f64),
    tones: Option<(&[f64], &[f64])>,
) -> Result<String> {
    let f_khz: Vec<f64> = f64_vec(data, "f")?
        .into_iter()
        .map(|v| v / 1000.0)
        .collect();
    let db = f64_vec(data, "db")?;
    let pts = pairs(&f_khz, &db, false);
    if pts.is_empty() {
        return Err(err(format!("spectrum `{title}` has no finite points")));
    }
    let (x0, x1) = x_bounds(
        &pts,
        Some(fmin / 1000.0),
        fmax.map(|v| v / 1000.0),
        (0.0, 20.0),
    );
    with_svg(|area| {
        let mut chart = ChartBuilder::on(area)
            .caption(title, ("sans-serif", 15).into_font())
            .margin(12)
            .x_label_area_size(34)
            .y_label_area_size(56)
            .build_cartesian_2d(x0..x1, ylim.0..ylim.1)
            .map_err(err)?;
        let frame = Frame::of(&chart, false);
        chart
            .configure_mesh()
            .light_line_style(GRID_COLOR)
            .x_desc("Frequency (kHz)")
            .y_desc("Level (dBFS, tone peak; noise per bin)")
            .draw()
            .map_err(err)?;
        chart
            .draw_series(frame.line(&pts, style_line(PALETTE[0], 1)))
            .map_err(err)?;
        if let Some((tf, td)) = tones {
            let t_pts: Vec<(f64, f64)> = tf
                .iter()
                .zip(td.iter())
                .map(|(f, d)| (*f / 1000.0, *d))
                .filter(|(f, d)| f.is_finite() && d.is_finite())
                .collect();
            chart
                .draw_series(frame.dots(&t_pts, 2, PALETTE[3]))
                .map_err(err)?;
        }
        Ok(())
    })
}

/// Impulse response (`step = false`) or step response (`step = true`).
pub fn plot_impulse(data: &Value, step: bool) -> Result<String> {
    let key = if step { "s" } else { "h" };
    let mut vals = f64_vec(data, key)?;
    if vals.is_empty() {
        return Err(err(format!("{key} has no points")));
    }
    let fs = data.get("fs").and_then(Value::as_f64).unwrap_or(352_800.0);
    let center = data.get("center").and_then(Value::as_f64).unwrap_or(0.0);
    if !step {
        let peak = vals.iter().map(|v| v.abs()).fold(0.0f64, f64::max);
        if peak > 0.0 {
            for v in &mut vals {
                *v /= peak;
            }
        }
    }
    let (x0, x1) = if step { (-0.2, 2.0) } else { (-0.5, 0.5) };
    let pts: Vec<(f64, f64)> = vals
        .iter()
        .enumerate()
        .map(|(i, v)| ((i as f64 - center) / fs * 1000.0, *v))
        .filter(|(t, v)| t.is_finite() && v.is_finite() && *t >= x0 && *t <= x1)
        .collect();
    if pts.is_empty() {
        return Err(err("impulse/step has no points in display window"));
    }
    let (y0, y1) = y_bounds(&pts, None, None, 0.05);
    let title = if step {
        "Step response (output samples)"
    } else {
        "Impulse response (output samples)"
    };
    let ylab = if step {
        "Amplitude (re final)"
    } else {
        "Amplitude (re peak)"
    };
    with_svg(|area| {
        let mut chart = ChartBuilder::on(area)
            .caption(title, ("sans-serif", 15).into_font())
            .margin(12)
            .x_label_area_size(34)
            .y_label_area_size(52)
            .build_cartesian_2d(x0..x1, y0..y1)
            .map_err(err)?;
        chart
            .configure_mesh()
            .light_line_style(GRID_COLOR)
            .x_desc("Time (ms)")
            .y_desc(ylab)
            .draw()
            .map_err(err)?;
        chart
            .draw_series(LineSeries::new(
                pts.iter().copied(),
                style_line(PALETTE[0], 1),
            ))
            .map_err(err)?;
        if !step && pts.len() < 700 {
            chart
                .draw_series(pts.iter().map(|p| Circle::new(*p, 2, PALETTE[0].filled())))
                .map_err(err)?;
        }
        Ok(())
    })
}

/// Filter magnitude derived from the impulse response (log x, -140..6 dB).
pub fn plot_filter(data: &Value) -> Result<String> {
    let f = f64_vec(data, "f")?;
    let y = f64_vec(data, "mag_db")?;
    let pts = pairs(&f, &y, true);
    if pts.is_empty() {
        return Err(err("filter has no finite points"));
    }
    let (x0, x1) = x_bounds(&pts, Some(100.0), None, (100.0, 176_400.0));
    with_svg(|area| {
        let mut chart = ChartBuilder::on(area)
            .caption(
                "Filter magnitude from the impulse response",
                ("sans-serif", 15).into_font(),
            )
            .margin(12)
            .x_label_area_size(34)
            .y_label_area_size(52)
            .build_cartesian_2d((x0..x1).log_scale(), -140.0f64..6.0f64)
            .map_err(err)?;
        let frame = Frame::of(&chart, true);
        chart
            .configure_mesh()
            .light_line_style(GRID_COLOR)
            .x_desc("Frequency (Hz)")
            .y_desc("Magnitude (dB)")
            .x_label_formatter(&fmt_hz)
            .draw()
            .map_err(err)?;
        draw_vline_log(&mut chart, 20_000.0, (-140.0, 6.0), REF_LINE)?;
        chart
            .draw_series(frame.line(&pts, style_line(PALETTE[0], 2)))
            .map_err(err)?;
        Ok(())
    })
}

/// Group delay in microseconds (20 Hz to 20 kHz, log x).
pub fn plot_group_delay(data: &Value) -> Result<String> {
    let f = f64_vec(data, "f")?;
    let y = f64_vec(data, "gd_us")?;
    let pts = pairs(&f, &y, true);
    if pts.is_empty() {
        return Err(err("group_delay has no finite points"));
    }
    let (y0, y1) = y_bounds(&pts, None, None, 1.0);
    with_svg(|area| {
        let mut chart = ChartBuilder::on(area)
            .caption("Group delay", ("sans-serif", 15).into_font())
            .margin(12)
            .x_label_area_size(34)
            .y_label_area_size(56)
            .build_cartesian_2d((20.0f64..20_000.0f64).log_scale(), y0..y1)
            .map_err(err)?;
        let frame = Frame::of(&chart, true);
        chart
            .configure_mesh()
            .light_line_style(GRID_COLOR)
            .x_desc("Frequency (Hz)")
            .y_desc("Group delay (us, latency removed)")
            .x_label_formatter(&fmt_hz)
            .draw()
            .map_err(err)?;
        chart
            .draw_series(frame.line(&pts, style_line(PALETTE[0], 2)))
            .map_err(err)?;
        Ok(())
    })
}

/// 28-bit window modulation density across the stability hold.
pub fn plot_density(data: &Value) -> Result<String> {
    let t = f64_vec(data, "t")?;
    let lo = f64_vec(data, "min")?;
    let hi = f64_vec(data, "max")?;
    let mean = f64_vec(data, "mean")?;
    let mean_pts = pairs(&t, &mean, false);
    if mean_pts.is_empty() {
        return Err(err("density has no finite points"));
    }
    let (x0, x1) = x_bounds(&mean_pts, None, None, (0.0, 1.0));
    let mut poly: Vec<(f64, f64)> = pairs(&t, &hi, false);
    let mut lower = pairs(&t, &lo, false);
    lower.reverse();
    poly.extend(lower);
    with_svg(|area| {
        let mut chart = ChartBuilder::on(area)
            .caption(
                "Modulation in a 28-bit window at the peak level",
                ("sans-serif", 15).into_font(),
            )
            .margin(12)
            .x_label_area_size(34)
            .y_label_area_size(56)
            .build_cartesian_2d(x0..x1, -110.0f64..110.0f64)
            .map_err(err)?;
        let frame = Frame::of(&chart, false);
        chart
            .configure_mesh()
            .light_line_style(GRID_COLOR)
            .x_desc("Time (s)")
            .y_desc("28-bit window modulation (%)")
            .draw()
            .map_err(err)?;
        if !poly.is_empty() {
            chart
                .draw_series(std::iter::once(Polygon::new(
                    poly,
                    PALETTE[0].mix(0.28).filled(),
                )))
                .map_err(err)?
                .label("min to max")
                .legend(|(lx, ly)| {
                    Rectangle::new(
                        [(lx, ly - 5), (lx + 16, ly + 5)],
                        PALETTE[0].mix(0.35).filled(),
                    )
                });
        }
        draw_hline_lin(
            &mut chart,
            71.43,
            (x0, x1),
            PALETTE[3],
            Some("71.43% (peak level)"),
        )?;
        draw_hline_lin(&mut chart, -71.43, (x0, x1), PALETTE[3], None)?;
        chart
            .draw_series(frame.line(&mean_pts, style_line(PALETTE[0], 2)))
            .map_err(err)?
            .label("mean")
            .legend(|(lx, ly)| {
                PathElement::new(vec![(lx, ly), (lx + 16, ly)], style_line(PALETTE[0], 2))
            });
        chart
            .configure_series_labels()
            .position(SeriesLabelPosition::LowerRight)
            .background_style(WHITE.mix(0.85))
            .border_style(GRID_COLOR)
            .draw()
            .map_err(err)?;
        Ok(())
    })
}

/// Two-panel IMD sweep: CCIF against centre frequency and SMPTE against level.
pub fn plot_imd_sweep(data: &Value) -> Result<String> {
    let cc: Vec<f64> = f64_vec(data, "ccif_centre")?
        .into_iter()
        .map(|v| v / 1000.0)
        .collect();
    let cd = f64_vec(data, "ccif_db")?;
    let sl = f64_vec(data, "smpte_level")?;
    let sd = f64_vec(data, "smpte_db")?;
    let cpts = pairs(&cc, &cd, false);
    let spts = pairs(&sl, &sd, false);
    if cpts.is_empty() && spts.is_empty() {
        return Err(err("imd_sweep has no finite points"));
    }
    let (cx0, cx1) = x_bounds(&cpts, None, None, (9.0, 20.0));
    let (sx0, sx1) = x_bounds(&spts, None, None, (-60.0, 0.0));
    with_svg(|area| {
        let (left, right) = area.split_horizontally(PLOT_WIDTH / 2);
        let mut c1 = ChartBuilder::on(&left)
            .caption("CCIF IMD against frequency", ("sans-serif", 14).into_font())
            .margin(10)
            .x_label_area_size(34)
            .y_label_area_size(52)
            .build_cartesian_2d(cx0..cx1, -170.0f64..-60.0f64)
            .map_err(err)?;
        let frame1 = Frame::of(&c1, false);
        c1.configure_mesh()
            .light_line_style(GRID_COLOR)
            .x_desc("Centre of 1 kHz pair (kHz)")
            .y_desc("CCIF IMD (dB)")
            .draw()
            .map_err(err)?;
        if !cpts.is_empty() {
            c1.draw_series(frame1.line(&cpts, style_line(PALETTE[0], 2)))
                .map_err(err)?;
            c1.draw_series(frame1.dots(&cpts, 2, PALETTE[0]))
                .map_err(err)?;
        }
        let mut c2 = ChartBuilder::on(&right)
            .caption("SMPTE IMD against level", ("sans-serif", 14).into_font())
            .margin(10)
            .x_label_area_size(34)
            .y_label_area_size(52)
            .build_cartesian_2d(sx0..sx1, -170.0f64..-60.0f64)
            .map_err(err)?;
        let frame2 = Frame::of(&c2, false);
        c2.configure_mesh()
            .light_line_style(GRID_COLOR)
            .x_desc("Level (dB SACD)")
            .y_desc("SMPTE IMD (dB)")
            .draw()
            .map_err(err)?;
        if !spts.is_empty() {
            c2.draw_series(frame2.line(&spts, style_line(PALETTE[0], 2)))
                .map_err(err)?;
            c2.draw_series(frame2.dots(&spts, 2, PALETTE[0]))
                .map_err(err)?;
        }
        Ok(())
    })
}

/// Alias images or image rejection of out-of-band tones.
pub fn plot_alias(data: &Value, title: &str) -> Result<String> {
    let tone_khz: Vec<f64> = f64_vec(data, "tone")?
        .into_iter()
        .map(|v| v / 1000.0)
        .collect();
    let img = f64_vec(data, "image_db")?;
    let pts = pairs(&tone_khz, &img, false);
    if pts.is_empty() {
        return Err(err("alias has no finite points"));
    }
    let (x0, x1) = x_bounds(&pts, None, None, (20.0, 100.0));
    with_svg(|area| {
        let mut chart = ChartBuilder::on(area)
            .caption(title, ("sans-serif", 15).into_font())
            .margin(12)
            .x_label_area_size(34)
            .y_label_area_size(56)
            .build_cartesian_2d(x0..x1, -170.0f64..-40.0f64)
            .map_err(err)?;
        let frame = Frame::of(&chart, false);
        chart
            .configure_mesh()
            .light_line_style(GRID_COLOR)
            .x_desc("Input tone (kHz), above output Nyquist")
            .y_desc("Strongest image (dB re tone)")
            .draw()
            .map_err(err)?;
        chart
            .draw_series(frame.line(&pts, style_line(PALETTE[0], 2)))
            .map_err(err)?;
        chart
            .draw_series(frame.dots(&pts, 3, PALETTE[0]))
            .map_err(err)?;
        Ok(())
    })
}

/// Overload recovery residual after a 50 ms burst.
pub fn plot_overload(data: &Value) -> Result<String> {
    let t = f64_vec(data, "t_ms")?;
    let r = f64_vec(data, "rms_db")?;
    let pts = pairs(&t, &r, false);
    if pts.is_empty() {
        return Err(err("overload has no finite points"));
    }
    let base = data.get("base_db").and_then(Value::as_f64);
    // The level before the burst is part of the picture, so the axis covers it too.
    let mut shown = pts.clone();
    shown.extend(base.filter(|b| b.is_finite()).map(|b| (0.0, b)));
    let (y0, y1) = y_bounds(&shown, None, None, 5.0);
    with_svg(|area| {
        let mut chart = ChartBuilder::on(area)
            .caption(
                "Overload recovery (line: level before burst)",
                ("sans-serif", 15).into_font(),
            )
            .margin(12)
            .x_label_area_size(34)
            .y_label_area_size(56)
            .build_cartesian_2d(-100.0f64..300.0f64, y0..y1)
            .map_err(err)?;
        let frame = Frame::of(&chart, false);
        chart
            .configure_mesh()
            .light_line_style(GRID_COLOR)
            .x_desc("Time after the burst ends (ms)")
            .y_desc("Residual, 5 ms rms (dBFS)")
            .draw()
            .map_err(err)?;
        if let Some(b) = base {
            draw_hline_lin(
                &mut chart,
                b,
                (-100.0, 300.0),
                REF_LINE,
                Some("before burst"),
            )?;
        }
        chart
            .draw_series(frame.line(&pts, style_line(PALETTE[0], 1)))
            .map_err(err)?;
        Ok(())
    })
}

fn rate_sort_key(label: &str) -> u64 {
    label
        .strip_prefix("DSD")
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0)
}

/// Rate table plot: SINAD and dynamic range (A-weighted) across DSD rates (`metrics.rates`).
pub fn plot_rate_table(rates: &Value) -> Result<String> {
    let obj = rates
        .as_object()
        .ok_or_else(|| err("rates must be an object"))?;
    let keys: Vec<String> =
        crate::levels::in_order(obj.keys().cloned().collect(), |k| rate_sort_key(k) as f64);
    if keys.is_empty() {
        return Err(err("rates table is empty"));
    }
    let mut sinad_pts = Vec::new();
    let mut dr_pts = Vec::new();
    let mut vals = Vec::new();
    for (i, k) in keys.iter().enumerate() {
        let row = &obj[k];
        if let Some(s) = row
            .get("sinad_db")
            .and_then(Value::as_f64)
            .filter(|v| v.is_finite())
        {
            sinad_pts.push((i as f64, s));
            vals.push(s);
        }
        if let Some(d) = row
            .get("dr_a_db")
            .and_then(Value::as_f64)
            .filter(|v| v.is_finite())
        {
            dr_pts.push((i as f64, d));
            vals.push(d);
        }
    }
    if vals.is_empty() {
        return Err(err("rates table has no numeric sinad_db or dr_a_db values"));
    }
    let y0 = (vals.iter().copied().fold(f64::INFINITY, f64::min) - 10.0).min(0.0);
    let y1 = vals.iter().copied().fold(f64::NEG_INFINITY, f64::max) + 10.0;
    let max_x = keys.len().saturating_sub(1).max(1) as f64;
    let labels = keys.clone();
    with_svg(|area| {
        let mut chart = ChartBuilder::on(area)
            .caption(
                "Rate table: SINAD and DR (A-weighted)",
                ("sans-serif", 15).into_font(),
            )
            .margin(12)
            .x_label_area_size(34)
            .y_label_area_size(56)
            .build_cartesian_2d(-0.3f64..(max_x + 0.3), y0..y1)
            .map_err(err)?;
        chart
            .configure_mesh()
            .light_line_style(GRID_COLOR)
            .x_labels(labels.len().min(8))
            .x_desc("DSD rate")
            .y_desc("dB (higher is better)")
            .x_label_formatter(&|v| {
                let idx = v.round();
                if (v - idx).abs() < 0.05 && idx >= 0.0 && (idx as usize) < labels.len() {
                    labels[idx as usize].clone()
                } else {
                    String::new()
                }
            })
            .draw()
            .map_err(err)?;
        if !sinad_pts.is_empty() {
            chart
                .draw_series(LineSeries::new(
                    sinad_pts.iter().copied(),
                    style_line(PALETTE[0], 2),
                ))
                .map_err(err)?
                .label("SINAD (1 kHz)")
                .legend(|(lx, ly)| {
                    PathElement::new(vec![(lx, ly), (lx + 16, ly)], style_line(PALETTE[0], 2))
                });
            chart
                .draw_series(
                    sinad_pts
                        .iter()
                        .map(|p| Circle::new(*p, 4, PALETTE[0].filled())),
                )
                .map_err(err)?;
        }
        if !dr_pts.is_empty() {
            chart
                .draw_series(LineSeries::new(
                    dr_pts.iter().copied(),
                    style_line(PALETTE[2], 2),
                ))
                .map_err(err)?
                .label("Dynamic range (A)")
                .legend(|(lx, ly)| {
                    PathElement::new(vec![(lx, ly), (lx + 16, ly)], style_line(PALETTE[2], 2))
                });
            chart
                .draw_series(
                    dr_pts
                        .iter()
                        .map(|p| Circle::new(*p, 4, PALETTE[2].filled())),
                )
                .map_err(err)?;
        }
        chart
            .configure_series_labels()
            .position(SeriesLabelPosition::LowerRight)
            .background_style(WHITE.mix(0.85))
            .border_style(GRID_COLOR)
            .draw()
            .map_err(err)?;
        Ok(())
    })
}

/// Render a single plot key from a [`crate::measure::measure_device`] result JSON.
/// Returns `Ok(None)` when the result does not contain data for `key`.
pub fn render_plot(key: &str, result: &Value) -> Result<Option<String>> {
    let plots = result.get("plots");
    let floor_db = reference_floor_db(result);
    let get = |k: &str| plots.and_then(|p| p.get(k));
    let svg = match key {
        "fr" => get("fr").map(plot_fr).transpose()?,
        "noise" => get("noise").map(plot_noise).transpose()?,
        "noise_wide" => get("noise_wide").map(plot_noise_wide).transpose()?,
        "levels" => get("levels")
            .map(|d| plot_levels(d, floor_db))
            .transpose()?,
        "linearity" => get("levels").map(plot_linearity).transpose()?,
        "thdn_freq" => get("thdn_freq")
            .map(|d| plot_thdn_freq(d, floor_db))
            .transpose()?,
        "spectrum_1k" => get("spectrum_1k")
            .map(|d| plot_spectrum(d, "1 kHz tone, 0 dB SACD", 0.0, None, (-160.0, 0.0), None))
            .transpose()?,
        "multitone" => get("multitone")
            .map(|d| {
                let tf = f64_vec(d, "tone_f").ok();
                let td = f64_vec(d, "tone_db").ok();
                let tones = tf.as_deref().zip(td.as_deref());
                plot_spectrum(
                    d,
                    "32-tone multitone",
                    0.0,
                    Some(22_050.0),
                    (-150.0, -20.0),
                    tones,
                )
            })
            .transpose()?,
        "imd_smpte" => get("imd_smpte")
            .map(|d| {
                plot_spectrum(
                    d,
                    "SMPTE IMD: 60 Hz + 7 kHz",
                    0.0,
                    None,
                    (-160.0, 0.0),
                    None,
                )
            })
            .transpose()?,
        "imd_ccif" => get("imd_ccif")
            .map(|d| plot_spectrum(d, "CCIF IMD: 19 + 20 kHz", 0.0, None, (-160.0, 0.0), None))
            .transpose()?,
        "tone_15k" => get("tone_15k")
            .map(|d| plot_spectrum(d, "15 kHz tone at -12 dBFS", 0.0, None, (-160.0, 0.0), None))
            .transpose()?,
        "jtest" => get("jtest")
            .map(|d| {
                plot_spectrum(
                    d,
                    "J-Test, 9 to 13 kHz",
                    9_000.0,
                    Some(13_000.0),
                    (-160.0, -40.0),
                    None,
                )
            })
            .transpose()?,
        "impulse" => get("impulse").map(|d| plot_impulse(d, false)).transpose()?,
        "step" => get("step").map(|d| plot_impulse(d, true)).transpose()?,
        "filter" => get("filter").map(plot_filter).transpose()?,
        "group_delay" => get("group_delay").map(plot_group_delay).transpose()?,
        "density" => get("density").map(plot_density).transpose()?,
        "imd_sweep" => get("imd_sweep").map(plot_imd_sweep).transpose()?,
        "alias" => get("alias")
            .map(|d| plot_alias(d, "Alias images of out-of-band tones"))
            .transpose()?,
        "image_rejection" => get("image_rejection")
            .map(|d| plot_alias(d, "Image rejection of out-of-band tones"))
            .transpose()?,
        "overload" => get("overload").map(plot_overload).transpose()?,
        "rate_table" => result
            .get("metrics")
            .and_then(|m| m.get("rates"))
            .map(plot_rate_table)
            .transpose()?,
        _ => return Err(err(format!("unknown plot key `{key}`"))),
    };
    Ok(svg)
}

/// Render every available plot for `result` to `<dir>/<key>.svg`.
pub fn render_all(result: &Value, dir: &Path) -> Result<Vec<PathBuf>> {
    std::fs::create_dir_all(dir)?;
    let mut written = Vec::new();
    for key in PLOT_KEYS {
        if let Some(svg) = render_plot(key, result)? {
            let path = dir.join(format!("{key}.svg"));
            std::fs::write(&path, svg)?;
            written.push(path);
        }
    }
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIN: Frame = Frame {
        x: (0.0, 10.0),
        y: (-170.0, -60.0),
        log_x: false,
    };

    #[test]
    fn a_line_inside_the_axes_is_not_changed() {
        let pts = vec![(0.0, -170.0), (5.0, -90.0), (10.0, -60.0)];
        assert_eq!(LIN.cut(&pts), vec![pts]);
        assert_eq!(LIN.cut(&[(1.0, -90.0)]), vec![vec![(1.0, -90.0)]]);
    }

    #[test]
    fn a_value_above_the_axis_cuts_the_line_on_its_way_there() {
        let pts = [(0.0, -80.0), (2.0, -40.0), (4.0, -80.0)];
        assert_eq!(
            LIN.cut(&pts),
            vec![
                vec![(0.0, -80.0), (1.0, -60.0)],
                vec![(3.0, -60.0), (4.0, -80.0)],
            ]
        );
        assert_eq!(LIN.dots(&pts, 2, PALETTE[0]).len(), 2);
    }

    #[test]
    fn a_line_outside_the_axes_is_left_out() {
        assert!(LIN.cut(&[(0.0, -50.0), (5.0, -40.0)]).is_empty());
        assert!(LIN.cut(&[(1.0, -50.0)]).is_empty());
        // Up to the edge and away again: nothing of it is inside.
        assert!(LIN
            .cut(&[(0.0, -50.0), (1.0, -60.0), (2.0, -50.0)])
            .is_empty());
        // Both ends outside, the middle inside.
        assert_eq!(
            LIN.cut(&[(5.0, -180.0), (5.0, -50.0)]),
            vec![vec![(5.0, -170.0), (5.0, -60.0)]]
        );
    }

    #[test]
    fn a_log_axis_is_cut_where_the_drawn_line_crosses_it() {
        let log = Frame {
            x: (10.0, 1000.0),
            y: (-100.0, 0.0),
            log_x: true,
        };
        let runs = log.cut(&[(1.0, -80.0), (100.0, -40.0)]);
        assert_eq!(runs.len(), 1);
        assert!((runs[0][0].0 - 10.0).abs() < 1e-9 && (runs[0][0].1 + 60.0).abs() < 1e-9);
        assert_eq!(runs[0][1], (100.0, -40.0));
    }

    #[test]
    fn a_missing_value_does_not_move_the_points_after_it() {
        let d = serde_json::json!({"f": [100.0, 1000.0, 10000.0], "y": [null, -110.0, -100.0]});
        let (f, y) = (f64_vec(&d, "f").unwrap(), f64_vec(&d, "y").unwrap());
        assert_eq!(pairs(&f, &y, true), [(1000.0, -110.0), (10000.0, -100.0)]);
    }
}
