//! Erklärungsebene: Regime-Bänder und Score-Streifen.
//!
//! Der Einbettende weiß, *wann* der Markt in welchem Zustand war und *warum* eine Regel
//! ausgelöst hat; der Chart macht es sichtbar. Beides gehört dem Aufrufer wie Marker und
//! Preislinien: es landet weder im Rückgängig-Verlauf noch im exportierten Zustand.
//!
//! - **Regime-Bänder** liegen als durchscheinende senkrechte Flächen hinter den Kerzen.
//!   Die Zeiten rasten auf Bars ein (siehe [`BarIndex::indices_overlapping`]).
//! - **Der Score-Streifen** ist ein dünnes Pane zwischen Preischart und Indikator-Panes,
//!   eine Zelle je Bar auf einer divergierenden Farbskala. Er nimmt seine Höhe vom
//!   Preischart; die Indikator-Panes behalten ihre Anteile und Trennlinien.

use std::collections::HashMap;

use kestrel_chartkit::indicator::registry::build_checked;
use kestrel_chartkit::Bar;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::annotations::hex_color;
use super::{BarIndex, Candle, ChartState, Seconds};
use crate::primitives::Color;
use crate::rendering::{Renderer, TextAlign, TextBaseline};

/// Deckkraft einer Bandfarbe ohne eigenen Alphawert (6-stelliger Hexwert).
const BAND_ALPHA: f32 = 0.14;
/// Schriftgröße der Bandbeschriftung.
const BAND_LABEL_FONT_PX: f32 = 10.0;
/// Standardhöhe des Score-Streifens in CSS-Pixeln.
pub const SCORE_STRIP_DEFAULT_HEIGHT_PX: f64 = 12.0;
/// Grenzen der Streifenhöhe: darunter ist keine Zelle mehr zu erkennen, darüber frisst
/// er den Preischart.
pub const SCORE_STRIP_MIN_HEIGHT_PX: f64 = 4.0;
pub const SCORE_STRIP_MAX_HEIGHT_PX: f64 = 40.0;

/// Optionale Farbe als Hexwert (`#rrggbb[aa]`), wie bei Markern und Preislinien.
pub(super) mod opt_hex {
    use super::*;

    pub fn serialize<S: Serializer>(color: &Option<Color>, s: S) -> Result<S::Ok, S::Error> {
        match color {
            Some(color) => hex_color::serialize(color, s),
            None => s.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Color>, D::Error> {
        Option::<String>::deserialize(d)?
            .map(|text| Color::from_hex(&text).map_err(serde::de::Error::custom))
            .transpose()
    }
}

/// Drei Farben `[niedrig, Mitte, hoch]` als Hexwerte.
mod hex_triple {
    use super::*;

    pub fn serialize<S: Serializer>(colors: &Option<[Color; 3]>, s: S) -> Result<S::Ok, S::Error> {
        match colors {
            Some(colors) => {
                let texts: Vec<String> = colors.iter().map(hex_text).collect();
                texts.serialize(s)
            }
            None => s.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<[Color; 3]>, D::Error> {
        let Some(texts) = Option::<Vec<String>>::deserialize(d)? else {
            return Ok(None);
        };
        let [a, b, c] = <[String; 3]>::try_from(texts).map_err(|texts| {
            serde::de::Error::custom(format!(
                "colors braucht drei Farben [niedrig, Mitte, hoch], nicht {}",
                texts.len()
            ))
        })?;
        let parse = |text: String| Color::from_hex(&text).map_err(serde::de::Error::custom);
        Ok(Some([parse(a)?, parse(b)?, parse(c)?]))
    }

    fn hex_text(color: &Color) -> String {
        if color.a >= 1.0 {
            color.to_hex()
        } else {
            let alpha = (color.a.clamp(0.0, 1.0) * 255.0).round() as u8;
            format!("{}{alpha:02x}", color.to_hex())
        }
    }
}

// --- Regime-Bänder ---

/// Ein Zeitraum, in dem der Markt in einem Zustand war.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegimeBand {
    /// Beginn in Sekunden; das Band beginnt an der Bar, die diese Zeit enthält.
    pub from: Seconds,
    /// Ende in Sekunden, **ausschließlich**: ein `to` auf dem Beginn einer Bar lässt sie
    /// aus, ein `to` mitten in einer Bar nimmt sie mit. Zwei Bänder, bei denen das
    /// zweite dort beginnt, wo das erste endet, überlappen deshalb nicht.
    pub to: Seconds,
    /// `trend-up`, `trend-down`, `range`, `volatile` oder ein eigener Name. Die Farbe der
    /// vier bekannten Arten folgt der Palette.
    pub kind: String,
    /// Eigene Farbe als Hexwert. Ohne Alphawert (`#rrggbb`) gilt eine Deckkraft von 14 %.
    #[serde(default, skip_serializing_if = "Option::is_none", with = "opt_hex")]
    pub color: Option<Color>,
    /// Text oben im Band, soweit er hineinpasst.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// Die Art eines Bandes in der Schreibweise des Aufrufers vereinheitlicht: klein,
/// `_` wie `-`. So gelten `trend_up` und `Trend-Up` als `trend-up`.
fn normalized_kind(kind: &str) -> String {
    kind.trim().to_lowercase().replace('_', "-")
}

impl RegimeBand {
    /// Die Farbe, in der das Band gezeichnet wird: die eigene, sonst die der Art aus der
    /// Palette der Optionen.
    pub fn paint(&self, state: &ChartState) -> Color {
        if let Some(color) = self.color {
            return if color.a >= 1.0 {
                color.with_alpha(BAND_ALPHA)
            } else {
                color
            };
        }
        let options = &state.options;
        match normalized_kind(&self.kind).as_str() {
            "trend-up" => options.bullish_color.with_alpha(BAND_ALPHA),
            "trend-down" => options.bearish_color.with_alpha(BAND_ALPHA),
            "volatile" => {
                let dark = u16::from(options.background_color.r)
                    + u16::from(options.background_color.g)
                    + u16::from(options.background_color.b)
                    < 384;
                let amber = if dark {
                    Color::rgb(240, 205, 110)
                } else {
                    Color::rgb(161, 98, 7)
                };
                amber.with_alpha(BAND_ALPHA)
            }
            // `range` und alles Eigene ohne Farbe: ein neutraler Schleier in der Textfarbe.
            _ => options.text_color.with_alpha(0.07),
        }
    }
}

/// Zuordnung eines Indikatorzustands zu einem Band. Als JSON entweder nur die Art
/// (`"range"`) oder `{ kind, color?, label? }`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum RegimeTarget {
    Kind(String),
    Full {
        kind: String,
        #[serde(default, with = "opt_hex")]
        color: Option<Color>,
        #[serde(default)]
        label: Option<String>,
    },
}

impl RegimeTarget {
    fn parts(&self) -> (&str, Option<Color>, Option<&str>) {
        match self {
            Self::Kind(kind) => (kind, None, None),
            Self::Full { kind, color, label } => (kind, *color, label.as_deref()),
        }
    }
}

/// Zustände von `market_state_chain`, soweit sie sich eindeutig einer Art zuordnen
/// lassen. Die schwachen Trendzustände (`up_weak`, `down_weak`) bleiben ohne Band: sie
/// sind weder Trend noch Range.
fn default_mapping(indicator: &str) -> HashMap<String, RegimeTarget> {
    let pairs: &[(&str, &str)] = match indicator {
        "market_state_chain" => &[
            ("up_trend", "trend-up"),
            ("down_trend", "trend-down"),
            ("compression", "range"),
            ("chaos", "volatile"),
        ],
        _ => &[],
    };
    pairs
        .iter()
        .map(|(state, kind)| {
            (
                (*state).to_string(),
                RegimeTarget::Kind((*kind).to_string()),
            )
        })
        .collect()
}

/// Bänder aus dem Zustand (`state`) eines Chartkit-Indikators.
///
/// Der Indikator läuft über `candles`; jede Bar, deren Zustand in `mapping` steht,
/// gehört zu einem Band, aufeinanderfolgende Bars mit derselben Zuordnung bilden eins.
/// Bars ohne Zustand oder ohne Zuordnung unterbrechen es. Ohne `mapping` gilt für
/// `market_state_chain` die Standardzuordnung; jeder andere Indikator braucht eine.
/// Das Ergebnis ist eine Momentaufnahme: nach neuen Daten erneut berechnen.
pub fn regime_bands_from_indicator(
    name: &str,
    params: &HashMap<String, f64>,
    candles: &[Candle],
    bar_duration_secs: i64,
    mapping: &HashMap<String, RegimeTarget>,
) -> Result<Vec<RegimeBand>, String> {
    let defaults;
    let mapping = if mapping.is_empty() {
        defaults = default_mapping(name);
        &defaults
    } else {
        mapping
    };
    let mut indicator = build_checked(name, params).map_err(|e| format!("{e:?}"))?;

    let mut seen: Vec<String> = Vec::new();
    let mut bands: Vec<RegimeBand> = Vec::new();
    // Das Band, das die vorige Bar fortsetzen kann.
    let mut open: Option<usize> = None;
    for candle in candles {
        let bar = Bar::new(
            candle.time.get(),
            candle.o,
            candle.h,
            candle.l,
            candle.c,
            candle.v,
        );
        let state = indicator.on_bar(&bar).and_then(|out| out.state);
        if let Some(state) = &state {
            if !seen.contains(state) {
                seen.push(state.clone());
            }
        }
        let Some(target) = state.as_ref().and_then(|s| mapping.get(s)) else {
            open = None;
            continue;
        };
        let (kind, color, label) = target.parts();
        let to = Seconds::new(candle.time.get().saturating_add(bar_duration_secs));
        match open.map(|i| &mut bands[i]) {
            Some(band)
                if band.kind == kind && band.color == color && band.label.as_deref() == label =>
            {
                band.to = to;
            }
            _ => {
                bands.push(RegimeBand {
                    from: candle.time,
                    to,
                    kind: kind.to_string(),
                    color,
                    label: label.map(str::to_string),
                });
                open = Some(bands.len() - 1);
            }
        }
    }

    if seen.is_empty() {
        return Err(format!(
            "Der Indikator '{name}' meldet keinen Zustand — daraus lässt sich kein Regime ableiten"
        ));
    }
    if mapping.is_empty() {
        return Err(format!(
            "Für '{name}' fehlt die Zuordnung Zustand → Art (mapping). Gemeldete Zustände: {}",
            seen.join(", ")
        ));
    }
    Ok(bands)
}

// --- Score-Streifen ---

/// Ein Messwert zu einer Zeit.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ScoreValue {
    /// Sekunden; der Wert gehört zur Bar, die diese Zeit enthält.
    pub time: Seconds,
    pub value: f64,
}

/// Der Score-Streifen: ein Wert je Bar auf einer Skala von `min` bis `max`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScoreStrip {
    /// Werte; bei mehreren je Bar gilt der letzte. Beim Setzen nach Zeit geordnet.
    pub values: Vec<ScoreValue>,
    /// Wert, der die erste Farbe trägt (und alles darunter).
    pub min: f64,
    /// Wert, der die dritte Farbe trägt (und alles darüber).
    pub max: f64,
    /// `[niedrig, Mitte, hoch]`. Ohne Angabe: Bär-Farbe, neutral, Bull-Farbe der Palette.
    #[serde(default, skip_serializing_if = "Option::is_none", with = "hex_triple")]
    pub colors: Option<[Color; 3]>,
    /// Höhe in CSS-Pixeln, zwischen 4 und 40; Standard 12.
    #[serde(default = "default_strip_height")]
    pub height: f64,
}

fn default_strip_height() -> f64 {
    SCORE_STRIP_DEFAULT_HEIGHT_PX
}

/// Lineare Mischung zweier Farben, `t` in `[0, 1]`.
fn mix(a: Color, b: Color, t: f64) -> Color {
    let lerp = |x: f64, y: f64| x + (y - x) * t;
    let channel = |x: u8, y: u8| lerp(f64::from(x), f64::from(y)).round().clamp(0.0, 255.0) as u8;
    Color::rgba(
        channel(a.r, b.r),
        channel(a.g, b.g),
        channel(a.b, b.b),
        lerp(f64::from(a.a), f64::from(b.a)) as f32,
    )
}

/// Farbe eines Wertes auf der divergierenden Skala: `min` und tiefer ist `colors[0]`,
/// die Mitte des Bereichs `colors[1]`, `max` und höher `colors[2]`; dazwischen wird
/// linear gemischt. Ein nicht endlicher Wert hat keine Farbe.
pub fn score_color(value: f64, min: f64, max: f64, colors: [Color; 3]) -> Option<Color> {
    if !(value.is_finite() && min.is_finite() && max.is_finite()) || max <= min {
        return None;
    }
    let t = ((value - min) / (max - min)).clamp(0.0, 1.0);
    Some(if t < 0.5 {
        mix(colors[0], colors[1], t * 2.0)
    } else {
        mix(colors[1], colors[2], (t - 0.5) * 2.0)
    })
}

impl ScoreStrip {
    /// Prüft die Werte und ordnet sie nach Zeit.
    fn validated(mut self) -> Result<Self, String> {
        if !self.min.is_finite() || !self.max.is_finite() || self.min >= self.max {
            return Err("Der Score-Streifen braucht min < max (endliche Zahlen)".to_string());
        }
        if !self.height.is_finite() {
            return Err("Die Höhe des Score-Streifens ist keine Zahl".to_string());
        }
        self.height = self
            .height
            .clamp(SCORE_STRIP_MIN_HEIGHT_PX, SCORE_STRIP_MAX_HEIGHT_PX);
        if let Some(bad) = self.values.iter().find(|v| !v.value.is_finite()) {
            return Err(format!(
                "Score-Wert bei {} ist keine endliche Zahl",
                bad.time.get()
            ));
        }
        self.values.sort_by_key(|v| v.time);
        Ok(self)
    }

    /// Die Farben der Skala: die eigenen, sonst die der Palette.
    pub fn palette(&self, state: &ChartState) -> [Color; 3] {
        self.colors.unwrap_or_else(|| {
            [
                state.options.bearish_color.with_alpha(0.85),
                state.options.text_color.with_alpha(0.16),
                state.options.bullish_color.with_alpha(0.85),
            ]
        })
    }

    /// Wert der Bar `bar`: der letzte Wert mit einer Zeit in `[Beginn, Beginn + Dauer)`.
    pub fn value_at_bar(&self, index: &BarIndex, bar: usize) -> Option<f64> {
        let start = index.index_to_time(bar)?.get();
        let end = start.saturating_add(index.bar_duration_secs());
        let hi = self.values.partition_point(|v| v.time.get() < end);
        let slot = hi.checked_sub(1)?;
        let found = self.values[slot];
        (found.time.get() >= start).then_some(found.value)
    }
}

/// Wert des Streifens an einer Bar samt Farbe — das, was Fadenkreuz und Abfragen melden.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScoreReading {
    /// Beginn der Bar in Sekunden.
    pub time: Seconds,
    pub value: f64,
    pub color: Color,
}

impl ChartState {
    // --- Regime ---

    /// Ersetzt alle Regime-Bänder. Eine leere Art oder ein Ende vor dem Beginn ist ein
    /// Fehler; dann bleibt alles, wie es war.
    pub fn set_regime(&mut self, bands: Vec<RegimeBand>) -> Result<(), String> {
        for band in &bands {
            if band.kind.trim().is_empty() {
                return Err("Ein Regime-Band braucht eine Art (kind)".to_string());
            }
            if band.to < band.from {
                return Err(format!(
                    "Regime-Band '{}': Ende {} liegt vor dem Beginn {}",
                    band.kind,
                    band.to.get(),
                    band.from.get()
                ));
            }
        }
        self.regime = bands;
        self.mark_dirty();
        Ok(())
    }

    /// Entfernt alle Regime-Bänder.
    pub fn clear_regime(&mut self) {
        self.regime.clear();
        self.mark_dirty();
    }

    /// Das Band, das die Bar unter `time` überdeckt; bei mehreren das zuletzt gesetzte.
    pub fn regime_at(&self, time: Seconds) -> Option<&RegimeBand> {
        let index = self.viewport.bar_index();
        let bar = index.containing_index(time)?;
        self.regime.iter().rev().find(|band| {
            index
                .indices_overlapping(band.from, band.to)
                .is_some_and(|(a, b)| a <= bar && bar <= b)
        })
    }

    // --- Score-Streifen ---

    /// Setzt den Score-Streifen (`None` nimmt ihn weg). Bei ungültigen Werten bleibt alles,
    /// wie es war.
    pub fn set_score_strip(&mut self, strip: Option<ScoreStrip>) -> Result<(), String> {
        self.score_strip = strip.map(ScoreStrip::validated).transpose()?;
        self.mark_dirty();
        Ok(())
    }

    /// Wert, Farbe und Bar-Zeit des Streifens an der Bar, die `time` enthält.
    pub fn score_at(&self, time: Seconds) -> Option<ScoreReading> {
        let strip = self.score_strip.as_ref()?;
        let index = self.viewport.bar_index();
        let bar = index.containing_index(time)?;
        let value = strip.value_at_bar(index, bar)?;
        let color = score_color(value, strip.min, strip.max, strip.palette(self))?;
        Some(ScoreReading {
            time: index.index_to_time(bar)?,
            value,
            color,
        })
    }
}

// --- Zeichnen ---

/// Geschätzte Textbreite wie bei den Markern.
fn text_width(text: &str, font_px: f32) -> f64 {
    text.chars().count() as f64 * f64::from(font_px) * (6.4 / 11.0)
}

/// Zeichnet die Regime-Bänder über die Höhe `main_height`. Im Clip des Preischarts, vor
/// Volumen und Kerzen.
pub(crate) fn render_regime_bands(state: &ChartState, renderer: &mut dyn Renderer, height: f64) {
    if state.regime.is_empty() || state.viewport.bar_count() == 0 {
        return;
    }
    let vp = &state.viewport;
    let plot_w = vp.plot_width();
    let text_color = state.options.text_color.with_alpha(0.7);
    for band in &state.regime {
        let Some((first, last)) = vp.bar_index().indices_overlapping(band.from, band.to) else {
            continue;
        };
        // Von der linken Kante der ersten bis zur rechten der letzten Bar: aneinander-
        // grenzende Bänder treffen sich ohne Lücke und ohne Überlappung.
        let x0 = vp.bar_to_x(first as f64 - 0.5).max(0.0);
        let x1 = vp.bar_to_x(last as f64 + 0.5).min(plot_w);
        if !(x0.is_finite() && x1.is_finite()) || x1 <= x0 {
            continue;
        }
        renderer.fill_rect(x0, 0.0, x1 - x0, height, band.paint(state));
        if let Some(label) = band.label.as_deref().filter(|l| !l.is_empty()) {
            if text_width(label, BAND_LABEL_FONT_PX) + 8.0 <= x1 - x0 {
                renderer.draw_text(
                    label,
                    x0 + 4.0,
                    4.0,
                    text_color,
                    BAND_LABEL_FONT_PX,
                    TextAlign::Left,
                    TextBaseline::Top,
                );
            }
        }
    }
}

/// Zeichnet den Score-Streifen bei `top`: eine Zelle je sichtbarer Bar mit Wert. Die
/// Zellkanten werden auf ganze Pixel gerundet, damit Nachbarn ohne Naht aneinanderstoßen.
pub(crate) fn render_score_strip(state: &ChartState, renderer: &mut dyn Renderer, top: f64) {
    let Some(strip) = &state.score_strip else {
        return;
    };
    let vp = &state.viewport;
    let count = vp.bar_count();
    if count == 0 {
        return;
    }
    let plot_w = vp.plot_width();
    let colors = strip.palette(state);
    let first = vp.x_to_bar(0.0).floor().max(0.0) as usize;
    let last = (vp.x_to_bar(plot_w).ceil().max(0.0) as usize).min(count - 1);
    for bar in first..=last {
        let Some(value) = strip.value_at_bar(vp.bar_index(), bar) else {
            continue;
        };
        let Some(color) = score_color(value, strip.min, strip.max, colors) else {
            continue;
        };
        let x0 = vp.bar_to_x(bar as f64 - 0.5).round().max(0.0);
        let x1 = vp.bar_to_x(bar as f64 + 0.5).round().min(plot_w);
        if x1 > x0 {
            renderer.fill_rect(x0, top, x1 - x0, strip.height, color);
        }
    }
    renderer.draw_text(
        "Score",
        f64::from(vp.dimensions.width) - 6.0,
        top + strip.height / 2.0,
        state.options.text_color.with_alpha(0.6),
        9.0,
        TextAlign::Right,
        TextBaseline::Middle,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::Timeframe;

    const T0: i64 = 1_000_000;
    const BAR: i64 = 300;

    fn state(bars: i64) -> ChartState {
        let mut state = ChartState::new(800, 400, Timeframe::M5);
        let candles: Vec<Candle> = (0..bars)
            .map(|i| {
                let c = 100.0 + i as f64;
                Candle::new(Seconds::new(T0 + i * BAR), c, c + 1.0, c - 1.0, c, 10.0)
            })
            .collect();
        state.set_candles(candles);
        state.fit_to_data();
        state
    }

    fn band(from: i64, to: i64, kind: &str) -> RegimeBand {
        RegimeBand {
            from: Seconds::new(from),
            to: Seconds::new(to),
            kind: kind.to_string(),
            color: None,
            label: None,
        }
    }

    fn overlapping(state: &ChartState, from: i64, to: i64) -> Option<(usize, usize)> {
        state
            .viewport
            .bar_index()
            .indices_overlapping(Seconds::new(from), Seconds::new(to))
    }

    #[test]
    fn a_band_snaps_to_the_bars_it_touches() {
        let state = state(20);
        // Genau auf Bar 2 bis vor Bar 5: Bars 2, 3, 4.
        assert_eq!(
            overlapping(&state, T0 + 2 * BAR, T0 + 5 * BAR),
            Some((2, 4))
        );
        // Mitten in Bar 2 bis mitten in Bar 5: Teilbars zählen mit.
        assert_eq!(
            overlapping(&state, T0 + 2 * BAR + 100, T0 + 5 * BAR + 100),
            Some((2, 5))
        );
        // Ein Zeitpunkt (to <= from) ist die Bar, die ihn enthält.
        assert_eq!(overlapping(&state, T0 + 7 * BAR + 50, T0), Some((7, 7)));
    }

    #[test]
    fn adjacent_bands_do_not_overlap() {
        let state = state(20);
        let a = overlapping(&state, T0, T0 + 6 * BAR).unwrap();
        let b = overlapping(&state, T0 + 6 * BAR, T0 + 12 * BAR).unwrap();
        assert_eq!((a, b), ((0, 5), (6, 11)));
    }

    #[test]
    fn a_band_outside_the_data_clamps_or_vanishes() {
        let state = state(10);
        // Beginnt vor den Daten, endet mittendrin: ab der ersten Bar.
        assert_eq!(
            overlapping(&state, T0 - 10 * BAR, T0 + 3 * BAR),
            Some((0, 2))
        );
        // Reicht über das Ende hinaus: bis zur letzten Bar.
        assert_eq!(
            overlapping(&state, T0 + 8 * BAR, T0 + 99 * BAR),
            Some((8, 9))
        );
        // Ganz davor und ganz dahinter: kein Band.
        assert_eq!(overlapping(&state, T0 - 9 * BAR, T0 - 2 * BAR), None);
        assert_eq!(overlapping(&state, T0 + 20 * BAR, T0 + 30 * BAR), None);
    }

    #[test]
    fn a_band_skips_a_trading_pause() {
        let mut state = ChartState::new(800, 400, Timeframe::M5);
        // Bars 0..3, dann eine Pause von 10 Bars, dann Bars 3..6.
        let times = [0, 1, 2, 13, 14, 15];
        state.set_candles(
            times
                .iter()
                .map(|i| Candle::new(Seconds::new(T0 + i * BAR), 1.0, 2.0, 0.5, 1.5, 1.0))
                .collect(),
        );
        // Ein Band quer über die Pause deckt beide Seiten ab; die Pause hat keine Bars.
        assert_eq!(
            overlapping(&state, T0 + BAR, T0 + 14 * BAR + 10),
            Some((1, 4))
        );
        // Ein Band nur in der Pause berührt nichts.
        assert_eq!(overlapping(&state, T0 + 4 * BAR, T0 + 9 * BAR), None);
    }

    #[test]
    fn regime_validation_and_lookup() {
        let mut state = state(20);
        assert!(state.set_regime(vec![band(T0, T0 + BAR, " ")]).is_err());
        assert!(state.set_regime(vec![band(T0 + BAR, T0, "range")]).is_err());
        assert!(state.regime.is_empty(), "bei Fehlern bleibt alles");

        state
            .set_regime(vec![
                band(T0, T0 + 10 * BAR, "range"),
                band(T0 + 10 * BAR, T0 + 20 * BAR, "trend-up"),
            ])
            .unwrap();
        let at = |bar: i64| {
            state
                .regime_at(Seconds::new(T0 + bar * BAR))
                .map(|b| b.kind.as_str())
        };
        assert_eq!(at(9), Some("range"));
        assert_eq!(at(10), Some("trend-up"));
        assert_eq!(state.regime_at(Seconds::new(T0 - BAR)), None);
    }

    #[test]
    fn kinds_take_their_colour_from_the_palette() {
        let mut state = state(5);
        state.options.bullish_color = Color::rgb(1, 2, 3);
        state.options.bearish_color = Color::rgb(4, 5, 6);
        let paint = |kind: &str| band(T0, T0, kind).paint(&state);
        assert_eq!(
            paint("trend-up"),
            Color::rgb(1, 2, 3).with_alpha(BAND_ALPHA)
        );
        assert_eq!(
            paint("Trend_Down"),
            Color::rgb(4, 5, 6).with_alpha(BAND_ALPHA)
        );
        assert_eq!(paint("range"), state.options.text_color.with_alpha(0.07));
        assert_eq!(paint("etwas-eigenes"), paint("range"));
        // Eigene Farbe: 6-stellig bekommt die Standarddeckkraft, 8-stellig behält ihre.
        let mut custom = band(T0, T0, "x");
        custom.color = Some(Color::rgb(9, 9, 9));
        assert_eq!(
            custom.paint(&state),
            Color::rgb(9, 9, 9).with_alpha(BAND_ALPHA)
        );
        custom.color = Some(Color::rgba(9, 9, 9, 0.5));
        assert_eq!(custom.paint(&state).a, 0.5);
    }

    const LOW: Color = Color::rgb(200, 0, 0);
    const MID: Color = Color::rgb(100, 100, 100);
    const HIGH: Color = Color::rgb(0, 200, 0);

    #[test]
    fn the_colour_scale_diverges_around_the_middle() {
        let at = |v: f64| score_color(v, -1.0, 1.0, [LOW, MID, HIGH]).unwrap();
        assert_eq!(at(-1.0), LOW);
        assert_eq!(at(0.0), MID);
        assert_eq!(at(1.0), HIGH);
        // Viertelpunkte mischen zur Hälfte.
        assert_eq!(at(-0.5), Color::rgb(150, 50, 50));
        assert_eq!(at(0.5), Color::rgb(50, 150, 50));
        // Außerhalb wird geklemmt.
        assert_eq!(at(-5.0), LOW);
        assert_eq!(at(9.0), HIGH);
        assert_eq!(score_color(f64::NAN, -1.0, 1.0, [LOW, MID, HIGH]), None);
        assert_eq!(score_color(0.0, 1.0, 1.0, [LOW, MID, HIGH]), None);
    }

    fn strip(values: &[(i64, f64)]) -> ScoreStrip {
        ScoreStrip {
            values: values
                .iter()
                .map(|(time, value)| ScoreValue {
                    time: Seconds::new(*time),
                    value: *value,
                })
                .collect(),
            min: -1.0,
            max: 1.0,
            colors: Some([LOW, MID, HIGH]),
            height: 99.0,
        }
    }

    #[test]
    fn the_strip_is_validated_sorted_and_clamped() {
        let mut state = state(10);
        let bad = |s: ScoreStrip| self::state(3).set_score_strip(Some(s)).is_err();
        assert!(bad(ScoreStrip {
            min: 1.0,
            max: 1.0,
            ..strip(&[])
        }));
        assert!(bad(strip(&[(T0, f64::NAN)])));

        state
            .set_score_strip(Some(strip(&[(T0 + BAR, 0.5), (T0, -0.5)])))
            .unwrap();
        let set = state.score_strip.as_ref().unwrap();
        assert_eq!(set.height, SCORE_STRIP_MAX_HEIGHT_PX);
        assert!(set.values[0].time < set.values[1].time);
    }

    #[test]
    fn a_value_belongs_to_the_bar_containing_its_time_and_the_last_wins() {
        let mut state = state(10);
        state
            .set_score_strip(Some(strip(&[
                (T0 + 2 * BAR + 40, 0.25),
                (T0 + 2 * BAR + 90, 1.0),
                (T0 + 4 * BAR, -1.0),
            ])))
            .unwrap();
        let at = |bar: i64| state.score_at(Seconds::new(T0 + bar * BAR + 10));
        assert_eq!(at(0), None, "ohne Wert keine Zelle");
        let two = at(2).unwrap();
        assert_eq!(two.value, 1.0, "der spätere Wert gewinnt");
        assert_eq!(two.time, Seconds::new(T0 + 2 * BAR));
        assert_eq!(two.color, HIGH);
        assert_eq!(at(4).unwrap().color, LOW);
    }

    #[test]
    fn indicator_states_become_merged_bands() {
        // Zustände einer synthetischen Folge: Aufwärtstrend, dann Seitwärts.
        let candles: Vec<Candle> = (0..120)
            .map(|i| {
                let c = if i < 60 {
                    100.0 + i as f64 * 1.5
                } else {
                    190.0 + ((i as f64) * 0.9).sin() * 0.4
                };
                Candle::new(Seconds::new(T0 + i * BAR), c, c + 0.3, c - 0.3, c, 10.0)
            })
            .collect();
        let bands = regime_bands_from_indicator(
            "market_state_chain",
            &HashMap::new(),
            &candles,
            BAR,
            &HashMap::new(),
        )
        .unwrap();
        assert!(!bands.is_empty());
        let kinds: Vec<&str> = bands.iter().map(|b| b.kind.as_str()).collect();
        assert!(
            kinds
                .iter()
                .all(|k| ["trend-up", "trend-down", "range", "volatile"].contains(k)),
            "{kinds:?}"
        );
        // Aufeinanderfolgende Bänder derselben Art wurden zusammengefasst.
        assert!(bands
            .windows(2)
            .all(|w| w[0].kind != w[1].kind || w[0].to < w[1].from));
        assert!(bands.iter().all(|b| b.from < b.to));

        // Ein Indikator ohne Zustand und ein unbekannter Name sind Fehler.
        assert!(regime_bands_from_indicator(
            "sma",
            &HashMap::new(),
            &candles,
            BAR,
            &HashMap::new()
        )
        .is_err());
        assert!(regime_bands_from_indicator(
            "gibt-es-nicht",
            &HashMap::new(),
            &candles,
            BAR,
            &HashMap::new()
        )
        .is_err());
    }

    #[test]
    fn a_custom_mapping_replaces_the_defaults() {
        let candles: Vec<Candle> = (0..120)
            .map(|i| {
                let c = 100.0 + i as f64 * 1.5;
                Candle::new(Seconds::new(T0 + i * BAR), c, c + 0.3, c - 0.3, c, 10.0)
            })
            .collect();
        let mapping: HashMap<String, RegimeTarget> = serde_json::from_str(
            r##"{ "up_trend": { "kind": "mein-trend", "color": "#00ff00", "label": "Trend" },
                  "up_weak": "range" }"##,
        )
        .unwrap();
        let bands = regime_bands_from_indicator(
            "market_state_chain",
            &HashMap::new(),
            &candles,
            BAR,
            &mapping,
        )
        .unwrap();
        assert!(bands.iter().any(|b| b.kind == "mein-trend"
            && b.label.as_deref() == Some("Trend")
            && b.color == Some(Color::rgb(0, 255, 0))));
    }

    #[test]
    fn json_round_trips_with_hex_colours() {
        let json = r##"{"from":10,"to":20,"kind":"range","color":"#112233","label":"Seitwärts"}"##;
        let band: RegimeBand = serde_json::from_str(json).unwrap();
        assert_eq!(band.color, Some(Color::rgb(0x11, 0x22, 0x33)));
        assert_eq!(serde_json::to_string(&band).unwrap(), json);

        let strip: ScoreStrip = serde_json::from_str(
            r##"{"values":[{"time":1,"value":0.5}],"min":-1,"max":1,"colors":["#ff0000","#808080","#00ff00"]}"##,
        )
        .unwrap();
        assert_eq!(strip.height, SCORE_STRIP_DEFAULT_HEIGHT_PX);
        assert_eq!(strip.colors.unwrap()[2], Color::rgb(0, 255, 0));
        assert!(serde_json::from_str::<ScoreStrip>(
            r##"{"values":[],"min":-1,"max":1,"colors":["#ff0000"]}"##
        )
        .is_err());
    }
}
