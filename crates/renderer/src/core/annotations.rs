//! Marker an Kerzen und Preislinien: Anmerkungen, die der Einbettende setzt und der
//! Kern zeichnet.
//!
//! Beides gehört dem Aufrufer, nicht dem Nutzer: anders als Zeichenwerkzeuge landen
//! sie weder im Rückgängig-Verlauf noch im exportierten Zustand. Marker folgen Zoom
//! und Verschieben über die Bar-Achse; Preislinien liegen auf einem Preis und gehen
//! **nicht** in die Auto-Skalierung ein (wie bei TradingView) — eine weit entfernte
//! Zielmarke soll die Kerzen nicht zusammendrücken.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use super::chart_renderer::{draw_price_tag, price_label_decimals};
use super::{ChartState, Seconds};
use crate::primitives::Color;
use crate::rendering::{Renderer, TextAlign, TextBaseline};
use crate::utils::ticks;

/// Halbe Kantenlänge eines Markers in CSS-Pixeln — unabhängig vom Zoom.
const MARKER_HALF_PX: f64 = 5.0;
/// Abstand zwischen Kerzenrand und erstem Marker.
const MARKER_GAP_PX: f64 = 4.0;
/// Abstand zwischen gestapelten Markern (Mitte zu Mitte).
const MARKER_STEP_PX: f64 = 14.0;
/// Schriftgröße des Marker-Texts.
const MARKER_FONT_PX: f32 = 10.0;
/// Abstand zwischen Marker und Text.
const MARKER_TEXT_GAP_PX: f64 = 4.0;
/// Toleranz beim Treffer auf einen Marker.
const MARKER_HIT_PAD_PX: f64 = 3.0;
/// Schriftgröße der Linienbeschriftung.
const LABEL_FONT_PX: f32 = 11.0;
/// Wie nah der Zeiger an einer ziehbaren Preislinie sein muss.
pub const PRICE_LINE_HIT_PX: f64 = 5.0;

/// Hexfarben (`#rrggbb[aa]`) als Serde-Format — dieselbe Schreibweise wie bei der Palette.
pub(crate) mod hex_color {
    use super::Color;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(color: &Color, serializer: S) -> Result<S::Ok, S::Error> {
        let text = if color.a >= 1.0 {
            format!("#{:02x}{:02x}{:02x}", color.r, color.g, color.b)
        } else {
            let alpha = (color.a.clamp(0.0, 1.0) * 255.0).round() as u8;
            format!(
                "#{:02x}{:02x}{:02x}{:02x}",
                color.r, color.g, color.b, alpha
            )
        };
        serializer.serialize_str(&text)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Color, D::Error> {
        let text = String::deserialize(deserializer)?;
        Color::from_hex(&text).map_err(serde::de::Error::custom)
    }
}

/// Wo ein Marker an seiner Kerze sitzt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MarkerPosition {
    /// Über dem Hoch.
    Above,
    /// Unter dem Tief.
    Below,
    /// Auf dem Schlusskurs.
    At,
}

/// Form eines Markers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MarkerShape {
    ArrowUp,
    ArrowDown,
    Circle,
    Square,
}

/// Ein Marker an einer Kerze.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Marker {
    /// Zeitpunkt; der Marker sitzt an der Bar, die ihn enthält.
    pub time: Seconds,
    pub position: MarkerPosition,
    pub shape: MarkerShape,
    #[serde(with = "hex_color")]
    pub color: Color,
    /// Kurzer Text neben dem Marker.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Begründung, mehrzeilig: warum der Marker dort steht. Der Kern zeichnet sie nicht;
    /// `markers_at` liefert sie mit, der Einbettende zeigt sie als Hinweis.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// Kennung für den Einbettenden; der Kern wertet sie nicht aus.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
}

/// Linienart einer Preislinie.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PriceLineStyle {
    #[default]
    Solid,
    Dashed,
    Dotted,
}

fn one() -> f64 {
    1.0
}

fn yes() -> bool {
    true
}

/// Eine waagrechte Linie auf einem Preis — Einstieg, Stop, Ziel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PriceLine {
    pub id: String,
    pub price: f64,
    #[serde(with = "hex_color")]
    pub color: Color,
    #[serde(default)]
    pub style: PriceLineStyle,
    #[serde(default = "one")]
    pub width: f64,
    /// Text links in der Linie.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Marke mit dem Preis an der Preisachse.
    #[serde(default = "yes")]
    pub axis_label: bool,
    /// Lässt sich mit der Maus senkrecht ziehen.
    #[serde(default)]
    pub draggable: bool,
}

/// Phase einer gezogenen Preislinie.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PriceLinePhase {
    Move,
    End,
}

/// Meldung über eine gezogene Preislinie; der Einbettende holt sie ab.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PriceLineEvent {
    pub id: String,
    pub price: f64,
    pub phase: PriceLinePhase,
}

/// Eine laufende Ziehbewegung.
#[derive(Debug, Clone, PartialEq)]
pub struct PriceLineDrag {
    id: String,
    /// Abstand zwischen Zeiger und Linie beim Greifen — die Linie springt nicht.
    grab_dy: f64,
    moved: bool,
}

/// Ein Marker mit seiner Lage auf dem Bildschirm.
#[derive(Debug, Clone, Copy)]
struct Placed {
    index: usize,
    x: f64,
    y: f64,
}

/// Geschätzte Textbreite wie bei der Fadenkreuz-Marke: Zeichenzahl mal Schriftgröße.
fn text_width(text: &str, font_px: f32) -> f64 {
    text.chars().count() as f64 * f64::from(font_px) * (6.4 / 11.0)
}

impl ChartState {
    // --- Marker ---

    /// Ersetzt alle Marker.
    pub fn set_markers(&mut self, markers: Vec<Marker>) {
        self.markers = markers;
        self.mark_dirty();
    }

    /// Entfernt alle Marker.
    pub fn clear_markers(&mut self) {
        self.set_markers(Vec::new());
    }

    /// Lage aller sichtbaren Marker. Marker auf derselben Bar und Seite stapeln sich
    /// in der Reihenfolge, in der sie gesetzt wurden, von der Kerze weg.
    fn place_markers(&self) -> Vec<Placed> {
        let vp = &self.viewport;
        let plot_w = vp.plot_width();
        let mut stacked: HashMap<(usize, MarkerPosition), usize> = HashMap::new();
        let mut placed = Vec::new();
        for (index, marker) in self.markers.iter().enumerate() {
            let Some(bar) = vp.bar_index().containing_index(marker.time) else {
                continue;
            };
            let Some(candle) = self.candles().get(bar) else {
                continue;
            };
            let x = vp.bar_to_x(bar as f64);
            // Auch außerhalb zählt der Stapel nicht — der Marker ist ohnehin weg.
            if !x.is_finite() || x < -MARKER_HALF_PX * 2.0 || x > plot_w + MARKER_HALF_PX * 2.0 {
                continue;
            }
            let slot = stacked.entry((bar, marker.position)).or_insert(0);
            let offset = *slot as f64 * MARKER_STEP_PX;
            *slot += 1;
            let reach = MARKER_GAP_PX + MARKER_HALF_PX;
            let y = match marker.position {
                MarkerPosition::Above => vp.price_to_y(candle.h) - reach - offset,
                MarkerPosition::Below => vp.price_to_y(candle.l) + reach + offset,
                MarkerPosition::At => vp.price_to_y(candle.c) - offset,
            };
            if y.is_finite() {
                placed.push(Placed { index, x, y });
            }
        }
        placed
    }

    /// Die Marker, die `(x, y)` berührt — für Hinweise unter dem Zeiger. Zählt der
    /// Text neben dem Marker mit, trifft auch er.
    pub fn markers_at(&self, x: f64, y: f64) -> Vec<&Marker> {
        self.place_markers()
            .into_iter()
            .filter(|p| {
                let marker = &self.markers[p.index];
                let right = marker.text.as_deref().map_or(MARKER_HALF_PX, |text| {
                    MARKER_HALF_PX + MARKER_TEXT_GAP_PX + text_width(text, MARKER_FONT_PX)
                });
                let reach = MARKER_HALF_PX + MARKER_HIT_PAD_PX;
                x >= p.x - reach && x <= p.x + right + MARKER_HIT_PAD_PX && (y - p.y).abs() <= reach
            })
            .map(|p| &self.markers[p.index])
            .collect()
    }

    // --- Preislinien ---

    /// Ersetzt alle Preislinien. Gibt einen Fehler, wenn eine Kennung fehlt oder doppelt
    /// vorkommt oder ein Preis keine endliche Zahl ist; dann bleibt alles, wie es war.
    pub fn set_price_lines(&mut self, lines: Vec<PriceLine>) -> Result<(), String> {
        for (i, line) in lines.iter().enumerate() {
            check_price_line(line)?;
            if lines[..i].iter().any(|other| other.id == line.id) {
                return Err(format!("Doppelte Kennung: {}", line.id));
            }
        }
        self.price_lines = lines;
        self.price_line_drag = None;
        self.mark_dirty();
        Ok(())
    }

    /// Ändert einzelne Felder einer Preislinie; `patch` ist ein JSON-Objekt mit den
    /// Feldern, die sich ändern (`id` bleibt). Gibt `false`, wenn es die Kennung nicht gibt.
    pub fn update_price_line(
        &mut self,
        id: &str,
        patch: &serde_json::Value,
    ) -> Result<bool, String> {
        let Some(slot) = self.price_lines.iter().position(|line| line.id == id) else {
            return Ok(false);
        };
        let serde_json::Value::Object(fields) = patch else {
            return Err("Die Änderung muss ein Objekt sein".to_string());
        };
        let mut merged =
            serde_json::to_value(&self.price_lines[slot]).map_err(|e| e.to_string())?;
        if let serde_json::Value::Object(target) = &mut merged {
            for (key, value) in fields {
                if key == "id" {
                    continue;
                }
                // `null` nimmt ein optionales Feld wieder weg.
                if value.is_null() {
                    target.remove(key);
                } else {
                    target.insert(key.clone(), value.clone());
                }
            }
        }
        let line: PriceLine = serde_json::from_value(merged).map_err(|e| e.to_string())?;
        check_price_line(&line)?;
        self.price_lines[slot] = line;
        self.mark_dirty();
        Ok(true)
    }

    /// Entfernt eine Preislinie. Gibt `false`, wenn es die Kennung nicht gibt.
    pub fn remove_price_line(&mut self, id: &str) -> bool {
        let before = self.price_lines.len();
        self.price_lines.retain(|line| line.id != id);
        let removed = self.price_lines.len() != before;
        if removed {
            if self.price_line_drag.as_ref().is_some_and(|d| d.id == id) {
                self.price_line_drag = None;
            }
            self.mark_dirty();
        }
        removed
    }

    /// Entfernt alle Preislinien.
    pub fn clear_price_lines(&mut self) {
        self.price_lines.clear();
        self.price_line_drag = None;
        self.mark_dirty();
    }

    /// y einer Preislinie, wenn sie im Hauptbereich liegt.
    fn price_line_y(&self, line: &PriceLine) -> Option<f64> {
        let y = self.viewport.price_to_y(line.price);
        (y.is_finite() && y >= 0.0 && y <= self.viewport.price_height()).then_some(y)
    }

    /// Die ziehbare Preislinie unter `(x, y)`, die oberste zuerst.
    fn price_line_at(&self, x: f64, y: f64) -> Option<usize> {
        if !self.in_main_area(x, y) {
            return None;
        }
        self.price_lines
            .iter()
            .enumerate()
            .rev()
            .filter(|(_, line)| line.draggable)
            .find(|(_, line)| {
                self.price_line_y(line)
                    .is_some_and(|ly| (ly - y).abs() <= PRICE_LINE_HIT_PX)
            })
            .map(|(index, _)| index)
    }

    /// Linke Maustaste gedrückt: greift eine ziehbare Preislinie. Bei bereitliegendem
    /// Werkzeug gehört der Klick dem Werkzeug. Gibt `true`, wenn die Linie gegriffen ist.
    pub fn price_line_press(&mut self, x: f64, y: f64) -> bool {
        if self.tool_input.armed.is_some() {
            return false;
        }
        let Some(index) = self.price_line_at(x, y) else {
            return false;
        };
        let line = &self.price_lines[index];
        let Some(line_y) = self.price_line_y(line) else {
            return false;
        };
        self.price_line_drag = Some(PriceLineDrag {
            id: line.id.clone(),
            grab_dy: y - line_y,
            moved: false,
        });
        true
    }

    /// Zeiger bewegt. Gibt `true`, solange eine Preislinie gezogen wird. Der Magnet
    /// rastet den Preis auf OHLC-Punkte der Kerzen in der Nähe.
    pub fn price_line_move(&mut self, x: f64, y: f64) -> bool {
        let Some(drag) = &self.price_line_drag else {
            return false;
        };
        let id = drag.id.clone();
        let line_y = (y - drag.grab_dy).clamp(0.0, self.viewport.price_height());
        let time = self.viewport.x_to_time(x);
        let (_, price) = self.snap_point(time, self.viewport.y_to_price(line_y));
        if !price.is_finite() {
            return true;
        }
        let Some(line) = self.price_lines.iter_mut().find(|line| line.id == id) else {
            self.price_line_drag = None;
            return false;
        };
        if line.price != price {
            line.price = price;
            if let Some(drag) = &mut self.price_line_drag {
                drag.moved = true;
            }
            self.push_price_line_event(PriceLineEvent {
                id,
                price,
                phase: PriceLinePhase::Move,
            });
            self.mark_dirty();
        }
        true
    }

    /// Maustaste losgelassen oder Zeiger verlassen: das Ziehen endet. Meldet `End`,
    /// wenn sich die Linie wirklich bewegt hat.
    pub fn price_line_release(&mut self) {
        let Some(drag) = self.price_line_drag.take() else {
            return;
        };
        if drag.moved {
            if let Some(line) = self.price_lines.iter().find(|line| line.id == drag.id) {
                let event = PriceLineEvent {
                    id: drag.id,
                    price: line.price,
                    phase: PriceLinePhase::End,
                };
                self.push_price_line_event(event);
            }
        }
        self.mark_dirty();
    }

    /// Wird gerade eine Preislinie gezogen?
    pub fn price_line_dragging(&self) -> bool {
        self.price_line_drag.is_some()
    }

    fn push_price_line_event(&mut self, event: PriceLineEvent) {
        // Zwei Bewegungen derselben Linie, die niemand dazwischen abgeholt hat, sind
        // eine: nur die letzte zählt.
        if event.phase == PriceLinePhase::Move {
            if let Some(last) = self.price_line_events.last_mut() {
                if last.phase == PriceLinePhase::Move && last.id == event.id {
                    *last = event;
                    return;
                }
            }
        }
        self.price_line_events.push(event);
    }

    /// Holt die Meldungen über gezogene Preislinien ab und leert die Liste.
    pub fn take_price_line_events(&mut self) -> Vec<PriceLineEvent> {
        std::mem::take(&mut self.price_line_events)
    }

    /// Cursor-Form über einer ziehbaren Preislinie, auch während des Ziehens.
    pub fn price_line_cursor(&self, x: f64, y: f64) -> Option<&'static str> {
        if self.price_line_drag.is_some()
            || (self.tool_input.armed.is_none() && self.price_line_at(x, y).is_some())
        {
            return Some("ns-resize");
        }
        None
    }
}

fn check_price_line(line: &PriceLine) -> Result<(), String> {
    if line.id.is_empty() {
        return Err("Eine Preislinie braucht eine Kennung".to_string());
    }
    if !line.price.is_finite() {
        return Err(format!("Preis von {} ist keine endliche Zahl", line.id));
    }
    Ok(())
}

/// Zeichnet die Marker über die Kerzen; im Clip des Hauptbereichs aufzurufen.
pub(crate) fn render_markers(state: &ChartState, renderer: &mut dyn Renderer) {
    if state.markers.is_empty() {
        return;
    }
    let halo = state.options.background_color.with_alpha(0.85);
    let half = MARKER_HALF_PX;
    for p in state.place_markers() {
        let marker = &state.markers[p.index];
        let (x, y, color) = (p.x, p.y, marker.color);
        match marker.shape {
            MarkerShape::ArrowUp => renderer.fill_polygon(
                &[(x, y - half), (x + half, y + half), (x - half, y + half)],
                color,
            ),
            MarkerShape::ArrowDown => renderer.fill_polygon(
                &[(x, y + half), (x - half, y - half), (x + half, y - half)],
                color,
            ),
            MarkerShape::Circle => renderer.draw_circle(x, y, half - 0.5, color),
            MarkerShape::Square => renderer.fill_rect(
                x - half + 0.5,
                y - half + 0.5,
                half * 2.0 - 1.0,
                half * 2.0 - 1.0,
                color,
            ),
        }
        if let Some(text) = marker.text.as_deref().filter(|t| !t.is_empty()) {
            renderer.draw_text_halo(
                text,
                x + half + MARKER_TEXT_GAP_PX,
                y,
                color,
                halo,
                MARKER_FONT_PX,
                TextAlign::Left,
                TextBaseline::Middle,
            );
        }
    }
}

/// Strichelt eine waagrechte Linie von `x0` bis `x1` nach `style`.
pub(crate) fn draw_styled_line(
    renderer: &mut dyn Renderer,
    style: PriceLineStyle,
    y: f64,
    x0: f64,
    x1: f64,
    color: Color,
    line_width: f32,
) {
    let (dash, gap) = match style {
        PriceLineStyle::Solid => {
            renderer.draw_line(x0, y, x1, y, color, line_width);
            return;
        }
        PriceLineStyle::Dashed => (6.0, 4.0),
        PriceLineStyle::Dotted => (1.5, 3.0),
    };
    let mut x = x0;
    while x < x1 {
        renderer.draw_line(x, y, (x + dash).min(x1), y, color, line_width);
        x += dash + gap;
    }
}

/// Zeichnet die Preislinien und ihre Beschriftung; im Clip des Hauptbereichs aufzurufen.
pub(crate) fn render_price_lines(state: &ChartState, renderer: &mut dyn Renderer) {
    let plot_w = state.viewport.plot_width();
    let halo = state.options.background_color.with_alpha(0.85);
    for line in &state.price_lines {
        let Some(y) = state.price_line_y(line) else {
            continue;
        };
        draw_styled_line(
            renderer,
            line.style,
            y,
            0.0,
            plot_w,
            line.color,
            line.width.max(0.5) as f32,
        );
        if let Some(label) = line.label.as_deref().filter(|l| !l.is_empty()) {
            // Über der Linie; am oberen Rand fände der Text dort keinen Platz.
            let above = y > f64::from(LABEL_FONT_PX) + 4.0;
            renderer.draw_text_halo(
                label,
                6.0,
                if above { y - 3.0 } else { y + 3.0 },
                line.color,
                halo,
                LABEL_FONT_PX,
                TextAlign::Left,
                if above {
                    TextBaseline::Bottom
                } else {
                    TextBaseline::Top
                },
            );
        }
    }
}

/// Zeichnet die Marken der Preislinien an der Preisachse. Nach den Achsen: die
/// Marken liegen über der deckenden Achsenspalte.
pub(crate) fn render_price_line_labels(
    state: &ChartState,
    main_height: f64,
    renderer: &mut dyn Renderer,
) {
    if state.price_lines.is_empty() {
        return;
    }
    // Automatisch mindestens zwei Stellen: ein Stop auf 94,36 soll auch in einem
    // ganzzahligen Datensatz nicht als 94 erscheinen.
    let decimals = match state.price_format.decimals {
        Some(decimals) => decimals,
        None => price_label_decimals(state).max(2),
    };
    let width = f64::from(state.viewport.dimensions.width);
    for line in state.price_lines.iter().filter(|line| line.axis_label) {
        let Some(y) = state.price_line_y(line) else {
            continue;
        };
        draw_price_tag(
            renderer,
            width,
            y,
            0.0,
            main_height,
            &super::chart_renderer::number_text(
                state,
                ticks::format_price(line.price, decimals, state.price_format.tick_size),
            ),
            line.color.with_alpha(1.0),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{Candle, Timeframe};

    fn state() -> ChartState {
        let mut state = ChartState::new(800, 400, Timeframe::M5);
        let candles: Vec<_> = (0..50)
            .map(|i| {
                Candle::new(
                    Seconds::new(1_000_000 + i * 300),
                    100.0,
                    105.0,
                    95.0,
                    102.0,
                    10.0,
                )
            })
            .collect();
        state.set_candles(candles);
        state.fit_to_data();
        state
    }

    fn marker(time: i64, position: MarkerPosition) -> Marker {
        Marker {
            time: Seconds::new(time),
            position,
            shape: MarkerShape::Circle,
            color: Color::rgb(255, 0, 0),
            text: None,
            detail: None,
            id: None,
        }
    }

    #[test]
    fn a_time_between_bars_snaps_to_the_bar_containing_it() {
        let mut state = state();
        // 100 s nach dem Beginn der fünften Bar.
        state.set_markers(vec![marker(
            1_000_000 + 4 * 300 + 100,
            MarkerPosition::Above,
        )]);
        let placed = state.place_markers();
        assert_eq!(placed.len(), 1);
        let expected = state.viewport.bar_to_x(4.0);
        assert!((placed[0].x - expected).abs() < 1e-9);
    }

    #[test]
    fn markers_outside_the_data_are_not_placed() {
        let mut state = state();
        state.set_markers(vec![
            marker(1_000_000 - 1, MarkerPosition::Above),
            marker(1_000_000 + 50 * 300, MarkerPosition::Below),
        ]);
        assert!(state.place_markers().is_empty());
    }

    #[test]
    fn markers_on_one_bar_and_side_stack_away_from_the_candle() {
        let mut state = state();
        let t = 1_000_000 + 10 * 300;
        state.set_markers(vec![
            marker(t, MarkerPosition::Above),
            marker(t, MarkerPosition::Above),
            marker(t, MarkerPosition::Below),
            marker(t, MarkerPosition::Below),
        ]);
        let p = state.place_markers();
        assert!(
            (p[0].y - p[1].y - MARKER_STEP_PX).abs() < 1e-9,
            "above stapelt nach oben"
        );
        assert!(
            (p[3].y - p[2].y - MARKER_STEP_PX).abs() < 1e-9,
            "below stapelt nach unten"
        );
        assert!(p[0].y > p[1].y);
    }

    #[test]
    fn a_marker_is_hit_at_its_place_and_not_elsewhere() {
        let mut state = state();
        let mut m = marker(1_000_000 + 10 * 300, MarkerPosition::Above);
        m.id = Some("a".into());
        state.set_markers(vec![m]);
        let p = state.place_markers()[0];
        assert_eq!(state.markers_at(p.x, p.y).len(), 1);
        assert!(state.markers_at(p.x, p.y - 40.0).is_empty());
        assert!(state.markers_at(p.x + 60.0, p.y).is_empty());
    }

    #[test]
    fn the_detail_text_travels_with_the_marker_and_through_json() {
        let mut state = state();
        let mut m = marker(1_000_000 + 10 * 300, MarkerPosition::Above);
        m.detail = Some("EMA 20 kreuzt EMA 50\nER 0.62".into());
        state.set_markers(vec![m]);
        let p = state.place_markers()[0];
        let hit = state.markers_at(p.x, p.y);
        assert_eq!(
            hit[0].detail.as_deref(),
            Some("EMA 20 kreuzt EMA 50\nER 0.62")
        );
        let json = serde_json::to_string(&hit).unwrap();
        assert!(
            json.contains(r#""detail":"EMA 20 kreuzt EMA 50\nER 0.62""#),
            "{json}"
        );
        // Ohne Begründung steht das Feld nicht im JSON.
        let plain = serde_json::to_string(&marker(0, MarkerPosition::At)).unwrap();
        assert!(!plain.contains("detail"));
    }

    #[test]
    fn a_patch_changes_only_the_named_fields() {
        let mut state = state();
        let line = PriceLine {
            id: "stop".into(),
            price: 98.0,
            color: Color::rgb(255, 0, 0),
            style: PriceLineStyle::Dashed,
            width: 1.0,
            label: Some("Stop".into()),
            axis_label: true,
            draggable: true,
        };
        state.set_price_lines(vec![line]).unwrap();
        let patch = serde_json::json!({ "price": 97.5, "label": null });
        assert!(state.update_price_line("stop", &patch).unwrap());
        let line = &state.price_lines[0];
        assert_eq!(line.price, 97.5);
        assert_eq!(line.label, None);
        assert_eq!(line.style, PriceLineStyle::Dashed);
        assert!(line.draggable);
        assert!(!state.update_price_line("missing", &patch).unwrap());
    }

    #[test]
    fn duplicate_or_broken_price_lines_are_rejected_and_nothing_changes() {
        let mut state = state();
        let line = |id: &str, price: f64| PriceLine {
            id: id.into(),
            price,
            color: Color::rgb(0, 0, 0),
            style: PriceLineStyle::Solid,
            width: 1.0,
            label: None,
            axis_label: true,
            draggable: false,
        };
        state.set_price_lines(vec![line("a", 1.0)]).unwrap();
        assert!(state
            .set_price_lines(vec![line("a", 1.0), line("a", 2.0)])
            .is_err());
        assert!(state.set_price_lines(vec![line("b", f64::NAN)]).is_err());
        assert!(state.set_price_lines(vec![line("", 1.0)]).is_err());
        assert_eq!(state.price_lines.len(), 1);
        assert_eq!(state.price_lines[0].id, "a");
    }

    #[test]
    fn colors_round_trip_through_json_as_hex() {
        let json = r##"{"time":5,"position":"above","shape":"arrowUp","color":"#22c55e"}"##;
        let marker: Marker = serde_json::from_str(json).unwrap();
        assert_eq!(marker.color, Color::rgb(0x22, 0xc5, 0x5e));
        assert_eq!(serde_json::to_string(&marker).unwrap(), json);
        assert!(serde_json::from_str::<Marker>(&json.replace("#22c55e", "green")).is_err());
    }
}
