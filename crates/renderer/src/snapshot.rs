//! Bilder ohne Browser: aus einer Beschreibung wird ein SVG-Dokument.
//!
//! Ein Server oder Cloudflare-Worker hat Kerzen, Indikator-Namen mit Parametern,
//! Farben, Zeichnungen, Marker und Preislinien — aber keinen Canvas. Hier wird aus
//! einer [`SnapshotSpec`] derselbe Zustand aufgebaut, den die Browser-Fassade
//! aufbaut, und derselbe Renderdurchlauf ([`render_chart`]) auf einen
//! [`SvgRenderer`] gelegt. Das Bild entspricht damit dem, was der Chart im Browser
//! zeigt (Textmaße ausgenommen, siehe [`crate::rendering::svg`]).
//!
//! ```
//! use kestrel_loom::snapshot::render_svg_json;
//!
//! let spec = r#"{
//!   "timeframe": "1h",
//!   "candles": [
//!     {"time": 0,    "o": 10, "h": 12, "l": 9,  "c": 11, "v": 1},
//!     {"time": 3600, "o": 11, "h": 13, "l": 10, "c": 12, "v": 1}
//!   ]
//! }"#;
//! let svg = render_svg_json(spec, 640, 360).unwrap();
//! assert!(svg.starts_with("<svg"));
//! ```

use std::collections::HashMap;

use serde::Deserialize;

use crate::core::{
    assign_color_slot, next_pane_id, normalize_pane_heights, padded_price_range, render_chart,
    update_indicator_panes, Callout, Candle, ChartState, Focus, HtfOverlay, IndicatorPane, Marker,
    Palette, PresentationLayer, PriceLine, PriceRange, RegimeBand, RenderExtras, Reveal,
    ScoreStrip, Seconds, TimeLabels, TimeRange, Timeframe, ValueZone, DEFAULT_PANE_FRACTION,
};
use crate::primitives::CandleStyle;
use crate::rendering::SvgRenderer;
use crate::tools::{
    Ellipse, FibonacciRetracement, HorizontalLine, Rectangle, TextLabel, ToolNode, TrendLine,
    VerticalLine,
};

/// Beschreibung eines Chart-Bildes. Als JSON lesbar (`camelCase`); unbekannte Felder
/// sind Fehler, damit ein Tippfehler kein stillschweigend leeres Feld ergibt.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SnapshotSpec {
    /// Kerzen, älteste zuerst; `time` in Sekunden.
    pub candles: Vec<Candle>,
    /// Zeitrahmen der Kerzen (`1m` … `1M`). Standard `1h`.
    #[serde(default)]
    pub timeframe: Option<String>,
    /// `dark` (Standard) oder `light`.
    #[serde(default)]
    pub theme: Option<String>,
    /// Eigene Farben wie bei `setPalette`: `bg`, `grid`, `text`, `up`, `down`, `line`,
    /// `crosshair`, `unchanged`; Hex-Werte.
    #[serde(default)]
    pub palette: HashMap<String, String>,
    /// `candlestick` (Standard), `ohlc`, `hollow`, `line`, `area`, `heikinashi`,
    /// `renko[:Größe]`.
    #[serde(default)]
    pub candle_style: Option<String>,
    #[serde(default)]
    pub show_volume: Option<bool>,
    #[serde(default)]
    pub show_grid: Option<bool>,
    #[serde(default)]
    pub show_last_price: Option<bool>,
    /// Zeitleiste am unteren Rand; im Bild standardmäßig aus.
    #[serde(default)]
    pub show_scrollbar: Option<bool>,
    #[serde(default)]
    pub log_scale: Option<bool>,
    /// Versatz der Zeitachse gegenüber UTC in Minuten.
    #[serde(default)]
    pub timezone_offset_minutes: Option<i32>,
    /// Indikatoren in der Reihenfolge, in der sie gezeichnet werden.
    #[serde(default)]
    pub indicators: Vec<IndicatorSpec>,
    #[serde(default)]
    pub markers: Vec<Marker>,
    #[serde(default)]
    pub price_lines: Vec<PriceLine>,
    /// Regime-Bänder hinter den Kerzen: `{ from, to, kind, color?, label? }`, Zeit in
    /// Sekunden, `to` ausschließlich.
    #[serde(default)]
    pub regime: Vec<RegimeBand>,
    /// Score-Streifen unter dem Preischart: `{ values: [{ time, value }], min, max,
    /// colors?, height? }`.
    #[serde(default)]
    pub score_strip: Option<ScoreStrip>,
    /// Höherer Zeitrahmen: `{ timeframe, style?, levels?, color? }`.
    #[serde(default)]
    pub htf: Option<HtfOverlay>,
    /// Zeichnungen; Zeit in Sekunden.
    #[serde(default)]
    pub tools: Vec<ToolSpec>,
    /// Sichtbarer Ausschnitt; ohne Angabe passt der Chart alle Kerzen ein.
    #[serde(default)]
    pub visible: Option<VisibleSpec>,
    /// Preisskala: `{ min, max }` fest oder `{ fit: "visible" | "all" }`.
    #[serde(default)]
    pub price_scale: Option<PriceScaleSpec>,
    /// Präsentationsprofil für Bilder in Videos und Vorträgen.
    #[serde(default)]
    pub presentation: Option<PresentationSpec>,
    /// Breite des Kerzenkörpers als Anteil des Bar-Abstands (0,1–0,95); ohne Angabe
    /// rechnet der Chart sie aus dem Zoom (im Präsentationsprofil 0,8).
    #[serde(default)]
    pub candle_width: Option<f64>,
    /// Beschriftung der Zeitachse: `iso` (Standard, `01-06`) oder `de` (`6. Jan.`).
    #[serde(default)]
    pub time_labels: Option<String>,
    /// Wertzonen: `[{ pane?, from?, to?, color?, label? }]`; `pane` ist `price`
    /// (Standard), eine Pane-Kennung oder ein Indikatorname.
    #[serde(default)]
    pub zones: Vec<ValueZone>,
    /// Zeitfenster im Fokus, `{ from, to, dim? }` in Sekunden; der Rest wird gedämpft.
    #[serde(default)]
    pub focus: Option<Focus>,
    /// Wertmarken: `[{ time, value, text, pane?, anchor?, size?, color? }]`.
    #[serde(default)]
    pub callouts: Vec<Callout>,
    /// Quellenzeile unten links im Preischart.
    #[serde(default)]
    pub source: Option<String>,
    /// Zahlen an Achsen und Marken: `plain` (Standard, `4350.5`) oder `de` (`4350,5`).
    #[serde(default)]
    pub number_format: Option<String>,
    /// Aufbau: `{ from?, to? }` in Bar-Indizes der ganzen Reihe, auch gebrochen. Nur
    /// dieser Bereich wird gezeichnet; Achsen und Skalen bleiben stehen. Siehe
    /// [`Reveal`].
    #[serde(default)]
    pub reveal: Option<Reveal>,
}

/// Präsentationsprofil: dasselbe Bild, groß lesbar und ruhig.
///
/// `scale` zeichnet in einer um diesen Faktor kleineren logischen Fläche und vergrößert
/// das ganze Bild über den `viewBox`: Schrift, Striche, Marker und Abstände wachsen
/// gleichmäßig, und die Achsen tragen entsprechend weniger Beschriftungen. Ein 1920 ×
/// 1080-Bild mit `scale: 2` hat Achsenschrift von 22 px statt 11 px.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PresentationSpec {
    /// Vergrößerung, 0,5 bis 8. Standard 1.
    #[serde(default)]
    pub scale: Option<f64>,
    /// Schriftfamilie aller Beschriftungen in CSS-Schreibweise.
    #[serde(default)]
    pub font_family: Option<String>,
    /// Weiche Kerzen: abgerundete Körper, runde Dochte, steigende Kerzen im Stil
    /// `hollow` getönt. Standard `true`, sobald ein Profil angegeben ist; nur im SVG.
    #[serde(default)]
    pub soft_candles: Option<bool>,
    /// Ruhige Grundeinstellung: keine Marke des letzten Kurses, kein Volumen, keine
    /// Zeitleiste. Ausdrückliche Felder der Beschreibung (`showLastPrice` …) gelten
    /// trotzdem. Standard `true`, sobald ein Profil angegeben ist.
    #[serde(default)]
    pub quiet: Option<bool>,
}

/// Kerzenkörper im Präsentationsprofil: deutlich breiter als im dicht gezoomten
/// Arbeitschart, mit sichtbarem Abstand zur Nachbarkerze.
const PRESENTATION_CANDLE_WIDTH: f64 = 0.8;

/// Kleinste und größte Vergrößerung des Präsentationsprofils.
const SCALE_RANGE: std::ops::RangeInclusive<f64> = 0.5..=8.0;

/// Ein Indikator mit Parametern, wie bei `addIndicatorInstance`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct IndicatorSpec {
    /// Name aus dem Indikator-Katalog (`rsi`, `bollinger`, `macd`, …).
    pub name: String,
    /// Parameter, etwa `{"period": 14}`; fehlende nehmen den Standard.
    #[serde(default)]
    pub params: HashMap<String, f64>,
    /// Eigene Kennung; sonst `pane-{name}`, bei Wiederholung `pane-{name}-2` …
    #[serde(default)]
    pub id: Option<String>,
    /// Höhenanteil eines eigenen Panes (0–1); Standard 0,28.
    #[serde(default)]
    pub height: Option<f64>,
    /// Deckkraft der Linien (0–1) zum Ein- und Ausblenden; Standard 1.
    #[serde(default)]
    pub opacity: Option<f32>,
}

/// Sichtbarer Ausschnitt: ein Zeitfenster oder die letzten `lastBars` Bars.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VisibleSpec {
    #[serde(default)]
    pub from: Option<i64>,
    #[serde(default)]
    pub to: Option<i64>,
    #[serde(default)]
    pub last_bars: Option<usize>,
    /// Erster sichtbarer Bar-Index, auch gebrochen (`120.35`): für Kamerafahrten, die
    /// zwischen zwei Kerzen stehen dürfen. Mit `toBar` zusammen anzugeben.
    #[serde(default)]
    pub from_bar: Option<f64>,
    /// Letzter sichtbarer Bar-Index, auch gebrochen.
    #[serde(default)]
    pub to_bar: Option<f64>,
}

/// Preisskala: `{ min, max }` fest oder `{ fit: "visible" | "all" }`.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum PriceScaleSpec {
    /// Feste Grenzen; die Autoskalierung ist aus.
    Fixed { min: f64, max: f64 },
    /// `visible` (Standard): nach dem Ausschnitt. `all`: nach der ganzen Reihe, damit
    /// die Skala während einer Kamerafahrt stillsteht.
    Fit { fit: String },
}

/// Eine Zeichnung. `type`: `trend`, `hline`, `vline`, `rect`, `fib`, `ellipse`, `text`.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
pub enum ToolSpec {
    Trend {
        #[serde(default)]
        id: Option<String>,
        t1: i64,
        p1: f64,
        t2: i64,
        p2: f64,
    },
    Hline {
        #[serde(default)]
        id: Option<String>,
        price: f64,
    },
    Vline {
        #[serde(default)]
        id: Option<String>,
        time: i64,
    },
    Rect {
        #[serde(default)]
        id: Option<String>,
        t1: i64,
        p1: f64,
        t2: i64,
        p2: f64,
    },
    Fib {
        #[serde(default)]
        id: Option<String>,
        t1: i64,
        p1: f64,
        t2: i64,
        p2: f64,
    },
    Ellipse {
        #[serde(default)]
        id: Option<String>,
        t1: i64,
        p1: f64,
        t2: i64,
        p2: f64,
    },
    Text {
        #[serde(default)]
        id: Option<String>,
        time: i64,
        price: f64,
        text: String,
    },
}

fn node(time: i64, price: f64) -> ToolNode {
    ToolNode {
        time: Seconds::new(time),
        price,
    }
}

/// Der aufgebaute Zustand samt Indikatoren — alles, was `render_chart` braucht.
pub struct SnapshotScene {
    pub state: ChartState,
    pub indicator_panes: Vec<IndicatorPane>,
    /// Ausgabegröße des Bildes; bei einem Präsentationsprofil größer als der Viewport.
    pub output_size: (u32, u32),
}

impl SnapshotScene {
    /// Baut den Zustand aus der Beschreibung auf, in der Reihenfolge, in der auch die
    /// Browser-Fassade ihn aufbaut: Kerzen, Optionen, Indikatoren, Ausschnitt,
    /// Zeichnungen, Marker, Preislinien, Regime, Score-Streifen.
    pub fn build(spec: &SnapshotSpec, width: u32, height: u32) -> Result<Self, String> {
        if width == 0 || height == 0 {
            return Err("Bildgröße muss größer als 0 sein".to_string());
        }
        let presentation = spec.presentation.as_ref();
        let scale = presentation.and_then(|p| p.scale).unwrap_or(1.0);
        if !SCALE_RANGE.contains(&scale) {
            return Err(format!("Ungültige Vergrößerung: {scale} (0,5 bis 8)"));
        }
        let font_family = match presentation.and_then(|p| p.font_family.as_deref()) {
            Some(f) if f.trim().is_empty() => return Err("Leere Schriftfamilie".to_string()),
            other => other.map(|f| f.trim().to_string()),
        };
        let output_size = (width, height);
        let width = ((f64::from(width) / scale).round() as u32).max(1);
        let height = ((f64::from(height) / scale).round() as u32).max(1);
        let timeframe = match spec.timeframe.as_deref() {
            None => Timeframe::H1,
            Some(name) => {
                Timeframe::from_str(name).ok_or_else(|| format!("Ungültiger Zeitrahmen: {name}"))?
            }
        };

        let mut state = ChartState::new(width, height, timeframe);
        state.options.show_scrollbar = spec.show_scrollbar.unwrap_or(false);
        if presentation.is_some_and(|p| p.quiet.unwrap_or(true)) {
            state.options.show_last_price = false;
            state.options.show_volume = false;
            state.options.show_crosshair = false;
        }
        state.options.font_family = font_family;
        state.options.soft_candles = presentation.is_some_and(|p| p.soft_candles.unwrap_or(true));
        match spec.theme.as_deref() {
            None | Some("dark") => state.options.apply_theme(true),
            Some("light") => state.options.apply_theme(false),
            Some(other) => return Err(format!("Ungültiges Theme: {other} (dark oder light)")),
        }
        if !spec.palette.is_empty() {
            let palette = Palette::from_map(&spec.palette)?;
            state.options.apply_palette(&palette);
        }
        if let Some(name) = &spec.candle_style {
            state.options.candle_style =
                CandleStyle::parse(name).ok_or_else(|| format!("Ungültiger Kerzenstil: {name}"))?;
        }
        if let Some(v) = spec.show_volume {
            state.options.show_volume = v;
        }
        if let Some(v) = spec.show_grid {
            state.options.show_grid = v;
        }
        if let Some(v) = spec.show_last_price {
            state.options.show_last_price = v;
        }
        if let Some(v) = spec.log_scale {
            state.viewport.log_scale = v;
        }
        if let Some(v) = spec.timezone_offset_minutes {
            state.viewport.timezone_offset_minutes = v;
        }
        let candle_width = spec
            .candle_width
            .or(presentation.map(|_| PRESENTATION_CANDLE_WIDTH));
        if let Some(ratio) = candle_width {
            if !(0.1..=0.95).contains(&ratio) {
                return Err(format!("Ungültige Kerzenbreite: {ratio} (0,1 bis 0,95)"));
            }
            state.viewport.bar_width_ratio = ratio;
        }
        if let Some(name) = &spec.time_labels {
            state.options.time_labels = TimeLabels::parse(name)
                .ok_or_else(|| format!("Ungültige Zeitbeschriftung: {name} (iso oder de)"))?;
        }
        state.presentation = PresentationLayer {
            zones: spec.zones.clone(),
            focus: spec.focus,
            callouts: spec.callouts.clone(),
            source: spec.source.clone(),
        };
        state.presentation.validate()?;
        match spec.number_format.as_deref() {
            None | Some("plain") => {}
            Some("de") => state.options.decimal_comma = true,
            Some(other) => return Err(format!("Ungültiges Zahlenformat: {other} (plain oder de)")),
        }
        if let Some(reveal) = spec.reveal {
            if [reveal.from, reveal.to]
                .into_iter()
                .flatten()
                .any(|v| !v.is_finite())
            {
                return Err("Aufbau: from und to müssen endliche Zahlen sein".to_string());
            }
            state.options.reveal = Some(reveal);
        }

        state.set_candles(spec.candles.clone());

        let mut indicator_panes: Vec<IndicatorPane> = Vec::new();
        for indicator in &spec.indicators {
            let id = match &indicator.id {
                Some(id) if !id.trim().is_empty() => id.trim().to_string(),
                _ => next_pane_id(&indicator_panes, &indicator.name),
            };
            let fraction = indicator.height.unwrap_or(DEFAULT_PANE_FRACTION);
            let mut pane =
                IndicatorPane::new(id, &indicator.name, indicator.params.clone(), fraction)?;
            if let Some(opacity) = indicator.opacity {
                if !(0.0..=1.0).contains(&opacity) {
                    return Err(format!(
                        "Indikator {}: opacity muss zwischen 0 und 1 liegen",
                        indicator.name
                    ));
                }
                pane.opacity = opacity;
            }
            assign_color_slot(&indicator_panes, &mut pane);
            indicator_panes.push(pane);
        }
        normalize_pane_heights(&mut indicator_panes);
        update_indicator_panes(&mut indicator_panes, state.candles());

        if let Some(visible) = &spec.visible {
            apply_visible(&mut state, visible)?;
        }
        if let Some(scale) = &spec.price_scale {
            apply_price_scale(&mut state, scale)?;
        }

        for (i, tool) in spec.tools.iter().enumerate() {
            add_tool(&mut state, tool, i);
        }
        state.set_markers(spec.markers.clone());
        state.set_price_lines(spec.price_lines.clone())?;
        state.set_regime(spec.regime.clone())?;
        state.set_htf(spec.htf.clone())?;
        state.set_score_strip(spec.score_strip.clone())?;

        Ok(Self {
            state,
            indicator_panes,
            output_size,
        })
    }

    /// Zeichnet die Szene als SVG.
    pub fn to_svg(&mut self) -> String {
        let extras = RenderExtras {
            indicator_panes: &self.indicator_panes,
            ..RenderExtras::default()
        };
        let dims = self.state.viewport.dimensions;
        let renderer = SvgRenderer::new(dims.width, dims.height)
            .with_output_size(self.output_size.0, self.output_size.1);
        render_into(&mut self.state, &extras, renderer)
    }
}

fn apply_visible(state: &mut ChartState, visible: &VisibleSpec) -> Result<(), String> {
    let candles = state.candles();
    let (Some(first), Some(last)) = (candles.first(), candles.last()) else {
        return Ok(());
    };
    match (visible.from_bar, visible.to_bar) {
        (None, None) => {}
        (Some(from), Some(to)) => {
            if !from.is_finite() || !to.is_finite() || to - from < 1.0 {
                return Err(
                    "Ausschnitt: fromBar und toBar endlich, toBar mindestens 1 hinter fromBar"
                        .to_string(),
                );
            }
            state.set_bars(from, to);
            return Ok(());
        }
        _ => return Err("Ausschnitt: fromBar und toBar nur zusammen".to_string()),
    }
    if let Some(n) = visible.last_bars {
        let count = candles.len() as f64;
        state.set_bars((count - n.max(1) as f64).max(0.0), count - 1.0);
    } else if visible.from.is_some() || visible.to.is_some() {
        let range = TimeRange {
            start: visible.from.map_or(first.time, Seconds::new),
            end: visible.to.map_or(last.time, Seconds::new),
        };
        state.viewport.set_time_range(range);
        state.mark_dirty();
    }
    Ok(())
}

fn apply_price_scale(state: &mut ChartState, scale: &PriceScaleSpec) -> Result<(), String> {
    match scale {
        PriceScaleSpec::Fixed { min, max } => {
            if !min.is_finite() || !max.is_finite() || max <= min {
                return Err("Preisskala: min und max endlich, max über min".to_string());
            }
            state.viewport.price = PriceRange {
                min: *min,
                max: *max,
            };
            state.viewport.price_locked = true;
        }
        PriceScaleSpec::Fit { fit } => match fit.as_str() {
            "visible" => {}
            "all" => {
                state.viewport.price = padded_price_range(state.candles(), None);
                state.viewport.price_locked = true;
            }
            other => return Err(format!("Ungültige Preisskala: {other} (visible oder all)")),
        },
    }
    state.mark_dirty();
    Ok(())
}

fn add_tool(state: &mut ChartState, tool: &ToolSpec, index: usize) {
    let id_of = |id: &Option<String>| {
        id.clone()
            .unwrap_or_else(|| format!("snapshot-tool-{}", index + 1))
    };
    let boxed: Box<dyn crate::tools::ChartTool> = match tool {
        ToolSpec::Trend { id, t1, p1, t2, p2 } => Box::new(TrendLine::with_nodes(
            id_of(id),
            node(*t1, *p1),
            node(*t2, *p2),
        )),
        ToolSpec::Hline { id, price } => Box::new(HorizontalLine::with_price(
            id_of(id),
            Seconds::new(0),
            *price,
        )),
        ToolSpec::Vline { id, time } => {
            Box::new(VerticalLine::with_time(id_of(id), Seconds::new(*time), 0.0))
        }
        ToolSpec::Rect { id, t1, p1, t2, p2 } => Box::new(Rectangle::with_corners(
            id_of(id),
            node(*t1, *p1),
            node(*t2, *p2),
        )),
        ToolSpec::Fib { id, t1, p1, t2, p2 } => Box::new(FibonacciRetracement::with_points(
            id_of(id),
            node(*t1, *p1),
            node(*t2, *p2),
        )),
        ToolSpec::Ellipse { id, t1, p1, t2, p2 } => Box::new(Ellipse::with_corners(
            id_of(id),
            node(*t1, *p1),
            node(*t2, *p2),
        )),
        ToolSpec::Text {
            id,
            time,
            price,
            text,
        } => Box::new(TextLabel::new(id_of(id), node(*time, *price), text.clone())),
    };
    state.tool_manager.add_tool(boxed);
    state.mark_dirty();
}

/// Zeichnet einen vorhandenen Zustand als SVG — derselbe Durchlauf wie auf dem
/// Canvas. Bild und Größe stammen aus dem Viewport des Zustands. Der Zustand wird als
/// geändert markiert, damit auch ein gerade gezeichneter Chart ein vollständiges Bild
/// ergibt (`render_chart` überspringt sonst saubere Zustände); danach ist er so
/// sauber oder schmutzig wie vorher — ein Bild darf dem Canvas keinen Frame stehlen.
pub fn render_state_svg(state: &mut ChartState, extras: &RenderExtras) -> String {
    let dims = state.viewport.dimensions;
    render_into(state, extras, SvgRenderer::new(dims.width, dims.height))
}

fn render_into(state: &mut ChartState, extras: &RenderExtras, mut renderer: SvgRenderer) -> String {
    let was_dirty = state.is_dirty();
    state.mark_dirty();
    render_chart(state, extras, &mut renderer);
    if was_dirty {
        state.mark_dirty();
    }
    renderer.finish()
}

/// Das Bild zu einer Beschreibung, in `width` × `height` Pixeln.
pub fn render_svg(spec: &SnapshotSpec, width: u32, height: u32) -> Result<String, String> {
    Ok(SnapshotScene::build(spec, width, height)?.to_svg())
}

/// Wie [`render_svg`], mit der Beschreibung als JSON.
pub fn render_svg_json(spec_json: &str, width: u32, height: u32) -> Result<String, String> {
    let spec: SnapshotSpec =
        serde_json::from_str(spec_json).map_err(|e| format!("Ungültige Beschreibung: {e}"))?;
    render_svg(&spec, width, height)
}
