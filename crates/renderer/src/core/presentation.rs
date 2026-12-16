//! Erklärbilder: Wertzonen, Fokus, Wertmarken und Quellenzeile.
//!
//! Was ein Erklärvideo oder ein Vortrag über den Chart legt: eine Zone im RSI-Pane
//! oberhalb von 70, ein Zeitfenster im Fokus mit gedämpftem Rest, eine große Zahl an
//! einem Wert, die Herkunft der Daten. Wie Marker und Regime-Bänder gehört das dem
//! Aufrufer: es landet weder im Rückgängig-Verlauf noch im exportierten Zustand.

use serde::Deserialize;

use super::explain::opt_hex;
use super::{ChartState, Seconds};
use crate::primitives::Color;
use crate::rendering::{Renderer, TextAlign, TextBaseline};

/// Deckkraft einer Zone ohne eigenen Alphawert.
const ZONE_ALPHA: f32 = 0.12;
/// Schriftgröße der Zonenbeschriftung und der Quellenzeile.
const SMALL_FONT_PX: f32 = 10.0;
/// Standardgröße einer Wertmarke.
const CALLOUT_FONT_PX: f32 = 15.0;
/// Länge der Führungslinie einer Wertmarke.
const LEADER_PX: f64 = 26.0;
/// Standarddämpfung außerhalb des Fokus.
const FOCUS_DIM: f64 = 0.7;

/// Ziel einer Zone oder Wertmarke: `price` (Standard) für den Preischart, sonst die
/// Kennung eines Panes (`pane-rsi`) oder der Name seines Indikators (`rsi`).
fn targets_price(pane: &Option<String>) -> bool {
    pane.as_deref().is_none_or(|p| p == "price")
}

/// Waagrechte Zone zwischen zwei Werten, etwa RSI über 70.
#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ValueZone {
    #[serde(default)]
    pub pane: Option<String>,
    /// Untere Grenze; ohne Angabe der untere Rand.
    #[serde(default)]
    pub from: Option<f64>,
    /// Obere Grenze; ohne Angabe der obere Rand.
    #[serde(default)]
    pub to: Option<f64>,
    /// Farbe als Hex; ohne Alphawert mit 12 % Deckkraft.
    #[serde(default, with = "opt_hex")]
    pub color: Option<Color>,
    #[serde(default)]
    pub label: Option<String>,
}

/// Zeitfenster im Fokus; alles daneben wird gedämpft.
#[derive(Debug, Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Focus {
    pub from: i64,
    pub to: i64,
    /// Deckkraft der Dämpfung, 0–1; Standard 0,7.
    #[serde(default)]
    pub dim: Option<f64>,
}

/// Seite, auf der die Beschriftung einer Wertmarke steht.
#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Anchor {
    #[default]
    Above,
    Below,
    Left,
    Right,
}

/// Große Beschriftung an einem Wert, mit Punkt und Führungslinie.
#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Callout {
    pub time: i64,
    pub value: f64,
    pub text: String,
    #[serde(default)]
    pub pane: Option<String>,
    #[serde(default)]
    pub anchor: Anchor,
    /// Schriftgröße in Pixeln vor der Vergrößerung; Standard 15.
    #[serde(default)]
    pub size: Option<f32>,
    #[serde(default, with = "opt_hex")]
    pub color: Option<Color>,
}

/// Alles, was ein Erklärbild über den Chart legt. Als JSON:
/// `{ zones?, focus?, callouts?, source? }`.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PresentationLayer {
    #[serde(default)]
    pub zones: Vec<ValueZone>,
    #[serde(default)]
    pub focus: Option<Focus>,
    #[serde(default)]
    pub callouts: Vec<Callout>,
    /// Quellenzeile unten links im Preischart.
    #[serde(default)]
    pub source: Option<String>,
}

impl PresentationLayer {
    /// Prüft die Werte; Fehler nennen das Feld.
    pub fn validate(&self) -> Result<(), String> {
        for zone in &self.zones {
            if [zone.from, zone.to]
                .into_iter()
                .flatten()
                .any(|v| !v.is_finite())
            {
                return Err("Zone: from und to müssen endliche Zahlen sein".to_string());
            }
        }
        if let Some(focus) = self.focus {
            if focus.to < focus.from {
                return Err("Fokus: to liegt vor from".to_string());
            }
            if focus.dim.is_some_and(|d| !(0.0..=1.0).contains(&d)) {
                return Err("Fokus: dim muss zwischen 0 und 1 liegen".to_string());
            }
        }
        for callout in &self.callouts {
            if !callout.value.is_finite() || callout.text.trim().is_empty() {
                return Err("Wertmarke: value endlich, text nicht leer".to_string());
            }
            if callout.size.is_some_and(|s| !(6.0..=96.0).contains(&s)) {
                return Err("Wertmarke: size zwischen 6 und 96".to_string());
            }
        }
        Ok(())
    }
}

/// Lage eines Indikator-Panes im Bild, damit Zonen und Wertmarken dort Werte abbilden.
#[derive(Debug, Clone)]
pub struct PaneFrame {
    pub pane_id: String,
    pub indicator_id: String,
    pub plot_top: f64,
    pub plot_h: f64,
    pub min: f64,
    pub max: f64,
}

impl PaneFrame {
    pub fn value_to_y(&self, value: f64) -> f64 {
        self.plot_top + self.plot_h - (value - self.min) / (self.max - self.min) * self.plot_h
    }

    fn matches(&self, name: &str) -> bool {
        self.pane_id == name || self.indicator_id == name
    }
}

fn zone_color(state: &ChartState, zone: &ValueZone) -> Color {
    match zone.color {
        Some(c) if c.a < 1.0 => c,
        Some(c) => c.with_alpha(ZONE_ALPHA),
        None => state.options.text_color.with_alpha(0.07),
    }
}

/// Zeichnet eine Zone über `width` zwischen den Bildhöhen `y_top` und `y_bottom`.
fn draw_zone(
    renderer: &mut dyn Renderer,
    state: &ChartState,
    zone: &ValueZone,
    width: f64,
    y_top: f64,
    y_bottom: f64,
) {
    let (top, bottom) = (y_top.min(y_bottom), y_top.max(y_bottom));
    if bottom - top <= 0.0 {
        return;
    }
    let color = zone_color(state, zone);
    renderer.fill_rect(0.0, top, width, bottom - top, color);
    if let Some(label) = zone.label.as_deref().filter(|l| !l.is_empty()) {
        renderer.draw_text_halo(
            label,
            8.0,
            top + 3.0,
            color.with_alpha(1.0),
            state.options.background_color,
            SMALL_FONT_PX,
            TextAlign::Left,
            TextBaseline::Top,
        );
    }
}

/// Zonen des Preischarts, hinter den Kerzen.
pub fn render_price_zones(state: &ChartState, renderer: &mut dyn Renderer, main_height: f64) {
    let vp = &state.viewport;
    for zone in state
        .presentation
        .zones
        .iter()
        .filter(|z| targets_price(&z.pane))
    {
        let top = zone.to.map_or(0.0, |v| vp.price_to_y(v));
        let bottom = zone.from.map_or(main_height, |v| vp.price_to_y(v));
        draw_zone(
            renderer,
            state,
            zone,
            vp.plot_width(),
            top.clamp(0.0, main_height),
            bottom.clamp(0.0, main_height),
        );
    }
}

/// Zonen eines Indikator-Panes, unter seinen Linien.
pub fn render_pane_zones(
    state: &ChartState,
    renderer: &mut dyn Renderer,
    frame: &PaneFrame,
    width: f64,
) {
    for zone in state.presentation.zones.iter().filter(|z| {
        z.pane
            .as_deref()
            .is_some_and(|p| p != "price" && frame.matches(p))
    }) {
        let lo = frame.plot_top;
        let hi = frame.plot_top + frame.plot_h;
        let top = zone.to.map_or(lo, |v| frame.value_to_y(v));
        let bottom = zone.from.map_or(hi, |v| frame.value_to_y(v));
        draw_zone(
            renderer,
            state,
            zone,
            width,
            top.clamp(lo, hi),
            bottom.clamp(lo, hi),
        );
    }
}

/// Linke Kante der Bar, die `time` enthält (sonst die Zeitposition).
fn bar_edge(state: &ChartState, time: Seconds, side: f64) -> f64 {
    let vp = &state.viewport;
    match vp.bar_index().containing_index(time) {
        Some(bar) => vp.bar_to_x(bar as f64 + side * 0.5),
        None => vp.time_to_x(time),
    }
}

/// Dämpft alles außerhalb des Fokus, über Preischart und Panes, unter den Achsen.
pub fn render_focus(state: &ChartState, renderer: &mut dyn Renderer, plot_bottom: f64) {
    let Some(focus) = state.presentation.focus else {
        return;
    };
    let plot_w = state.viewport.plot_width();
    let left = bar_edge(state, Seconds::new(focus.from), -1.0).clamp(0.0, plot_w);
    let right = bar_edge(state, Seconds::new(focus.to), 1.0).clamp(0.0, plot_w);
    let veil = state
        .options
        .background_color
        .with_alpha(focus.dim.unwrap_or(FOCUS_DIM) as f32);
    if left > 0.0 {
        renderer.fill_rect(0.0, 0.0, left, plot_bottom, veil);
    }
    if right < plot_w {
        renderer.fill_rect(right, 0.0, plot_w - right, plot_bottom, veil);
    }
}

/// Seite einer Wertmarke, die im Bild bleibt: eine Beschriftung, die über den Rand
/// ragen würde, klappt auf die Gegenseite. Die Textbreite ist geschätzt.
fn fitting_anchor(
    anchor: Anchor,
    x: f64,
    y: f64,
    text: &str,
    size: f64,
    bounds: (f64, f64),
) -> Anchor {
    let (width, bottom) = bounds;
    let reach = LEADER_PX + 3.0;
    let text_w = text.chars().count() as f64 * size * 0.62;
    match anchor {
        Anchor::Above if y - reach - size * 1.2 < 0.0 => Anchor::Below,
        Anchor::Below if y + reach + size * 1.2 > bottom => Anchor::Above,
        Anchor::Left if x - reach - text_w < 0.0 => Anchor::Right,
        Anchor::Right if x + reach + text_w > width => Anchor::Left,
        other => other,
    }
}

/// Wertmarken über allem im Zeichenbereich; `plot_bottom` ist die Unterkante über der
/// Zeitachse.
pub fn render_callouts(
    state: &ChartState,
    renderer: &mut dyn Renderer,
    frames: &[PaneFrame],
    plot_bottom: f64,
) {
    let vp = &state.viewport;
    for callout in &state.presentation.callouts {
        let y = if targets_price(&callout.pane) {
            vp.price_to_y(callout.value)
        } else {
            let name = callout.pane.as_deref().unwrap_or_default();
            match frames.iter().find(|f| f.matches(name)) {
                Some(frame) => frame.value_to_y(callout.value),
                None => continue,
            }
        };
        let x = bar_edge(state, Seconds::new(callout.time), 0.0);
        if !x.is_finite() || !y.is_finite() {
            continue;
        }
        let color = callout.color.unwrap_or(state.options.text_color);
        let size = callout.size.unwrap_or(CALLOUT_FONT_PX);
        let anchor = fitting_anchor(
            callout.anchor,
            x,
            y,
            &callout.text,
            f64::from(size),
            (vp.plot_width(), plot_bottom),
        );
        let (dx, dy, align, baseline) = match anchor {
            Anchor::Above => (0.0, -LEADER_PX, TextAlign::Center, TextBaseline::Bottom),
            Anchor::Below => (0.0, LEADER_PX, TextAlign::Center, TextBaseline::Top),
            Anchor::Left => (-LEADER_PX, 0.0, TextAlign::Right, TextBaseline::Middle),
            Anchor::Right => (LEADER_PX, 0.0, TextAlign::Left, TextBaseline::Middle),
        };
        let (lx, ly) = (x + dx, y + dy);
        renderer.draw_line(x, y, lx, ly, color.with_alpha(0.7), 1.0);
        renderer.draw_circle(x, y, 3.0, color);
        let gap = 3.0;
        renderer.draw_text_halo(
            &callout.text,
            lx + dx.signum() * gap,
            ly + dy.signum() * gap,
            color,
            state.options.background_color,
            size,
            align,
            baseline,
        );
    }
}

/// Quellenzeile unten links im Preischart.
pub fn render_source(state: &ChartState, renderer: &mut dyn Renderer, main_height: f64) {
    let Some(source) = state
        .presentation
        .source
        .as_deref()
        .filter(|s| !s.is_empty())
    else {
        return;
    };
    renderer.draw_text_halo(
        source,
        8.0,
        main_height - 6.0,
        state.options.text_color.with_alpha(0.7),
        state.options.background_color,
        SMALL_FONT_PX,
        TextAlign::Left,
        TextBaseline::Bottom,
    );
}
