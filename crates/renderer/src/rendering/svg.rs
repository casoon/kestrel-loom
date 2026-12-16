//! SVG-Renderer — dasselbe Bild wie der Canvas, als eigenständige SVG-Zeichenkette.
//!
//! Läuft ohne Browser: ein Server oder Worker setzt `render_chart` auf diesen
//! Renderer und bekommt ein Dokument, das sich einbetten, ausliefern oder mit einem
//! Rasterisierer (etwa `resvg`) in PNG wandeln lässt.
//!
//! Die Abbildung folgt `Canvas2DRenderer` bei Pixelverhältnis 1: dieselben Koordinaten,
//! dieselbe Ausrichtung von Linien und Kerzen auf ganze Pixel, dieselben Farben,
//! Breiten und Strichmuster, derselbe Beschnitt. Die Ausgabe ist deterministisch —
//! Zahlen haben höchstens zwei Nachkommastellen, Attribute stehen in fester
//! Reihenfolge —, damit sie sich als Golden-Datei prüfen lässt.
//!
//! Abweichung zum Canvas: SVG kennt die Canvas-Grundlinien nicht überall gleich. Die
//! Grundlinie wird deshalb aus der Schriftgröße gerechnet (siehe `baseline_shift`)
//! statt über `dominant-baseline` — das gibt in Browsern und Rasterisierern dieselbe
//! Lage, trifft die Textmaße der echten Schrift aber nur näherungsweise.

use std::fmt::Write;

use crate::primitives::{Color, LineStyle};
use crate::rendering::{Renderer, TextAlign, TextBaseline};
use crate::utils::pixel;

/// Schrift für alle Beschriftungen — dieselbe Familie wie im Canvas-Renderer.
pub const FONT_FAMILY: &str = "Inter, ui-sans-serif, system-ui, -apple-system, sans-serif";

/// Zeichnet in eine SVG-Zeichenkette. Eine Instanz entspricht einem Bild.
pub struct SvgRenderer {
    width: u32,
    height: u32,
    /// Ausgabegröße in Pixeln; weicht sie von `width` × `height` ab, skaliert der
    /// `viewBox` das ganze Bild – Schrift, Striche und Abstände gleichmäßig.
    out_width: u32,
    out_height: u32,
    font_family: String,
    defs: String,
    body: String,
    clip_count: u32,
    clip_open: u32,
    /// Hintergrund des letzten `clear` — hohle Kerzen füllen ihren Körper damit.
    background: Color,
}

impl SvgRenderer {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            out_width: width,
            out_height: height,
            font_family: FONT_FAMILY.to_string(),
            defs: String::new(),
            body: String::new(),
            clip_count: 0,
            clip_open: 0,
            background: Color::rgba(0, 0, 0, 1.0),
        }
    }

    /// Gibt das Bild in `width` × `height` Pixeln aus; gezeichnet wird weiter in der
    /// Größe aus [`SvgRenderer::new`]. Ein Präsentationsbild zeichnet so in einer
    /// kleineren logischen Fläche und wird als Ganzes vergrößert.
    pub fn with_output_size(mut self, width: u32, height: u32) -> Self {
        self.out_width = width;
        self.out_height = height;
        self
    }

    /// Das fertige Dokument. Ein noch offener Beschnitt wird geschlossen.
    pub fn finish(mut self) -> String {
        while self.clip_open > 0 {
            self.body.push_str("</g>\n");
            self.clip_open -= 1;
        }
        let mut out = String::with_capacity(self.body.len() + self.defs.len() + 256);
        let _ = writeln!(
            out,
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{ow}\" height=\"{oh}\" viewBox=\"0 0 {w} {h}\">",
            ow = self.out_width,
            oh = self.out_height,
            w = self.width,
            h = self.height
        );
        if !self.defs.is_empty() {
            out.push_str("<defs>\n");
            out.push_str(&self.defs);
            out.push_str("</defs>\n");
        }
        out.push_str(&self.body);
        out.push_str("</svg>\n");
        out
    }

    fn push(&mut self, element: &str) {
        self.body.push_str(element);
        self.body.push('\n');
    }

    fn fill_device_rect(&mut self, left: f64, top: f64, width: f64, height: f64, color: Color) {
        self.push(&format!(
            "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"{}/>",
            num(left),
            num(top),
            num(width),
            num(height),
            fill_attrs(color)
        ));
    }

    /// Eine Kerze auf ganzen Pixeln — dieselbe Rechnung wie im Canvas-Renderer.
    #[allow(clippy::too_many_arguments)]
    fn paint_candle(
        &mut self,
        x: f64,
        open_y: f64,
        high_y: f64,
        low_y: f64,
        close_y: f64,
        width: f64,
        bullish_color: Color,
        bearish_color: Color,
        unchanged_color: Color,
        hollow: bool,
    ) {
        let doji = (close_y - open_y).abs() < 0.001;
        let rising = close_y < open_y;
        let color = if doji {
            unchanged_color
        } else if rising {
            bullish_color
        } else {
            bearish_color
        };

        let wick_css = if width >= 5.0 { 1.5 } else { 1.0 };
        let cols = pixel::candle_columns(x, width, wick_css, 1.0);

        let wick_top = high_y.round();
        let wick_bottom = low_y.round().max(wick_top + 1.0);
        self.fill_device_rect(
            cols.wick_left,
            wick_top,
            cols.wick_width,
            wick_bottom - wick_top,
            color,
        );

        if width < 1.5 {
            return;
        }

        let outline = cols.wick_width;
        let body_top = open_y.min(close_y).round();
        let body_bottom = open_y.max(close_y).round();
        if doji || body_bottom - body_top < 1.0 {
            self.fill_device_rect(
                cols.body_left,
                body_top - (outline / 2.0).floor(),
                cols.body_width,
                outline,
                color,
            );
            return;
        }

        let height = body_bottom - body_top;
        self.fill_device_rect(cols.body_left, body_top, cols.body_width, height, color);
        if hollow && rising {
            let inner_w = cols.body_width - 2.0 * outline;
            let inner_h = height - 2.0 * outline;
            if inner_w > 0.0 && inner_h > 0.0 {
                let background = self.background;
                self.fill_device_rect(
                    cols.body_left + outline,
                    body_top + outline,
                    inner_w,
                    inner_h,
                    background,
                );
            }
        }
    }
}

/// Zahl mit höchstens zwei Nachkommastellen, ohne überflüssige Nullen und ohne „-0".
fn num(value: f64) -> String {
    let rounded = (value * 100.0).round() / 100.0;
    if rounded == 0.0 || !rounded.is_finite() {
        return "0".to_string();
    }
    let mut s = format!("{rounded:.2}");
    while s.ends_with('0') {
        s.pop();
    }
    if s.ends_with('.') {
        s.pop();
    }
    s
}

/// Farbwert und, wenn nicht deckend, die Deckkraft — getrennt, weil `rgba()` nicht
/// jeder Rasterisierer liest.
fn paint(color: Color) -> (String, Option<String>) {
    let hex = format!("#{:02x}{:02x}{:02x}", color.r, color.g, color.b);
    let alpha = color.a.clamp(0.0, 1.0);
    if alpha >= 1.0 {
        (hex, None)
    } else {
        (hex, Some(num(f64::from(alpha))))
    }
}

fn fill_attrs(color: Color) -> String {
    let (hex, alpha) = paint(color);
    match alpha {
        Some(a) => format!(" fill=\"{hex}\" fill-opacity=\"{a}\""),
        None => format!(" fill=\"{hex}\""),
    }
}

fn stroke_attrs(color: Color, width: f64) -> String {
    let (hex, alpha) = paint(color);
    match alpha {
        Some(a) => format!(
            " stroke=\"{hex}\" stroke-opacity=\"{a}\" stroke-width=\"{}\"",
            num(width)
        ),
        None => format!(" stroke=\"{hex}\" stroke-width=\"{}\"", num(width)),
    }
}

fn points_attr(points: &[(f64, f64)]) -> String {
    let mut out = String::with_capacity(points.len() * 12);
    for (i, (x, y)) in points.iter().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        out.push_str(&num(*x));
        out.push(',');
        out.push_str(&num(*y));
    }
    out
}

/// Maskiert Text für SVG-Inhalt; Steuerzeichen, die XML nicht kennt, entfallen.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\t' | '\n' | '\r' => out.push(' '),
            c if (c as u32) < 0x20 => {}
            c => out.push(c),
        }
    }
    out
}

/// Verschiebung der Grundlinie gegenüber dem Canvas-Anker, in Schrifthöhen. Canvas
/// verankert `top`/`middle`/`bottom` an der Em-Box; SVG-Text sitzt auf der Grundlinie.
fn baseline_shift(baseline: TextBaseline, size: f32) -> f64 {
    let size = f64::from(size);
    match baseline {
        TextBaseline::Top => size * 0.8,
        TextBaseline::Middle => size * 0.35,
        TextBaseline::Bottom => -size * 0.2,
    }
}

fn anchor(align: TextAlign) -> &'static str {
    match align {
        TextAlign::Left => "start",
        TextAlign::Center => "middle",
        TextAlign::Right => "end",
    }
}

fn dash_attr(style: LineStyle) -> String {
    match style {
        LineStyle::Solid => String::new(),
        LineStyle::Dashed {
            dash_length,
            gap_length,
        } => format!(" stroke-dasharray=\"{dash_length} {gap_length}\""),
        LineStyle::Dotted => " stroke-dasharray=\"2 3\"".to_string(),
    }
}

impl Renderer for SvgRenderer {
    fn begin_frame(&mut self) {
        self.defs.clear();
        self.body.clear();
        self.clip_count = 0;
        self.clip_open = 0;
    }

    fn end_frame(&mut self) {}

    fn draw_soft_candle(
        &mut self,
        x: f64,
        open_y: f64,
        high_y: f64,
        low_y: f64,
        close_y: f64,
        width: f64,
        bullish_color: Color,
        bearish_color: Color,
        unchanged_color: Color,
        hollow: bool,
    ) {
        // Ohne Einrasten auf ganze Pixel: das Bild wird als Ganzes skaliert und soll
        // weich bleiben, nicht gestuft.
        let doji = (close_y - open_y).abs() < 0.001;
        let rising = close_y < open_y;
        let color = if doji {
            unchanged_color
        } else if rising {
            bullish_color
        } else {
            bearish_color
        };
        let wick = (width * 0.14).clamp(1.0, 1.6);
        let mut top = open_y.min(close_y);
        let mut bottom = open_y.max(close_y);
        let min_body = wick * 1.2;
        if bottom - top < min_body {
            let mid = (top + bottom) / 2.0;
            top = mid - min_body / 2.0;
            bottom = mid + min_body / 2.0;
        }
        let wick_line = |svg: &mut Self, from: f64, to: f64| {
            if to - from > 0.05 {
                svg.push(&format!(
                    "<line x1=\"{x}\" y1=\"{}\" x2=\"{x}\" y2=\"{}\"{} stroke-linecap=\"round\"/>",
                    num(from),
                    num(to),
                    stroke_attrs(color, wick),
                    x = num(x),
                ));
            }
        };
        wick_line(self, high_y, top);
        wick_line(self, bottom, low_y);
        if doji || width < 2.0 {
            self.push(&format!(
                "<line x1=\"{}\" y1=\"{y}\" x2=\"{}\" y2=\"{y}\"{} stroke-linecap=\"round\"/>",
                num(x - width / 2.0 + wick / 2.0),
                num(x + width / 2.0 - wick / 2.0),
                stroke_attrs(color, wick),
                y = num((top + bottom) / 2.0),
            ));
            return;
        }
        let height = bottom - top;
        let radius = (width * 0.2).min(2.2).min(height / 2.0);
        if hollow && rising {
            // Getönt statt leer; die Kontur liegt innen, damit die Kerze so breit bleibt
            // wie eine gefüllte.
            let line = (width * 0.13).clamp(1.0, 1.5);
            self.push(&format!(
                "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"{}\"{}{}/>",
                num(x - width / 2.0 + line / 2.0),
                num(top + line / 2.0),
                num(width - line),
                num((height - line).max(0.1)),
                num((radius - line / 2.0).max(0.0)),
                fill_attrs(color.with_alpha(0.16)),
                stroke_attrs(color, line),
            ));
        } else {
            self.push(&format!(
                "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"{}\"{}/>",
                num(x - width / 2.0),
                num(top),
                num(width),
                num(height),
                num(radius),
                fill_attrs(color),
            ));
        }
    }

    fn set_font_family(&mut self, family: Option<&str>) {
        self.font_family = family.unwrap_or(FONT_FAMILY).to_string();
    }

    fn clear(&mut self, color: Color) {
        self.background = color;
        self.push(&format!(
            "<rect x=\"0\" y=\"0\" width=\"{}\" height=\"{}\"{}/>",
            self.width,
            self.height,
            fill_attrs(color)
        ));
    }

    fn draw_line(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, color: Color, width: f32) {
        let (mut x1, mut y1, mut x2, mut y2) = (x1, y1, x2, y2);
        let mut line_width = f64::from(width);
        // Achsenparallele Linien auf ganze Pixel, wie im Canvas-Renderer.
        if y1 == y2 {
            let device_width = pixel::device_line_width(line_width, 1.0);
            y1 = pixel::line_center(y1, 1.0, device_width);
            y2 = y1;
            x1 = pixel::snap(x1, 1.0);
            x2 = pixel::snap(x2, 1.0);
            line_width = device_width;
        } else if x1 == x2 {
            let device_width = pixel::device_line_width(line_width, 1.0);
            x1 = pixel::line_center(x1, 1.0, device_width);
            x2 = x1;
            y1 = pixel::snap(y1, 1.0);
            y2 = pixel::snap(y2, 1.0);
            line_width = device_width;
        }
        self.push(&format!(
            "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\"{}/>",
            num(x1),
            num(y1),
            num(x2),
            num(y2),
            stroke_attrs(color, line_width)
        ));
    }

    fn draw_vertical_line(&mut self, x: f64, top: f64, bottom: f64, color: &Color, width: f64) {
        let device_width = pixel::device_line_width(width, 1.0);
        let x = pixel::line_center(x, 1.0, device_width);
        self.push(&format!(
            "<line x1=\"{x}\" y1=\"{}\" x2=\"{x}\" y2=\"{}\"{}/>",
            num(top),
            num(bottom),
            stroke_attrs(*color, device_width),
            x = num(x)
        ));
    }

    fn draw_horizontal_line(&mut self, y: f64, left: f64, right: f64, color: &Color, width: f64) {
        let device_width = pixel::device_line_width(width, 1.0);
        let y = pixel::line_center(y, 1.0, device_width);
        self.push(&format!(
            "<line x1=\"{}\" y1=\"{y}\" x2=\"{}\" y2=\"{y}\"{}/>",
            num(left),
            num(right),
            stroke_attrs(*color, device_width),
            y = num(y)
        ));
    }

    fn draw_circle(&mut self, x: f64, y: f64, radius: f64, color: Color) {
        self.push(&format!(
            "<circle cx=\"{}\" cy=\"{}\" r=\"{}\"{}/>",
            num(x),
            num(y),
            num(radius),
            fill_attrs(color)
        ));
    }

    fn fill_ellipse(&mut self, cx: f64, cy: f64, rx: f64, ry: f64, color: Color) {
        self.push(&format!(
            "<ellipse cx=\"{}\" cy=\"{}\" rx=\"{}\" ry=\"{}\"{}/>",
            num(cx),
            num(cy),
            num(rx),
            num(ry),
            fill_attrs(color)
        ));
    }

    fn stroke_ellipse(&mut self, cx: f64, cy: f64, rx: f64, ry: f64, color: Color, width: f32) {
        self.push(&format!(
            "<ellipse cx=\"{}\" cy=\"{}\" rx=\"{}\" ry=\"{}\" fill=\"none\"{}/>",
            num(cx),
            num(cy),
            num(rx),
            num(ry),
            stroke_attrs(color, f64::from(width))
        ));
    }

    fn fill_rect(&mut self, x: f64, y: f64, width: f64, height: f64, color: Color) {
        let (left, top) = (pixel::snap(x, 1.0), pixel::snap(y, 1.0));
        let (right, bottom) = (pixel::snap(x + width, 1.0), pixel::snap(y + height, 1.0));
        let w = if width > 0.0 {
            (right - left).max(1.0)
        } else {
            0.0
        };
        let h = if height > 0.0 {
            (bottom - top).max(1.0)
        } else {
            0.0
        };
        self.fill_device_rect(left, top, w, h, color);
    }

    fn stroke_rect(
        &mut self,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        color: Color,
        line_width: f32,
    ) {
        self.push(&format!(
            "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"none\"{}/>",
            num(x),
            num(y),
            num(width),
            num(height),
            stroke_attrs(color, f64::from(line_width))
        ));
    }

    fn draw_text(
        &mut self,
        text: &str,
        x: f64,
        y: f64,
        color: Color,
        size: f32,
        align: TextAlign,
        baseline: TextBaseline,
    ) {
        self.push(&format!(
            "<text x=\"{}\" y=\"{}\" font-family=\"{}\" font-size=\"{}\" text-anchor=\"{}\"{}>{}</text>",
            num(x),
            num(y + baseline_shift(baseline, size)),
            escape(&self.font_family),
            num(f64::from(size)),
            anchor(align),
            fill_attrs(color),
            escape(text)
        ));
    }

    fn draw_text_halo(
        &mut self,
        text: &str,
        x: f64,
        y: f64,
        color: Color,
        halo: Color,
        size: f32,
        align: TextAlign,
        baseline: TextBaseline,
    ) {
        // Ein Element: `paint-order` legt den Saum unter die Füllung.
        self.push(&format!(
            "<text x=\"{}\" y=\"{}\" font-family=\"{}\" font-size=\"{}\" text-anchor=\"{}\"{}{} stroke-linejoin=\"round\" paint-order=\"stroke\">{}</text>",
            num(x),
            num(y + baseline_shift(baseline, size)),
            escape(&self.font_family),
            num(f64::from(size)),
            anchor(align),
            fill_attrs(color),
            stroke_attrs(halo, 3.0),
            escape(text)
        ));
    }

    fn draw_candle(
        &mut self,
        x: f64,
        open_y: f64,
        high_y: f64,
        low_y: f64,
        close_y: f64,
        width: f64,
        bullish_color: Color,
        bearish_color: Color,
        unchanged_color: Color,
    ) {
        self.paint_candle(
            x,
            open_y,
            high_y,
            low_y,
            close_y,
            width,
            bullish_color,
            bearish_color,
            unchanged_color,
            false,
        );
    }

    fn draw_indicator_line(
        &mut self,
        points: &[(f64, f64)],
        color: Color,
        width: f32,
        style: LineStyle,
    ) {
        if points.len() < 2 {
            return;
        }
        self.push(&format!(
            "<polyline fill=\"none\"{}{} points=\"{}\"/>",
            stroke_attrs(color, f64::from(width)),
            dash_attr(style),
            points_attr(points)
        ));
    }

    fn draw_polyline(&mut self, points: &[(f64, f64)], color: Color, width: f64) {
        if points.len() < 2 {
            return;
        }
        self.push(&format!(
            "<polyline fill=\"none\"{} stroke-linejoin=\"round\" stroke-linecap=\"round\" points=\"{}\"/>",
            stroke_attrs(color, width),
            points_attr(points)
        ));
    }

    fn draw_area(
        &mut self,
        points: &[(f64, f64)],
        baseline_y: f64,
        fill: Color,
        stroke: Color,
        width: f64,
    ) {
        if points.len() < 2 {
            return;
        }
        let mut polygon = Vec::with_capacity(points.len() + 2);
        polygon.push((points[0].0, baseline_y));
        polygon.extend_from_slice(points);
        polygon.push((points[points.len() - 1].0, baseline_y));
        self.fill_polygon(&polygon, fill);
        self.draw_polyline(points, stroke, width);
    }

    fn fill_polygon(&mut self, points: &[(f64, f64)], color: Color) {
        if points.is_empty() {
            return;
        }
        self.push(&format!(
            "<polygon{} points=\"{}\"/>",
            fill_attrs(color),
            points_attr(points)
        ));
    }

    fn draw_ohlc(
        &mut self,
        x: f64,
        open_y: f64,
        high_y: f64,
        low_y: f64,
        close_y: f64,
        width: f64,
        bullish_color: Color,
        bearish_color: Color,
        unchanged_color: Color,
    ) {
        let color = if (close_y - open_y).abs() < 0.001 {
            unchanged_color
        } else if close_y < open_y {
            bullish_color
        } else {
            bearish_color
        };
        let arm = width * 0.8 * 0.5;
        self.draw_line(x, high_y, x, low_y, color, 2.0);
        self.draw_line(x - arm, open_y, x, open_y, color, 2.0);
        self.draw_line(x, close_y, x + arm, close_y, color, 2.0);
    }

    fn draw_hollow_candle(
        &mut self,
        x: f64,
        open_y: f64,
        high_y: f64,
        low_y: f64,
        close_y: f64,
        width: f64,
        bullish_color: Color,
        bearish_color: Color,
        unchanged_color: Color,
    ) {
        self.paint_candle(
            x,
            open_y,
            high_y,
            low_y,
            close_y,
            width,
            bullish_color,
            bearish_color,
            unchanged_color,
            true,
        );
    }

    fn set_clip(&mut self, x: f64, y: f64, width: f64, height: f64) {
        let id = self.clip_count;
        self.clip_count += 1;
        let _ = writeln!(
            self.defs,
            "<clipPath id=\"clip{id}\"><rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"/></clipPath>",
            num(x),
            num(y),
            num(width),
            num(height)
        );
        self.push(&format!("<g clip-path=\"url(#clip{id})\">"));
        self.clip_open += 1;
    }

    fn clear_clip(&mut self) {
        if self.clip_open > 0 {
            self.clip_open -= 1;
            self.push("</g>");
        }
    }

    fn begin_opacity(&mut self, alpha: f32) {
        self.push(&format!("<g opacity=\"{}\">", num(f64::from(alpha))));
    }

    fn end_opacity(&mut self) {
        self.push("</g>");
    }

    fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn red() -> Color {
        Color::rgb(255, 0, 0)
    }

    #[test]
    fn numbers_are_short_and_stable() {
        assert_eq!(num(1.0), "1");
        assert_eq!(num(1.5), "1.5");
        assert_eq!(num(1.005_1), "1.01");
        assert_eq!(num(-0.001), "0");
        assert_eq!(num(12.340_000_1), "12.34");
    }

    #[test]
    fn text_is_escaped() {
        let mut r = SvgRenderer::new(100, 50);
        r.draw_text(
            "a<b & \"c\"\u{1}",
            1.0,
            2.0,
            red(),
            11.0,
            TextAlign::Left,
            TextBaseline::Middle,
        );
        let svg = r.finish();
        assert!(svg.contains(">a&lt;b &amp; &quot;c&quot;</text>"), "{svg}");
    }

    #[test]
    fn transparent_colors_use_opacity_attributes() {
        let mut r = SvgRenderer::new(10, 10);
        r.draw_circle(5.0, 5.0, 2.0, Color::rgba(1, 2, 3, 0.5));
        assert!(r.finish().contains("fill=\"#010203\" fill-opacity=\"0.5\""));
    }

    #[test]
    fn clip_groups_are_balanced_even_when_left_open() {
        let mut r = SvgRenderer::new(10, 10);
        r.set_clip(0.0, 0.0, 5.0, 5.0);
        r.draw_circle(1.0, 1.0, 1.0, red());
        let svg = r.finish();
        assert_eq!(svg.matches("<g ").count(), svg.matches("</g>").count());
        assert!(svg.contains("<clipPath id=\"clip0\">"));
    }

    #[test]
    fn dashes_follow_the_line_style() {
        let mut r = SvgRenderer::new(10, 10);
        r.draw_indicator_line(
            &[(0.0, 0.0), (5.0, 5.0)],
            red(),
            1.0,
            LineStyle::Dashed {
                dash_length: 4,
                gap_length: 2,
            },
        );
        assert!(r.finish().contains("stroke-dasharray=\"4 2\""));
    }
}
