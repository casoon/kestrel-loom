//! Höherer Zeitrahmen als Überlagerung: Kerzen und Marken eines gröberen Zeitrahmens
//! auf dem feineren Chart.
//!
//! Der Kern rechnet selbst: aus den geladenen Kerzen entstehen je Zeitabschnitt des
//! höheren Zeitrahmens (4h, Tag, Woche, Monat) eine Kerze. Die Abschnitte richten sich
//! nach der Ortszeit (`timezone_offset_minutes`): Tage beginnen um Mitternacht, Wochen
//! am Montag wie die Wochenschritte der Zeitachse. Weil nur die Kerzen des Charts in
//! die Rechnung eingehen, ist der letzte Abschnitt unvollständig und wächst mit jeder
//! neuen Bar mit — und in einem Replay (dort kennt der Chart nur die Vergangenheit)
//! gibt es keinen Blick in die Zukunft.
//!
//! Gezeichnet wird nur, was sichtbar ist: die Abschnitte im Ausschnitt plus die
//! beiden letzten für die Marken.
//!
//! - **Kästen**: je Abschnitt ein durchscheinender Kasten über die Spanne von Hoch bis
//!   Tief, darin der Körper (Eröffnung bis Schluss) kräftiger — oder als Umriss.
//! - **Marken**: waagrechte Linien auf Hoch, Tief und Schluss des vorigen und der
//!   Eröffnung des laufenden Abschnitts, ab dessen Beginn bis zum rechten Rand.

use chrono::{DateTime, Datelike, NaiveDate};
use serde::{Deserialize, Serialize};

use super::annotations::{draw_styled_line, PriceLineStyle};
use super::explain::opt_hex;
use super::{Candle, ChartState, Seconds, Timeframe};
use crate::primitives::Color;
use crate::rendering::{Renderer, TextAlign, TextBaseline};

/// Deckkraft der Spanne von Hoch bis Tief.
const RANGE_ALPHA: f32 = 0.07;
/// Deckkraft des Körpers.
const BODY_ALPHA: f32 = 0.16;
/// Deckkraft der Umrisse.
const OUTLINE_ALPHA: f32 = 0.55;
/// Schriftgröße der Markenbeschriftung.
const LEVEL_FONT_PX: f32 = 10.0;

/// Wie die Abschnitte gezeichnet werden.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HtfStyle {
    /// Gefüllte, durchscheinende Kästen.
    #[default]
    Boxes,
    /// Nur Umrisse.
    Outline,
}

/// Eine waagrechte Marke des höheren Zeitrahmens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HtfLevel {
    /// Hoch des vorigen Abschnitts.
    PrevHigh,
    /// Tief des vorigen Abschnitts.
    PrevLow,
    /// Schluss des vorigen Abschnitts.
    PrevClose,
    /// Eröffnung des laufenden Abschnitts.
    Open,
}

/// Die Überlagerung eines höheren Zeitrahmens.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HtfOverlay {
    /// Zeitrahmen der Abschnitte; muss höher sein als der des Charts.
    pub timeframe: Timeframe,
    #[serde(default)]
    pub style: HtfStyle,
    /// Marken; ohne Angabe keine.
    #[serde(default)]
    pub levels: Vec<HtfLevel>,
    /// Eine Farbe für alles. Ohne sie färbt die Richtung (Bull-/Bär-Farbe der Palette)
    /// die Kästen und die Textfarbe die Marken.
    #[serde(default, skip_serializing_if = "Option::is_none", with = "opt_hex")]
    pub color: Option<Color>,
}

/// Eine Kerze des höheren Zeitrahmens aus den Kerzen des Charts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HtfBar {
    /// Beginn des Abschnitts (UTC-Sekunden).
    pub start: Seconds,
    /// Erste und letzte Bar des Charts in diesem Abschnitt.
    pub first: usize,
    pub last: usize,
    pub o: f64,
    pub h: f64,
    pub l: f64,
    pub c: f64,
}

/// Beginn des Abschnitts von `timeframe`, in dem `time` liegt (UTC-Sekunden). Die Grenzen
/// richten sich nach der Ortszeit, `offset_minutes` gegenüber UTC.
pub fn bucket_start(time: Seconds, timeframe: Timeframe, offset_minutes: i32) -> Seconds {
    let offset = i64::from(offset_minutes) * 60;
    let local = time.get().saturating_add(offset);
    let start = match timeframe {
        // Der 1. 1. 1970 war ein Donnerstag; drei Tage weiter beginnt die Woche montags.
        Timeframe::W1 => {
            let week = 7 * 86_400;
            (local + 3 * 86_400).div_euclid(week) * week - 3 * 86_400
        }
        Timeframe::MN1 => match DateTime::from_timestamp(local, 0) {
            Some(dt) => NaiveDate::from_ymd_opt(dt.year(), dt.month(), 1)
                .and_then(|day| day.and_hms_opt(0, 0, 0))
                .map_or(local, |first| first.and_utc().timestamp()),
            None => local,
        },
        other => {
            let span = other.duration_secs();
            local.div_euclid(span) * span
        }
    };
    Seconds::new(start - offset)
}

/// Fasst `candles[from..to]` zu Abschnitten zusammen; die Indizes der Ergebnisse zählen
/// im ganzen Kerzensatz (`from` und mehr).
fn aggregate(
    candles: &[Candle],
    from: usize,
    to: usize,
    timeframe: Timeframe,
    offset_minutes: i32,
) -> Vec<HtfBar> {
    let mut bars: Vec<HtfBar> = Vec::new();
    for (i, candle) in candles[from..to].iter().enumerate() {
        let index = from + i;
        let start = bucket_start(candle.time, timeframe, offset_minutes);
        match bars.last_mut() {
            Some(bar) if bar.start == start => {
                bar.last = index;
                bar.h = bar.h.max(candle.h);
                bar.l = bar.l.min(candle.l);
                bar.c = candle.c;
            }
            _ => bars.push(HtfBar {
                start,
                first: index,
                last: index,
                o: candle.o,
                h: candle.h,
                l: candle.l,
                c: candle.c,
            }),
        }
    }
    bars
}

/// Erste Bar des Abschnitts, der bei `start` beginnt.
fn first_bar_from(candles: &[Candle], start: Seconds) -> usize {
    candles.partition_point(|c| c.time < start)
}

/// Alle Abschnitte des Kerzensatzes, älteste zuerst. Der letzte ist unvollständig, solange
/// die Daten nicht an seiner Grenze enden.
pub fn htf_bars(candles: &[Candle], timeframe: Timeframe, offset_minutes: i32) -> Vec<HtfBar> {
    aggregate(candles, 0, candles.len(), timeframe, offset_minutes)
}

/// Der vorige und der laufende (letzte) Abschnitt. Rechnet nur über deren Bars.
pub fn htf_tail(
    candles: &[Candle],
    timeframe: Timeframe,
    offset_minutes: i32,
) -> (Option<HtfBar>, Option<HtfBar>) {
    let Some(last) = candles.last() else {
        return (None, None);
    };
    let current_start = bucket_start(last.time, timeframe, offset_minutes);
    let current_first = first_bar_from(candles, current_start);
    let current = aggregate(
        candles,
        current_first,
        candles.len(),
        timeframe,
        offset_minutes,
    )
    .pop();
    let previous = current_first.checked_sub(1).and_then(|before| {
        let start = bucket_start(candles[before].time, timeframe, offset_minutes);
        let first = first_bar_from(candles, start);
        aggregate(candles, first, current_first, timeframe, offset_minutes).pop()
    });
    (previous, current)
}

/// Die Abschnitte, die die Bars `first..last` berühren — an den Rändern ganz, also auch
/// mit den Bars außerhalb des Ausschnitts.
fn htf_window(
    candles: &[Candle],
    first: usize,
    last: usize,
    timeframe: Timeframe,
    offset_minutes: i32,
) -> Vec<HtfBar> {
    if first >= last || last > candles.len() {
        return Vec::new();
    }
    let from = first_bar_from(
        candles,
        bucket_start(candles[first].time, timeframe, offset_minutes),
    );
    let end_start = bucket_start(candles[last - 1].time, timeframe, offset_minutes);
    let mut to = last;
    while to < candles.len()
        && bucket_start(candles[to].time, timeframe, offset_minutes) == end_start
    {
        to += 1;
    }
    aggregate(candles, from, to, timeframe, offset_minutes)
}

impl HtfOverlay {
    /// Beschriftung einer Marke: `PDH`, `PWL`, `D open` … nach dem Zeitrahmen.
    pub fn level_label(&self, level: HtfLevel) -> String {
        let unit = match self.timeframe {
            Timeframe::D1 => Some('D'),
            Timeframe::W1 => Some('W'),
            Timeframe::MN1 => Some('M'),
            _ => None,
        };
        let name = self.timeframe.as_str();
        match (level, unit) {
            (HtfLevel::Open, Some(u)) => format!("{u} open"),
            (HtfLevel::Open, None) => format!("{name} open"),
            (level, Some(u)) => format!("P{u}{}", level_letter(level)),
            (level, None) => format!("P{name} {}", level_letter(level)),
        }
    }
}

fn level_letter(level: HtfLevel) -> char {
    match level {
        HtfLevel::PrevHigh => 'H',
        HtfLevel::PrevLow => 'L',
        HtfLevel::PrevClose => 'C',
        HtfLevel::Open => 'O',
    }
}

impl ChartState {
    /// Setzt oder entfernt die Überlagerung eines höheren Zeitrahmens. Der Zeitrahmen muss
    /// höher sein als der des Charts; sonst ein Fehler und alles bleibt, wie es war.
    pub fn set_htf(&mut self, overlay: Option<HtfOverlay>) -> Result<(), String> {
        if let Some(overlay) = &overlay {
            if overlay.timeframe.duration_secs() <= self.timeframe.duration_secs() {
                return Err(format!(
                    "Der Zeitrahmen {} ist nicht höher als der des Charts ({})",
                    overlay.timeframe.as_str(),
                    self.timeframe.as_str()
                ));
            }
        }
        self.htf = overlay;
        self.mark_dirty();
        Ok(())
    }

    /// Die Überlagerung des höheren Zeitrahmens, falls gesetzt.
    pub fn htf(&self) -> Option<&HtfOverlay> {
        self.htf.as_ref()
    }
}

/// Zeichnet die Kästen im Clip des Preischarts, hinter den Kerzen und vor den Bändern.
pub(crate) fn render_htf_boxes(state: &ChartState, renderer: &mut dyn Renderer) {
    let Some(overlay) = &state.htf else {
        return;
    };
    let vp = &state.viewport;
    if vp.bar_count() == 0 {
        return;
    }
    let (first, last) = state.visible_bar_range();
    let bars = htf_window(
        state.candles(),
        first,
        last,
        overlay.timeframe,
        vp.timezone_offset_minutes,
    );
    let plot_w = vp.plot_width();
    for bar in &bars {
        // Wie die Bänder: von der linken Kante der ersten bis zur rechten der letzten Bar,
        // mit einem halben Pixel Luft, damit sich Nachbarn abzeichnen.
        let x0 = (vp.bar_to_x(bar.first as f64 - 0.5) + 0.5).max(0.0);
        let x1 = (vp.bar_to_x(bar.last as f64 + 0.5) - 0.5).min(plot_w);
        let (top, bottom) = (vp.price_to_y(bar.h), vp.price_to_y(bar.l));
        if !(x0.is_finite() && x1.is_finite() && top.is_finite() && bottom.is_finite()) || x1 <= x0
        {
            continue;
        }
        let color = overlay.color.unwrap_or(if bar.c >= bar.o {
            state.options.bullish_color
        } else {
            state.options.bearish_color
        });
        let (body_top, body_bottom) = {
            let (a, b) = (vp.price_to_y(bar.o), vp.price_to_y(bar.c));
            (a.min(b), a.max(b))
        };
        let body_h = (body_bottom - body_top).max(1.0);
        match overlay.style {
            HtfStyle::Boxes => {
                renderer.fill_rect(
                    x0,
                    top,
                    x1 - x0,
                    (bottom - top).max(1.0),
                    color.with_alpha(RANGE_ALPHA),
                );
                renderer.fill_rect(x0, body_top, x1 - x0, body_h, color.with_alpha(BODY_ALPHA));
            }
            HtfStyle::Outline => {
                renderer.stroke_rect(
                    x0,
                    top,
                    x1 - x0,
                    (bottom - top).max(1.0),
                    color.with_alpha(OUTLINE_ALPHA * 0.6),
                    1.0,
                );
                renderer.stroke_rect(
                    x0,
                    body_top,
                    x1 - x0,
                    body_h,
                    color.with_alpha(OUTLINE_ALPHA),
                    1.0,
                );
            }
        }
    }
}

/// Zeichnet die Marken über den Kerzen, im Clip des Preischarts.
pub(crate) fn render_htf_levels(state: &ChartState, renderer: &mut dyn Renderer) {
    let Some(overlay) = state.htf.as_ref().filter(|o| !o.levels.is_empty()) else {
        return;
    };
    let vp = &state.viewport;
    if vp.bar_count() == 0 {
        return;
    }
    let (previous, current) = htf_tail(
        state.candles(),
        overlay.timeframe,
        vp.timezone_offset_minutes,
    );
    let Some(current) = current else {
        return;
    };
    let plot_w = vp.plot_width();
    let x0 = vp.bar_to_x(current.first as f64 - 0.5).max(0.0);
    if !x0.is_finite() || x0 >= plot_w {
        return;
    }
    let color = overlay
        .color
        .unwrap_or_else(|| state.options.text_color.with_alpha(0.7));
    let halo = state.options.background_color.with_alpha(0.85);
    for level in &overlay.levels {
        let price = match level {
            HtfLevel::PrevHigh => previous.map(|p| p.h),
            HtfLevel::PrevLow => previous.map(|p| p.l),
            HtfLevel::PrevClose => previous.map(|p| p.c),
            HtfLevel::Open => Some(current.o),
        };
        let Some(y) = price
            .map(|p| vp.price_to_y(p))
            .filter(|y| y.is_finite() && *y >= 0.0 && *y <= vp.price_height())
        else {
            continue;
        };
        let style = if *level == HtfLevel::Open {
            PriceLineStyle::Dotted
        } else {
            PriceLineStyle::Dashed
        };
        draw_styled_line(renderer, style, y, x0, plot_w, color, 1.0);
        // Rechts über der Linie; die Beschriftung der Preislinien steht links.
        let above = y > f64::from(LEVEL_FONT_PX) + 4.0;
        renderer.draw_text_halo(
            &overlay.level_label(*level),
            plot_w - 4.0,
            if above { y - 2.0 } else { y + 2.0 },
            color,
            halo,
            LEVEL_FONT_PX,
            TextAlign::Right,
            if above {
                TextBaseline::Bottom
            } else {
                TextBaseline::Top
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Montag, 1. 1. 2024, 00:00 UTC.
    const MONDAY: i64 = 1_704_067_200;

    fn candle(time: i64, o: f64, h: f64, l: f64, c: f64) -> Candle {
        Candle {
            time: Seconds::new(time),
            o,
            h,
            l,
            c,
            v: 1.0,
        }
    }

    /// Stündliche Kerzen ab `start`, Preis steigt um 1 je Stunde (o = i, c = i + 1).
    fn hourly(start: i64, count: usize) -> Vec<Candle> {
        (0..count)
            .map(|i| {
                let p = i as f64;
                candle(start + i as i64 * 3600, p, p + 1.5, p - 0.5, p + 1.0)
            })
            .collect()
    }

    #[test]
    fn four_hour_buckets_start_on_multiples_of_four_hours() {
        let candles = hourly(MONDAY + 3600, 10); // 01:00 … 10:00
        let bars = htf_bars(&candles, Timeframe::H4, 0);
        let starts: Vec<i64> = bars.iter().map(|b| b.start.get() - MONDAY).collect();
        assert_eq!(starts, vec![0, 4 * 3600, 8 * 3600]);
        assert_eq!((bars[0].first, bars[0].last), (0, 2));
        assert_eq!((bars[1].first, bars[1].last), (3, 6));
        // Eröffnung der ersten, Schluss der letzten Bar; Hoch und Tief über alle.
        assert_eq!((bars[1].o, bars[1].c), (3.0, 7.0));
        assert_eq!((bars[1].h, bars[1].l), (7.5, 2.5));
    }

    #[test]
    fn daily_buckets_break_at_local_midnight() {
        let candles = hourly(MONDAY, 48);
        let utc = htf_bars(&candles, Timeframe::D1, 0);
        assert_eq!(utc.len(), 2);
        assert_eq!(utc[1].first, 24);
        // +02:00: Mitternacht Ortszeit ist 22:00 UTC; der erste Abschnitt endet nach Bar 1.
        let local = htf_bars(&candles, Timeframe::D1, 120);
        assert_eq!(local.len(), 3);
        assert_eq!(local[0].start.get(), MONDAY - 2 * 3600);
        assert_eq!((local[0].first, local[0].last), (0, 21));
        assert_eq!(local[1].first, 22);
        // −05:00: der Tag beginnt um 05:00 UTC.
        let west = htf_bars(&candles, Timeframe::D1, -300);
        assert_eq!(west[1].start.get(), MONDAY + 5 * 3600);
        assert_eq!(west[1].first, 5);
    }

    #[test]
    fn weeks_start_on_monday_and_follow_the_timezone() {
        // Ab Samstag, 6. 1. 2024: das Wochenende gehört zur alten, der Montag zur neuen Woche.
        let candles = hourly(MONDAY + 5 * 86_400, 72);
        let bars = htf_bars(&candles, Timeframe::W1, 0);
        assert_eq!(bars.len(), 2);
        assert_eq!(bars[0].start.get(), MONDAY);
        assert_eq!(bars[1].start.get(), MONDAY + 7 * 86_400);
        assert_eq!(bars[1].first, 48);
        // +60 Minuten: die Woche beginnt eine Stunde früher in UTC.
        let local = htf_bars(&candles, Timeframe::W1, 60);
        assert_eq!(local[1].start.get(), MONDAY + 7 * 86_400 - 3600);
        assert_eq!(local[1].first, 47);
    }

    #[test]
    fn months_follow_the_calendar() {
        // 31. 1. 2024 00:00 bis 2. 2.: Januar hat 31 Tage, der Februar beginnt am 1. 2.
        let start = MONDAY + 30 * 86_400;
        let candles = hourly(start, 72);
        let bars = htf_bars(&candles, Timeframe::MN1, 0);
        assert_eq!(bars.len(), 2);
        assert_eq!(bars[1].start.get(), MONDAY + 31 * 86_400);
        assert_eq!(bars[1].first, 24);
    }

    #[test]
    fn the_current_bucket_is_partial_and_grows_with_new_bars() {
        let mut candles = hourly(MONDAY, 26); // Tag 2 hat bisher zwei Bars (24, 25)
        let (previous, current) = htf_tail(&candles, Timeframe::D1, 0);
        let (previous, current) = (previous.unwrap(), current.unwrap());
        assert_eq!((previous.first, previous.last), (0, 23));
        assert_eq!((current.first, current.last), (24, 25));
        assert_eq!(current.o, 24.0);
        assert_eq!(current.c, 26.0);

        // Eine neue Bar mit neuem Hoch: der laufende Abschnitt wächst, der vorige bleibt.
        candles.push(candle(MONDAY + 26 * 3600, 26.0, 99.0, 25.0, 27.0));
        let (previous_after, current_after) = htf_tail(&candles, Timeframe::D1, 0);
        let current_after = current_after.unwrap();
        assert_eq!(previous_after.unwrap(), previous);
        assert_eq!(current_after.last, 26);
        assert_eq!((current_after.h, current_after.c), (99.0, 27.0));
        assert_eq!(current_after.o, 24.0);

        // Die Bar, die den Tag wechselt, macht einen neuen laufenden Abschnitt auf.
        candles.extend(hourly(MONDAY + 48 * 3600, 1));
        let (previous_next, current_next) = htf_tail(&candles, Timeframe::D1, 0);
        assert_eq!(previous_next.unwrap().first, 24);
        assert_eq!(current_next.unwrap().first, candles.len() - 1);
    }

    #[test]
    fn without_a_previous_bucket_only_the_current_exists() {
        let candles = hourly(MONDAY, 5);
        let (previous, current) = htf_tail(&candles, Timeframe::D1, 0);
        assert!(previous.is_none());
        assert_eq!(current.unwrap().last, 4);
        assert_eq!(htf_tail(&[], Timeframe::D1, 0), (None, None));
    }

    #[test]
    fn a_window_extends_to_the_whole_buckets_it_touches() {
        let candles = hourly(MONDAY, 72);
        // Bars 30..40 liegen im zweiten Tag (24..=47): der Abschnitt kommt vollständig.
        let bars = htf_window(&candles, 30, 40, Timeframe::D1, 0);
        assert_eq!(bars.len(), 1);
        assert_eq!((bars[0].first, bars[0].last), (24, 47));
        let bars = htf_window(&candles, 20, 50, Timeframe::D1, 0);
        assert_eq!(bars.len(), 3);
        assert!(htf_window(&candles, 5, 5, Timeframe::D1, 0).is_empty());
    }

    fn state(bars: usize, timeframe: Timeframe) -> ChartState {
        let mut state = ChartState::new(800, 400, timeframe);
        state.set_candles(hourly(MONDAY, bars));
        state
    }

    fn overlay(timeframe: Timeframe) -> HtfOverlay {
        HtfOverlay {
            timeframe,
            style: HtfStyle::Boxes,
            levels: vec![HtfLevel::PrevHigh, HtfLevel::Open],
            color: None,
        }
    }

    #[test]
    fn a_timeframe_that_is_not_higher_is_refused() {
        let mut state = state(10, Timeframe::H1);
        assert!(state.set_htf(Some(overlay(Timeframe::H1))).is_err());
        assert!(state.set_htf(Some(overlay(Timeframe::M15))).is_err());
        assert!(state.htf().is_none());
        state.set_htf(Some(overlay(Timeframe::H4))).unwrap();
        // Ein misslungenes Setzen lässt die bestehende Überlagerung unberührt.
        assert!(state.set_htf(Some(overlay(Timeframe::M5))).is_err());
        assert_eq!(state.htf().unwrap().timeframe, Timeframe::H4);
        state.set_htf(None).unwrap();
        assert!(state.htf().is_none());
    }

    #[test]
    fn a_replay_sees_only_the_visible_bars() {
        let mut state = state(72, Timeframe::H1);
        state.set_htf(Some(overlay(Timeframe::D1))).unwrap();
        state
            .replay_start(Seconds::new(MONDAY + 30 * 3600))
            .unwrap();
        let (previous, current) = htf_tail(
            state.candles(),
            Timeframe::D1,
            state.viewport.timezone_offset_minutes,
        );
        let current = current.unwrap();
        // Tag 2 reicht bis Bar 30; nichts von Bar 31 an ist im Hoch.
        assert_eq!(current.last, 30);
        assert_eq!(current.h, 30.0 + 1.5);
        assert_eq!(previous.unwrap().last, 23);
        state.replay_step(1).unwrap();
        let (_, current) = htf_tail(
            state.candles(),
            Timeframe::D1,
            state.viewport.timezone_offset_minutes,
        );
        assert_eq!(current.unwrap().h, 31.0 + 1.5);
        state.replay_back(5).unwrap();
        let (_, current) = htf_tail(
            state.candles(),
            Timeframe::D1,
            state.viewport.timezone_offset_minutes,
        );
        assert_eq!(current.unwrap().last, 26);
    }

    #[test]
    fn labels_follow_the_timeframe() {
        let label = |tf, level| overlay(tf).level_label(level);
        assert_eq!(label(Timeframe::D1, HtfLevel::PrevHigh), "PDH");
        assert_eq!(label(Timeframe::D1, HtfLevel::PrevClose), "PDC");
        assert_eq!(label(Timeframe::W1, HtfLevel::PrevLow), "PWL");
        assert_eq!(label(Timeframe::W1, HtfLevel::Open), "W open");
        assert_eq!(label(Timeframe::H4, HtfLevel::PrevHigh), "P4h H");
        assert_eq!(label(Timeframe::H4, HtfLevel::Open), "4h open");
    }

    #[test]
    fn json_round_trips_and_rejects_unknown_fields() {
        let json = r##"{"timeframe":"4h","style":"outline","levels":["prevHigh","open"],"color":"#ff8800"}"##;
        let parsed: HtfOverlay = serde_json::from_str(json).unwrap();
        assert_eq!(parsed.timeframe, Timeframe::H4);
        assert_eq!(parsed.style, HtfStyle::Outline);
        assert_eq!(parsed.levels, vec![HtfLevel::PrevHigh, HtfLevel::Open]);
        assert_eq!(serde_json::to_string(&parsed).unwrap(), json);
        let minimal: HtfOverlay = serde_json::from_str(r#"{"timeframe":"1d"}"#).unwrap();
        assert_eq!(minimal.style, HtfStyle::Boxes);
        assert!(minimal.levels.is_empty());
        assert!(serde_json::from_str::<HtfOverlay>(r#"{"timeframe":"1d","x":1}"#).is_err());
        assert!(serde_json::from_str::<HtfOverlay>(r#"{"timeframe":"7d"}"#).is_err());
    }
}
