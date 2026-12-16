//! Canvas 2D Renderer - WebAssembly bindings for HTML5 Canvas 2D API

use wasm_bindgen::prelude::*;

use web_sys::{CanvasRenderingContext2d, HtmlCanvasElement};

use kestrel_loom::canvas::{BitmapSpace, CssPixels, DevicePixels, MediaSpace, PixelRatio};
use kestrel_loom::primitives::Color;
use kestrel_loom::rendering::{RenderCommand, Renderer, TextAlign, TextBaseline};
use kestrel_loom::utils::pixel;

pub struct Canvas2DRenderer {
    pub ctx: CanvasRenderingContext2d,
    canvas: HtmlCanvasElement,
    width: u32,
    height: u32,
    pixel_ratio: f64,
    bitmap_space: BitmapSpace,
    media_space: MediaSpace,
    /// Hintergrund des letzten `clear` — hohle Kerzen füllen ihren Körper damit.
    background: Color,
    /// Zuletzt gesetzte Schrift; `set_font` je Textaufruf wäre je Frame ein
    /// Dutzend unnötiger Übergänge.
    last_font: String,
    /// Schriftfamilie der Beschriftungen (`set_font_family`).
    font_family: String,
    /// Zuletzt gesetzte Füll- und Strichfarbe. Jeder Wechsel kostet einen Farbtext
    /// und einen Übergang nach JavaScript; gleiche Farben hintereinander (alle Kerzen
    /// einer Richtung, Gitterlinien) sparen beides.
    last_fill: Option<Color>,
    last_stroke: Option<Color>,
}

/// Schrift für alle Beschriftungen. Inter, wo vorhanden; sonst die Systemschrift.
const FONT_FAMILY: &str = "Inter, ui-sans-serif, system-ui, -apple-system, sans-serif";

impl Canvas2DRenderer {
    pub fn pixel_ratio(&self) -> f64 {
        self.pixel_ratio
    }

    pub fn new(canvas: HtmlCanvasElement) -> Result<Self, JsValue> {
        let ctx = canvas
            .get_context("2d")?
            .ok_or_else(|| JsValue::from_str("Failed to get 2D context"))?
            .dyn_into::<CanvasRenderingContext2d>()?;

        let width = canvas.width();
        let height = canvas.height();

        // Get device pixel ratio from window
        let window = web_sys::window().ok_or_else(|| JsValue::from_str("No window"))?;
        let pixel_ratio = window.device_pixel_ratio();

        let pr = PixelRatio::new(pixel_ratio);
        let bitmap_space = BitmapSpace::new(CssPixels(width as f64), CssPixels(height as f64), pr);
        let media_space = MediaSpace::new(CssPixels(width as f64), CssPixels(height as f64), pr);

        Ok(Self {
            ctx,
            canvas,
            width,
            height,
            pixel_ratio,
            bitmap_space,
            media_space,
            background: Color::rgba(0, 0, 0, 1.0),
            last_font: String::new(),
            font_family: FONT_FAMILY.to_string(),
            last_fill: None,
            last_stroke: None,
        })
    }

    pub fn resize(&mut self, width: u32, height: u32) -> Result<(), JsValue> {
        // Apply device pixel ratio with maximum canvas size limit
        let max_canvas_size = 16384;
        let max_pixels = 268435456; // 256MB limit

        // Das Verhältnis bei jedem Größenwechsel neu lesen: zieht man das Fenster auf
        // einen anderen Bildschirm, ändert es sich, und der Chart wäre sonst unscharf.
        if let Some(window) = web_sys::window() {
            self.pixel_ratio = window.device_pixel_ratio();
        }
        let mut pr = self.pixel_ratio;
        let mut physical_width = (width as f64 * pr) as u32;
        let mut physical_height = (height as f64 * pr) as u32;

        // Check if canvas would be too large
        while (physical_width > max_canvas_size
            || physical_height > max_canvas_size
            || (physical_width as u64 * physical_height as u64) > max_pixels)
            && pr > 1.0
        {
            pr = (pr / 2.0).max(1.0);
            physical_width = (width as f64 * pr) as u32;
            physical_height = (height as f64 * pr) as u32;
        }

        self.pixel_ratio = pr;

        // Set physical size (internal canvas buffer)
        self.canvas.set_width(physical_width);
        self.canvas.set_height(physical_height);

        // DON'T set CSS style here - that triggers ResizeObserver loop!
        // The CSS size is already set by the container element

        // Das Setzen der Canvas-Größe setzt den ganzen Zeichenzustand zurück.
        self.forget_style();

        // Reset transform and scale context for pixel ratio
        self.ctx.reset_transform()?;
        self.ctx.scale(pr, pr)?;

        self.width = width;
        self.height = height;

        // Update coordinate spaces
        let pr = PixelRatio::new(self.pixel_ratio);
        self.bitmap_space = BitmapSpace::new(CssPixels(width as f64), CssPixels(height as f64), pr);
        self.media_space = MediaSpace::new(CssPixels(width as f64), CssPixels(height as f64), pr);

        Ok(())
    }

    pub fn execute_command(&mut self, cmd: &RenderCommand) {
        match cmd {
            RenderCommand::Clear { color } => {
                self.clear(*color);
            }
            RenderCommand::Circle {
                x,
                y,
                radius,
                color,
            } => {
                Canvas2DRenderer::draw_circle(self, *x, *y, *radius, *color);
            }
            RenderCommand::Ellipse {
                cx,
                cy,
                rx,
                ry,
                style,
            } => {
                if let Some(fill) = style.fill_color {
                    Canvas2DRenderer::fill_ellipse(self, *cx, *cy, *rx, *ry, fill);
                }
                if let Some(stroke) = style.stroke_color {
                    Canvas2DRenderer::stroke_ellipse(
                        self,
                        *cx,
                        *cy,
                        *rx,
                        *ry,
                        stroke,
                        style.line_width,
                    );
                }
            }
            RenderCommand::Line {
                x1,
                y1,
                x2,
                y2,
                color,
                width,
            } => {
                self.draw_line(*x1, *y1, *x2, *y2, *color, *width);
            }
            RenderCommand::Rect {
                x,
                y,
                width,
                height,
                style,
            } => {
                if let Some(fill_color) = style.fill_color {
                    self.fill_rect(*x, *y, *width, *height, fill_color);
                }
                if let Some(stroke_color) = style.stroke_color {
                    self.stroke_rect(*x, *y, *width, *height, stroke_color, style.line_width);
                }
            }
            RenderCommand::Text {
                text,
                x,
                y,
                color,
                size,
                align,
                baseline,
            } => {
                self.draw_text(text, *x, *y, *color, *size, *align, *baseline);
            }
            RenderCommand::Candle {
                x,
                open_y,
                high_y,
                low_y,
                close_y,
                width,
                color: _,
            } => {
                let is_bullish = close_y < open_y;
                let bullish_color = Color {
                    r: 34,
                    g: 197,
                    b: 94,
                    a: 1.0,
                };
                let bearish_color = Color {
                    r: 239,
                    g: 68,
                    b: 68,
                    a: 1.0,
                };
                let _candle_color = if is_bullish {
                    bullish_color
                } else {
                    bearish_color
                };
                // Use gray for unchanged (we don't have it in RenderCommand yet, so use bearish)
                self.draw_candle(
                    *x,
                    *open_y,
                    *high_y,
                    *low_y,
                    *close_y,
                    *width,
                    bullish_color,
                    bearish_color,
                    bearish_color, // unchanged_color - TODO: add to RenderCommand
                );
            }
            RenderCommand::CandlesBatch {
                candles,
                bullish_color,
                bearish_color,
            } => {
                // Use gray for unchanged (we don't have it in RenderCommand yet, so use bearish)
                self.draw_candles_batch(candles, *bullish_color, *bearish_color, *bearish_color);
            }
            RenderCommand::IndicatorLine {
                points,
                color,
                width,
                style,
            } => {
                self.draw_indicator_line(points, *color, *width, *style);
            }
        }
    }

    fn set_fill_color(&mut self, color: Color) {
        if self.last_fill == Some(color) {
            return;
        }
        let color_str = format!("rgba({}, {}, {}, {})", color.r, color.g, color.b, color.a);
        self.ctx.set_fill_style_str(&color_str);
        self.last_fill = Some(color);
    }

    /// Vergisst, was zuletzt am Kontext gesetzt wurde — nach `restore` und nach einer
    /// Größenänderung stimmt der Zwischenspeicher sonst nicht mehr mit dem Kontext überein.
    fn forget_style(&mut self) {
        self.last_fill = None;
        self.last_stroke = None;
        self.last_font.clear();
    }

    fn apply_font(&mut self, size: f32) {
        let font = format!("{}px {}", size, self.font_family);
        if font != self.last_font {
            self.ctx.set_font(&font);
            self.last_font = font;
        }
    }

    fn set_stroke_color(&mut self, color: Color) {
        if self.last_stroke == Some(color) {
            return;
        }
        let color_str = format!("rgba({}, {}, {}, {})", color.r, color.g, color.b, color.a);
        self.ctx.set_stroke_style_str(&color_str);
        self.last_stroke = Some(color);
    }

    /// Eine waagrechte Linie, deren Kanten auf Gerätepixeln liegen.
    pub fn draw_horizontal_line(
        &mut self,
        y: f64,
        left: f64,
        right: f64,
        color: &Color,
        width: f64,
    ) {
        let pr = self.pixel_ratio;
        let device_width = pixel::device_line_width(width, pr);
        let y = pixel::line_center(y, pr, device_width);

        self.set_stroke_color(*color);
        self.ctx.set_line_width(device_width / pr);
        self.ctx.begin_path();
        self.ctx.move_to(left, y);
        self.ctx.line_to(right, y);
        self.ctx.stroke();
    }

    /// Draw a polyline through a series of points (used for Line chart style)
    pub fn draw_polyline(&mut self, points: &[(f64, f64)], color: Color, width: f64) {
        if points.len() < 2 {
            return;
        }
        self.set_stroke_color(color);
        self.ctx.set_line_width(width);
        self.ctx.set_line_join("round");
        self.ctx.set_line_cap("round");
        self.ctx.begin_path();
        self.ctx.move_to(points[0].0, points[0].1);
        for &(x, y) in &points[1..] {
            self.ctx.line_to(x, y);
        }
        self.ctx.stroke();
    }

    /// Draw a filled area chart: polygon from baseline up to line, plus stroke on top
    pub fn draw_area(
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
        // Filled polygon below the line
        self.set_fill_color(fill);
        self.ctx.begin_path();
        self.ctx.move_to(points[0].0, baseline_y);
        for &(x, y) in points {
            self.ctx.line_to(x, y);
        }
        self.ctx.line_to(points[points.len() - 1].0, baseline_y);
        self.ctx.close_path();
        self.ctx.fill();

        // Stroke the top edge
        self.draw_polyline(points, stroke, width);
    }

    /// Eine senkrechte Linie, deren Kanten auf Gerätepixeln liegen.
    pub fn draw_vertical_line(&mut self, x: f64, top: f64, bottom: f64, color: &Color, width: f64) {
        let pr = self.pixel_ratio;
        let device_width = pixel::device_line_width(width, pr);
        let x = pixel::line_center(x, pr, device_width);

        self.set_stroke_color(*color);
        self.ctx.set_line_width(device_width / pr);
        self.ctx.begin_path();
        self.ctx.move_to(x, top);
        self.ctx.line_to(x, bottom);
        self.ctx.stroke();
    }

    /// Füllt ein Rechteck, das in Gerätepixeln angegeben ist.
    fn fill_device_rect(&mut self, left: f64, top: f64, width: f64, height: f64, color: Color) {
        let pr = self.pixel_ratio;
        self.set_fill_color(color);
        self.ctx
            .fill_rect(left / pr, top / pr, width / pr, height / pr);
    }

    /// Eine Kerze auf ganzen Gerätepixeln.
    ///
    /// Steigend und hohl: Körper in Hintergrundfarbe mit Rand. Sonst gefüllt.
    /// Docht und Körper teilen eine Mitte, Kanten liegen auf Pixelgrenzen.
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
        let pr = self.pixel_ratio;
        let doji = (close_y - open_y).abs() < 0.001;
        let rising = close_y < open_y; // kleineres y = höherer Preis
        let color = if doji {
            unchanged_color
        } else if rising {
            bullish_color
        } else {
            bearish_color
        };

        let wick_css = if width >= 5.0 { 1.5 } else { 1.0 };
        let cols = pixel::candle_columns(x, width, wick_css, pr);

        let wick_top = (high_y * pr).round();
        let wick_bottom = (low_y * pr).round().max(wick_top + 1.0);
        self.fill_device_rect(
            cols.wick_left,
            wick_top,
            cols.wick_width,
            wick_bottom - wick_top,
            color,
        );

        // Zu schmal für einen Körper: nur der Docht.
        if width < 1.5 {
            return;
        }

        let outline = cols.wick_width;
        let body_top = (open_y.min(close_y) * pr).round();
        let body_bottom = (open_y.max(close_y) * pr).round();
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
                self.fill_device_rect(
                    cols.body_left + outline,
                    body_top + outline,
                    inner_w,
                    inner_h,
                    self.background,
                );
            }
        }
    }
}

impl Renderer for Canvas2DRenderer {
    fn draw_polyline(&mut self, points: &[(f64, f64)], color: Color, width: f64) {
        Canvas2DRenderer::draw_polyline(self, points, color, width)
    }

    fn draw_area(
        &mut self,
        points: &[(f64, f64)],
        baseline_y: f64,
        fill: Color,
        stroke: Color,
        width: f64,
    ) {
        Canvas2DRenderer::draw_area(self, points, baseline_y, fill, stroke, width)
    }

    fn fill_polygon(&mut self, points: &[(f64, f64)], color: Color) {
        let Some((first, rest)) = points.split_first() else {
            return;
        };
        self.set_fill_color(color);
        self.ctx.begin_path();
        self.ctx.move_to(first.0, first.1);
        for &(x, y) in rest {
            self.ctx.line_to(x, y);
        }
        self.ctx.close_path();
        self.ctx.fill();
    }

    fn draw_horizontal_line(&mut self, y: f64, left: f64, right: f64, color: &Color, width: f64) {
        Canvas2DRenderer::draw_horizontal_line(self, y, left, right, color, width)
    }

    #[allow(clippy::too_many_arguments)]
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
        Canvas2DRenderer::draw_ohlc(
            self,
            x,
            open_y,
            high_y,
            low_y,
            close_y,
            width,
            bullish_color,
            bearish_color,
            unchanged_color,
        )
    }

    #[allow(clippy::too_many_arguments)]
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
        Canvas2DRenderer::draw_hollow_candle(
            self,
            x,
            open_y,
            high_y,
            low_y,
            close_y,
            width,
            bullish_color,
            bearish_color,
            unchanged_color,
        )
    }

    fn draw_vertical_line(&mut self, x: f64, top: f64, bottom: f64, color: &Color, width: f64) {
        Canvas2DRenderer::draw_vertical_line(self, x, top, bottom, color, width)
    }

    fn draw_circle(&mut self, x: f64, y: f64, radius: f64, color: Color) {
        Canvas2DRenderer::draw_circle(self, x, y, radius, color)
    }

    fn fill_ellipse(&mut self, cx: f64, cy: f64, rx: f64, ry: f64, color: Color) {
        Canvas2DRenderer::fill_ellipse(self, cx, cy, rx, ry, color)
    }

    fn stroke_ellipse(&mut self, cx: f64, cy: f64, rx: f64, ry: f64, color: Color, width: f32) {
        Canvas2DRenderer::stroke_ellipse(self, cx, cy, rx, ry, color, width)
    }

    fn begin_frame(&mut self) {
        // Nothing to do for Canvas 2D
    }

    fn end_frame(&mut self) {
        // Nothing to do for Canvas 2D
    }

    fn set_font_family(&mut self, family: Option<&str>) {
        // `apply_font` vergleicht die ganze Schriftangabe; eine neue Familie setzt sich
        // so beim nächsten Text von selbst durch.
        self.font_family = family.unwrap_or(FONT_FAMILY).to_string();
    }

    fn clear(&mut self, color: Color) {
        self.background = color;
        self.set_fill_color(color);
        self.ctx
            .fill_rect(0.0, 0.0, self.width as f64, self.height as f64);
    }

    fn draw_line(&mut self, x1: f64, y1: f64, x2: f64, y2: f64, color: Color, width: f32) {
        let pr = self.pixel_ratio;
        let (mut x1, mut y1, mut x2, mut y2) = (x1, y1, x2, y2);
        let mut line_width = width as f64;
        // Achsenparallele Linien (Gitter, Achsen, Trennlinien) auf Gerätepixel legen;
        // schräge bleiben, wie sie sind.
        if y1 == y2 {
            let device_width = pixel::device_line_width(line_width, pr);
            y1 = pixel::line_center(y1, pr, device_width);
            y2 = y1;
            x1 = pixel::snap(x1, pr);
            x2 = pixel::snap(x2, pr);
            line_width = device_width / pr;
        } else if x1 == x2 {
            let device_width = pixel::device_line_width(line_width, pr);
            x1 = pixel::line_center(x1, pr, device_width);
            x2 = x1;
            y1 = pixel::snap(y1, pr);
            y2 = pixel::snap(y2, pr);
            line_width = device_width / pr;
        }
        self.set_stroke_color(color);
        self.ctx.set_line_width(line_width);
        self.ctx.begin_path();
        self.ctx.move_to(x1, y1);
        self.ctx.line_to(x2, y2);
        self.ctx.stroke();
    }

    fn fill_rect(&mut self, x: f64, y: f64, width: f64, height: f64, color: Color) {
        // Kanten auf Gerätepixel: ein Rechteck mit Bruchteil-Kanten hätte weiche Ränder.
        let pr = self.pixel_ratio;
        let (left, top) = (pixel::snap(x, pr), pixel::snap(y, pr));
        let (right, bottom) = (pixel::snap(x + width, pr), pixel::snap(y + height, pr));
        let one = 1.0 / pr;
        let w = if width > 0.0 {
            (right - left).max(one)
        } else {
            0.0
        };
        let h = if height > 0.0 {
            (bottom - top).max(one)
        } else {
            0.0
        };
        self.set_fill_color(color);
        self.ctx.fill_rect(left, top, w, h);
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
        self.set_stroke_color(color);
        self.ctx.set_line_width(line_width as f64);
        self.ctx.stroke_rect(x, y, width, height);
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
        self.set_fill_color(color);
        self.apply_font(size);

        let align_str = match align {
            TextAlign::Left => "left",
            TextAlign::Center => "center",
            TextAlign::Right => "right",
        };
        self.ctx.set_text_align(align_str);

        let baseline_str = match baseline {
            TextBaseline::Top => "top",
            TextBaseline::Middle => "middle",
            TextBaseline::Bottom => "bottom",
        };
        self.ctx.set_text_baseline(baseline_str);

        let _ = self.ctx.fill_text(text, x, y);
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
        self.apply_font(size);
        self.ctx.set_text_align(match align {
            TextAlign::Left => "left",
            TextAlign::Center => "center",
            TextAlign::Right => "right",
        });
        self.ctx.set_text_baseline(match baseline {
            TextBaseline::Top => "top",
            TextBaseline::Middle => "middle",
            TextBaseline::Bottom => "bottom",
        });
        // Erst der Saum, dann der Text darüber.
        self.set_stroke_color(halo);
        self.ctx.set_line_width(3.0);
        self.ctx.set_line_join("round");
        let _ = self.ctx.stroke_text(text, x, y);
        self.set_fill_color(color);
        let _ = self.ctx.fill_text(text, x, y);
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
        style: kestrel_loom::rendering::LineStyle,
    ) {
        if points.len() < 2 {
            return;
        }
        let dash_array = js_sys::Array::new();
        match style {
            kestrel_loom::rendering::LineStyle::Solid => {
                self.ctx.set_line_dash(&js_sys::Array::new()).ok();
            }
            kestrel_loom::rendering::LineStyle::Dashed {
                dash_length,
                gap_length,
            } => {
                dash_array.push(&(dash_length as f64).into());
                dash_array.push(&(gap_length as f64).into());
                self.ctx.set_line_dash(&dash_array).ok();
            }
            kestrel_loom::rendering::LineStyle::Dotted => {
                dash_array.push(&(2.0_f64).into());
                dash_array.push(&(3.0_f64).into());
                self.ctx.set_line_dash(&dash_array).ok();
            }
        }
        self.set_stroke_color(color);
        self.ctx.set_line_width(width as f64);
        self.ctx.begin_path();
        self.ctx.move_to(points[0].0, points[0].1);
        for &(x, y) in &points[1..] {
            self.ctx.line_to(x, y);
        }
        self.ctx.stroke();
        self.ctx.set_line_dash(&js_sys::Array::new()).ok();
    }

    fn set_clip(&mut self, x: f64, y: f64, width: f64, height: f64) {
        self.ctx.save();
        self.ctx.begin_path();
        self.ctx.rect(x, y, width, height);
        self.ctx.clip();
    }

    fn begin_opacity(&mut self, alpha: f32) {
        self.ctx.save();
        self.ctx
            .set_global_alpha(self.ctx.global_alpha() * f64::from(alpha.clamp(0.0, 1.0)));
    }

    fn end_opacity(&mut self) {
        self.ctx.restore();
    }

    fn clear_clip(&mut self) {
        // `restore` setzt Farben und Schrift auf den Stand vor `save` zurück.
        self.ctx.restore();
        self.forget_style();
    }

    fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }
}

// Additional rendering methods for Canvas2DRenderer
impl Canvas2DRenderer {
    /// Draw OHLC bar (Open-High-Low-Close)
    #[allow(clippy::too_many_arguments)] // Zeichenparameter, kein Sammeltyp nötig
    pub fn draw_ohlc(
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
        // 3-color system: up, down, unchanged
        let color = if (close_y - open_y).abs() < 0.001 {
            unchanged_color // Doji: open === close
        } else if close_y < open_y {
            bullish_color // Bullish: close > open (lower Y = higher price)
        } else {
            bearish_color // Bearish: close < open
        };

        // Calculate arm length (like chartjs-chart-financial)
        // armLengthRatio = 0.8, multiplied by 0.5
        let arm_length = width * 0.8 * 0.5;

        // Vertical line from high to low
        self.draw_line(x, high_y, x, low_y, color, 2.0);

        // Open tick (left)
        self.draw_line(x - arm_length, open_y, x, open_y, color, 2.0);

        // Close tick (right)
        self.draw_line(x, close_y, x + arm_length, close_y, color, 2.0);
    }

    /// Hohle Kerze: steigend nur umrandet, fallend gefüllt.
    #[allow(clippy::too_many_arguments)] // Zeichenparameter, kein Sammeltyp nötig
    pub fn draw_hollow_candle(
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

    /// Draw a circle
    pub fn draw_circle(&mut self, x: f64, y: f64, radius: f64, color: Color) {
        self.set_fill_color(color);
        self.ctx.begin_path();
        self.ctx
            .arc(x, y, radius, 0.0, 2.0 * std::f64::consts::PI)
            .unwrap_or_default();
        self.ctx.fill();
    }

    /// Fill an ellipse defined by center (cx, cy) and radii (rx, ry)
    pub fn fill_ellipse(&mut self, cx: f64, cy: f64, rx: f64, ry: f64, color: Color) {
        self.set_fill_color(color);
        self.ctx.begin_path();
        self.ctx
            .ellipse(cx, cy, rx, ry, 0.0, 0.0, 2.0 * std::f64::consts::PI)
            .unwrap_or_default();
        self.ctx.fill();
    }

    /// Stroke an ellipse defined by center (cx, cy) and radii (rx, ry)
    pub fn stroke_ellipse(&mut self, cx: f64, cy: f64, rx: f64, ry: f64, color: Color, width: f32) {
        self.set_stroke_color(color);
        self.ctx.set_line_width(width as f64);
        self.ctx.begin_path();
        self.ctx
            .ellipse(cx, cy, rx, ry, 0.0, 0.0, 2.0 * std::f64::consts::PI)
            .unwrap_or_default();
        self.ctx.stroke();
    }

    // ===== Coordinate-Aware Rendering Methods =====

    /// Get bitmap space (device pixel coordinates)
    pub fn bitmap_space(&self) -> &BitmapSpace {
        &self.bitmap_space
    }

    /// Get media space (CSS pixel coordinates)
    pub fn media_space(&self) -> &MediaSpace {
        &self.media_space
    }

    /// Draw a line using bitmap coordinates with pixel-perfect alignment
    pub fn draw_line_bitmap(
        &mut self,
        x1: DevicePixels,
        y1: DevicePixels,
        x2: DevicePixels,
        y2: DevicePixels,
        color: Color,
        width: f64,
    ) {
        // Apply pixel-perfect correction for odd line widths
        let x1_aligned = self.bitmap_space.align_to_pixel_grid(x1, width);
        let y1_aligned = self.bitmap_space.align_to_pixel_grid(y1, width);
        let x2_aligned = self.bitmap_space.align_to_pixel_grid(x2, width);
        let y2_aligned = self.bitmap_space.align_to_pixel_grid(y2, width);

        // Convert to CSS coordinates for rendering (context is already scaled)
        let css_x1 = self.bitmap_space.to_css_x(x1_aligned);
        let css_y1 = self.bitmap_space.to_css_y(y1_aligned);
        let css_x2 = self.bitmap_space.to_css_x(x2_aligned);
        let css_y2 = self.bitmap_space.to_css_y(y2_aligned);

        self.draw_line(css_x1.0, css_y1.0, css_x2.0, css_y2.0, color, width as f32);
    }

    /// Draw a horizontal line in bitmap space with perfect pixel alignment
    pub fn draw_horizontal_line_bitmap(
        &mut self,
        y: DevicePixels,
        left: DevicePixels,
        right: DevicePixels,
        color: Color,
        width: f64,
    ) {
        let y_aligned = self.bitmap_space.align_to_pixel_grid(y, width);
        let left_aligned = self.bitmap_space.floor(left);
        let right_aligned = self.bitmap_space.ceil(right);

        let css_y = self.bitmap_space.to_css_y(y_aligned);
        let css_left = self.bitmap_space.to_css_x(left_aligned);
        let css_right = self.bitmap_space.to_css_x(right_aligned);

        self.draw_horizontal_line(css_y.0, css_left.0, css_right.0, &color, width);
    }

    /// Draw a vertical line in bitmap space with perfect pixel alignment
    pub fn draw_vertical_line_bitmap(
        &mut self,
        x: DevicePixels,
        top: DevicePixels,
        bottom: DevicePixels,
        color: Color,
        width: f64,
    ) {
        let x_aligned = self.bitmap_space.align_to_pixel_grid(x, width);
        let top_aligned = self.bitmap_space.floor(top);
        let bottom_aligned = self.bitmap_space.ceil(bottom);

        let css_x = self.bitmap_space.to_css_x(x_aligned);
        let css_top = self.bitmap_space.to_css_y(top_aligned);
        let css_bottom = self.bitmap_space.to_css_y(bottom_aligned);

        self.draw_vertical_line(css_x.0, css_top.0, css_bottom.0, &color, width);
    }

    /// Draw text in media space (CSS coordinates) with DPI-aware font sizing
    #[allow(clippy::too_many_arguments)] // Zeichenparameter, kein Sammeltyp nötig
    pub fn draw_text_media(
        &mut self,
        text: &str,
        x: CssPixels,
        y: CssPixels,
        color: Color,
        css_font_size: f64,
        align: TextAlign,
        baseline: TextBaseline,
    ) {
        // Calculate device pixel font size for crisp text rendering
        let device_font_size = self.media_space.font_size_device(css_font_size);

        self.draw_text(
            text,
            x.0,
            y.0,
            color,
            device_font_size as f32,
            align,
            baseline,
        );
    }

    /// Fill rectangle in bitmap space with pixel-perfect edges
    pub fn fill_rect_bitmap(
        &mut self,
        x: DevicePixels,
        y: DevicePixels,
        width: DevicePixels,
        height: DevicePixels,
        color: Color,
    ) {
        let x_aligned = self.bitmap_space.floor(x);
        let y_aligned = self.bitmap_space.floor(y);
        let width_aligned = self.bitmap_space.ceil(width);
        let height_aligned = self.bitmap_space.ceil(height);

        let css_x = self.bitmap_space.to_css_x(x_aligned);
        let css_y = self.bitmap_space.to_css_y(y_aligned);
        let css_width = self.bitmap_space.to_css_x(width_aligned);
        let css_height = self.bitmap_space.to_css_y(height_aligned);

        self.fill_rect(css_x.0, css_y.0, css_width.0, css_height.0, color);
    }

    /// Convert mouse event coordinates (CSS pixels) to device pixels
    pub fn css_to_device(
        &self,
        css_x: CssPixels,
        css_y: CssPixels,
    ) -> (DevicePixels, DevicePixels) {
        (
            self.bitmap_space.to_device_x(css_x),
            self.bitmap_space.to_device_y(css_y),
        )
    }

    /// Convert device pixel coordinates to CSS pixels
    pub fn device_to_css(
        &self,
        device_x: DevicePixels,
        device_y: DevicePixels,
    ) -> (CssPixels, CssPixels) {
        (
            self.bitmap_space.to_css_x(device_x),
            self.bitmap_space.to_css_y(device_y),
        )
    }
}
