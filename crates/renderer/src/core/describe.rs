//! Der Chart als Text: Zusammenfassung und Datentabelle des sichtbaren Ausschnitts.
//!
//! Für Screenreader und alles, was ein Bild nicht lesen kann. Beides wird aus dem
//! Zustand gerechnet (Kerzen, Viewport, Indikatoren, Marker, Preislinien), nicht aus
//! dem DOM, und ist deterministisch: derselbe Zustand ergibt denselben Text. Die
//! Einbettung ruft es, wenn die Ansicht zur Ruhe gekommen ist — nie je Frame.

use super::chart_renderer::price_label_decimals;
use super::indicators::IndicatorPlacement;
use super::time_axis::crosshair_label;
use super::{Candle, ChartState, IndicatorPane, Seconds};
use crate::utils::ticks;

/// Sprache der Texte.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Lang {
    #[default]
    En,
    De,
}

impl Lang {
    /// `en` oder `de` (auch `en-US`, `de-AT`, …); sonst `None`.
    pub fn parse(tag: &str) -> Option<Self> {
        match tag.trim().to_ascii_lowercase().split(['-', '_']).next()? {
            "en" => Some(Lang::En),
            "de" => Some(Lang::De),
            _ => None,
        }
    }
}

/// Wie ausführlich beschrieben wird.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Detail {
    /// Alle Angaben.
    #[default]
    Full,
    /// Eine Zeile: Instrument, Zeitrahmen, Schlusskurs, Änderung, Trend.
    Short,
}

/// Verlauf des sichtbaren Ausschnitts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Direction {
    Up,
    Down,
    Sideways,
}

/// Unterhalb dieser relativen Änderung über den Ausschnitt gilt der Verlauf als seitwärts.
const SIDEWAYS_BELOW: f64 = 0.005;

/// Richtung nach der Steigung einer Regressionsgeraden durch die Schlusskurse: die
/// Änderung der Geraden über den Ausschnitt, bezogen auf den mittleren Kurs.
fn direction(candles: &[Candle]) -> Direction {
    let n = candles.len();
    if n < 3 {
        return Direction::Sideways;
    }
    let nf = n as f64;
    let mean_x = (nf - 1.0) / 2.0;
    let mean_y = candles.iter().map(|c| c.c).sum::<f64>() / nf;
    let (mut num, mut den) = (0.0, 0.0);
    for (i, c) in candles.iter().enumerate() {
        let dx = i as f64 - mean_x;
        num += dx * (c.c - mean_y);
        den += dx * dx;
    }
    if den == 0.0 || mean_y == 0.0 {
        return Direction::Sideways;
    }
    let change = num / den * (nf - 1.0) / mean_y.abs();
    if change > SIDEWAYS_BELOW {
        Direction::Up
    } else if change < -SIDEWAYS_BELOW {
        Direction::Down
    } else {
        Direction::Sideways
    }
}

fn fmt_time(state: &ChartState, time: Seconds) -> String {
    let with_time = state.timeframe.duration_secs() < 86_400;
    crosshair_label(time, state.viewport.timezone_offset_minutes, with_time)
}

/// Zahl für die Sprache: im Deutschen mit Komma.
fn localize(text: String, lang: Lang) -> String {
    match lang {
        Lang::En => text,
        Lang::De => text.replace('.', ","),
    }
}

fn price(state: &ChartState, value: f64, lang: Lang) -> String {
    localize(
        ticks::format_price(
            value,
            price_label_decimals(state),
            state.price_format.tick_size,
        ),
        lang,
    )
}

fn signed_percent(value: f64, lang: Lang) -> String {
    let text = format!("{:+.2}%", value).replace('-', "\u{2212}");
    localize(text, lang)
}

/// Bezeichnung einer Indikator-Instanz: `ema(20)`, `macd(9,12,26)` — Parameter nach
/// Name sortiert, damit der Text stabil bleibt.
fn indicator_label(pane: &IndicatorPane) -> String {
    let params = pane.series.params();
    if params.is_empty() {
        return pane.indicator_id.clone();
    }
    let mut keys: Vec<&String> = params.keys().collect();
    keys.sort();
    let values: Vec<String> = keys.iter().map(|k| trim_number(params[*k])).collect();
    format!("{}({})", pane.indicator_id, values.join(","))
}

fn trim_number(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e15 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

/// Wert einer Indikatorlinie: Overlays auf der Skala des Preises, Pane-Indikatoren
/// mit zwei Stellen.
fn indicator_value(state: &ChartState, pane: &IndicatorPane, value: f64, lang: Lang) -> String {
    let decimals = if pane.placement() == IndicatorPlacement::Pane {
        2
    } else {
        price_label_decimals(state).max(2)
    };
    localize(ticks::format_price(value, decimals, None), lang)
}

/// Kurzfassung für ein `aria-label` oder eine Überschrift.
fn short(state: &ChartState, instrument: Option<&str>, lang: Lang) -> String {
    let candles = state.visible_candles();
    let tf = state.timeframe.as_str();
    let head = match instrument {
        Some(name) if !name.is_empty() => format!("{name} {tf}"),
        _ => format!("Chart {tf}"),
    };
    let (Some(first), Some(last)) = (candles.first(), candles.last()) else {
        return match lang {
            Lang::En => format!("{head}: no data"),
            Lang::De => format!("{head}: keine Daten"),
        };
    };
    let change = percent_change(first, last);
    let trend = trend_word(direction(candles), lang);
    match lang {
        Lang::En => format!(
            "{head}: close {}, {}, {trend}, {} bars",
            price(state, last.c, lang),
            signed_percent(change, lang),
            candles.len()
        ),
        Lang::De => format!(
            "{head}: Schlusskurs {}, {}, {trend}, {} Bars",
            price(state, last.c, lang),
            signed_percent(change, lang),
            candles.len()
        ),
    }
}

fn percent_change(first: &Candle, last: &Candle) -> f64 {
    if first.o == 0.0 {
        0.0
    } else {
        (last.c - first.o) / first.o * 100.0
    }
}

fn trend_word(direction: Direction, lang: Lang) -> &'static str {
    match (direction, lang) {
        (Direction::Up, Lang::En) => "trending up",
        (Direction::Down, Lang::En) => "trending down",
        (Direction::Sideways, Lang::En) => "moving sideways",
        (Direction::Up, Lang::De) => "Trend aufwärts",
        (Direction::Down, Lang::De) => "Trend abwärts",
        (Direction::Sideways, Lang::De) => "seitwärts",
    }
}

/// Text zum sichtbaren Ausschnitt. `instrument` ist der Name des Instruments, soweit
/// die Einbettung ihn kennt; der Chart selbst kennt nur den Zeitrahmen.
///
/// Die Indikatorwerte stammen von der letzten sichtbaren Bar — die Indikatoren müssen
/// bis dahin gerechnet sein (`update_indicator_panes`).
pub fn describe_chart(
    state: &ChartState,
    panes: &[IndicatorPane],
    instrument: Option<&str>,
    lang: Lang,
    detail: Detail,
) -> String {
    if detail == Detail::Short {
        return short(state, instrument, lang);
    }
    let candles = state.visible_candles();
    let tf = state.timeframe.as_str();
    let name = instrument.filter(|n| !n.is_empty());
    let (Some(first), Some(last)) = (candles.first(), candles.last()) else {
        return match (lang, name) {
            (Lang::En, Some(n)) => format!("{n}, {tf} chart: no data in view."),
            (Lang::En, None) => format!("Chart, {tf}: no data in view."),
            (Lang::De, Some(n)) => format!("{n}, Chart {tf}: keine Daten im Ausschnitt."),
            (Lang::De, None) => format!("Chart {tf}: keine Daten im Ausschnitt."),
        };
    };

    // Höchster und tiefster Kurs; bei Gleichstand gilt die frühere Bar.
    let mut high = first;
    let mut low = first;
    for c in candles {
        if c.h > high.h {
            high = c;
        }
        if c.l < low.l {
            low = c;
        }
    }
    let change = percent_change(first, last);
    let trend = trend_word(direction(candles), lang);
    let bars = candles.len();
    let from = fmt_time(state, first.time);
    let to = fmt_time(state, last.time);

    let mut parts: Vec<String> = Vec::new();
    match lang {
        Lang::En => {
            let title = match name {
                Some(n) => format!("{n}, {tf} chart"),
                None => format!("Chart, {tf}"),
            };
            parts.push(format!("{title}: {bars} bars from {from} to {to}."));
            parts.push(format!(
                "Open {}, close {}, change {}, {trend}.",
                price(state, first.o, lang),
                price(state, last.c, lang),
                signed_percent(change, lang)
            ));
            parts.push(format!(
                "High {} at {}, low {} at {}.",
                price(state, high.h, lang),
                fmt_time(state, high.time),
                price(state, low.l, lang),
                fmt_time(state, low.time)
            ));
        }
        Lang::De => {
            let title = match name {
                Some(n) => format!("{n}, Chart {tf}"),
                None => format!("Chart {tf}"),
            };
            parts.push(format!("{title}: {bars} Bars von {from} bis {to}."));
            parts.push(format!(
                "Eröffnung {}, Schluss {}, Veränderung {}, {trend}.",
                price(state, first.o, lang),
                price(state, last.c, lang),
                signed_percent(change, lang)
            ));
            parts.push(format!(
                "Hoch {} am {}, Tief {} am {}.",
                price(state, high.h, lang),
                fmt_time(state, high.time),
                price(state, low.l, lang),
                fmt_time(state, low.time)
            ));
        }
    }

    // Indikatoren an der letzten sichtbaren Bar.
    let mut indicators: Vec<String> = Vec::new();
    for pane in panes.iter().filter(|pane| pane.is_visible()) {
        let lines = pane.values_at(state, panes, last.time);
        let shown: Vec<String> = lines
            .iter()
            .filter_map(|line| {
                let value = indicator_value(state, pane, line.value?, lang);
                Some(if lines.len() == 1 {
                    value
                } else {
                    format!("{} {}", line.label, value)
                })
            })
            .collect();
        if !shown.is_empty() {
            indicators.push(format!("{} {}", indicator_label(pane), shown.join(", ")));
        }
    }
    if !indicators.is_empty() {
        let list = indicators.join("; ");
        parts.push(match lang {
            Lang::En => format!("Indicators at the last bar: {list}."),
            Lang::De => format!("Indikatoren an der letzten Bar: {list}."),
        });
    }

    // Preislinien im Preisbereich, Marker an sichtbaren Bars.
    let (lo, hi) = (state.viewport.price.min, state.viewport.price.max);
    let lines_in_view = state
        .price_lines
        .iter()
        .filter(|l| l.price >= lo && l.price <= hi)
        .count();
    let (vis_first, vis_end) = state.visible_bar_range();
    let markers_in_view = state
        .markers
        .iter()
        .filter(|m| {
            state
                .viewport
                .bar_index()
                .containing_index(m.time)
                .is_some_and(|i| i >= vis_first && i < vis_end)
        })
        .count();
    if lines_in_view > 0 || markers_in_view > 0 {
        parts.push(match lang {
            Lang::En => format!(
                "In view: {lines_in_view} price {}, {markers_in_view} {}.",
                if lines_in_view == 1 { "line" } else { "lines" },
                if markers_in_view == 1 {
                    "marker"
                } else {
                    "markers"
                }
            ),
            Lang::De => format!(
                "Im Ausschnitt: {lines_in_view} {}, {markers_in_view} {}.",
                if lines_in_view == 1 {
                    "Preislinie"
                } else {
                    "Preislinien"
                },
                "Marker"
            ),
        });
    }
    parts.join(" ")
}

/// Die Bars des Ausschnitts als Tabelle, für eine HTML-Tabelle als Alternative zum Bild.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct DataTable {
    /// Spaltenköpfe: Zeit, Eröffnung, Hoch, Tief, Schluss, Volumen, dann eine Spalte je
    /// Indikatorlinie.
    pub columns: Vec<String>,
    /// Eine Zeile je Bar, älteste zuerst; Zellen sind fertig formatierter Text.
    pub rows: Vec<Vec<String>>,
    /// Zahl der sichtbaren Bars, auch der nicht ausgegebenen.
    pub total: usize,
    /// `true`, wenn `rows` nur die jüngsten `maxRows` der sichtbaren Bars enthält.
    pub truncated: bool,
}

/// Tabelle der sichtbaren Bars; bei mehr als `max_rows` die jüngsten `max_rows`.
pub fn data_table(
    state: &ChartState,
    panes: &[IndicatorPane],
    max_rows: usize,
    lang: Lang,
) -> DataTable {
    let candles = state.visible_candles();
    let total = candles.len();
    let shown = &candles[total.saturating_sub(max_rows)..];

    let mut columns: Vec<String> = match lang {
        Lang::En => ["Time", "Open", "High", "Low", "Close", "Volume"],
        Lang::De => ["Zeit", "Eröffnung", "Hoch", "Tief", "Schluss", "Volumen"],
    }
    .iter()
    .map(|s| s.to_string())
    .collect();
    // Eine Spalte je Linie; die Reihenfolge der Linien ist je Indikator fest.
    for pane in panes.iter().filter(|pane| pane.is_visible()) {
        let label = indicator_label(pane);
        let lines: Vec<&'static str> = pane.series.lines().map(|l| l.label).collect();
        for line in &lines {
            columns.push(if lines.len() == 1 {
                label.clone()
            } else {
                format!("{label} {line}")
            });
        }
    }

    let rows = shown
        .iter()
        .map(|c| {
            let mut row = vec![
                fmt_time(state, c.time),
                price(state, c.o, lang),
                price(state, c.h, lang),
                price(state, c.l, lang),
                price(state, c.c, lang),
                localize(trim_volume(c.v), lang),
            ];
            for pane in panes.iter().filter(|pane| pane.is_visible()) {
                for line in pane.values_at(state, panes, c.time) {
                    row.push(match line.value {
                        Some(v) => indicator_value(state, pane, v, lang),
                        None => String::new(),
                    });
                }
            }
            row
        })
        .collect();

    DataTable {
        columns,
        rows,
        total,
        truncated: shown.len() < total,
    }
}

fn trim_volume(volume: f64) -> String {
    if volume.fract() == 0.0 && volume.abs() < 1e15 {
        format!("{}", volume as i64)
    } else {
        format!("{volume:.2}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{
        update_indicator_panes, Marker, MarkerPosition, MarkerShape, PriceLine, PriceLineStyle,
        Timeframe,
    };
    use crate::primitives::Color;
    use std::collections::HashMap;

    /// 2026-09-11 08:00 UTC.
    const T0: i64 = 1_789_113_600;

    fn series(closes: &[f64]) -> Vec<Candle> {
        closes
            .iter()
            .enumerate()
            .map(|(i, &c)| {
                let open = if i == 0 { c } else { closes[i - 1] };
                Candle::new(
                    Seconds::new(T0 + i as i64 * 300),
                    open,
                    open.max(c) + 0.5,
                    open.min(c) - 0.5,
                    c,
                    10.0 + i as f64,
                )
            })
            .collect()
    }

    fn chart(closes: &[f64]) -> ChartState {
        let mut state = ChartState::new(800, 400, Timeframe::M5);
        state.set_candles(series(closes));
        state.fit_to_data();
        state
    }

    fn rising() -> Vec<f64> {
        (0..20).map(|i| 100.0 + i as f64).collect()
    }

    #[test]
    fn an_uptrend_reads_in_english() {
        let state = chart(&rising());
        let text = describe_chart(&state, &[], Some("BTC/USD"), Lang::En, Detail::Full);
        assert_eq!(
            text,
            "BTC/USD, 5m chart: 20 bars from 2026-09-11 08:00 to 2026-09-11 09:35. \
             Open 100.0, close 119.0, change +19.00%, trending up. \
             High 119.5 at 2026-09-11 09:35, low 99.5 at 2026-09-11 08:00."
        );
    }

    #[test]
    fn the_same_chart_reads_in_german_with_decimal_commas() {
        let state = chart(&rising());
        let text = describe_chart(&state, &[], Some("BTC/USD"), Lang::De, Detail::Full);
        assert_eq!(
            text,
            "BTC/USD, Chart 5m: 20 Bars von 2026-09-11 08:00 bis 2026-09-11 09:35. \
             Eröffnung 100,0, Schluss 119,0, Veränderung +19,00%, Trend aufwärts. \
             Hoch 119,5 am 2026-09-11 09:35, Tief 99,5 am 2026-09-11 08:00."
        );
    }

    #[test]
    fn down_and_sideways_get_their_own_wording() {
        let down: Vec<f64> = rising().iter().rev().copied().collect();
        let text = describe_chart(&chart(&down), &[], None, Lang::En, Detail::Full);
        assert!(text.starts_with("Chart, 5m:"), "{text}");
        assert!(text.contains("trending down"), "{text}");
        assert!(
            text.contains("change \u{2212}"),
            "echtes Minuszeichen: {text}"
        );

        let flat: Vec<f64> = (0..20).map(|i| 100.0 + (i % 2) as f64 * 0.1).collect();
        let text = describe_chart(&chart(&flat), &[], None, Lang::De, Detail::Full);
        assert!(text.contains("seitwärts"), "{text}");
    }

    #[test]
    fn empty_data_says_so() {
        let state = ChartState::new(800, 400, Timeframe::H1);
        assert_eq!(
            describe_chart(&state, &[], Some("X"), Lang::En, Detail::Full),
            "X, 1h chart: no data in view."
        );
        assert_eq!(
            describe_chart(&state, &[], None, Lang::De, Detail::Full),
            "Chart 1h: keine Daten im Ausschnitt."
        );
        assert_eq!(
            describe_chart(&state, &[], None, Lang::En, Detail::Short),
            "Chart 1h: no data"
        );
        let table = data_table(&state, &[], 10, Lang::En);
        assert!(table.rows.is_empty() && !table.truncated && table.total == 0);
    }

    #[test]
    fn the_short_form_is_one_line() {
        let state = chart(&rising());
        assert_eq!(
            describe_chart(&state, &[], Some("ETH"), Lang::En, Detail::Short),
            "ETH 5m: close 119.0, +19.00%, trending up, 20 bars"
        );
        assert_eq!(
            describe_chart(&state, &[], Some("ETH"), Lang::De, Detail::Short),
            "ETH 5m: Schlusskurs 119,0, +19,00%, Trend aufwärts, 20 Bars"
        );
    }

    #[test]
    fn indicators_markers_and_price_lines_are_counted_and_read() {
        let mut state = chart(&rising());
        let mut panes =
            vec![
                IndicatorPane::new("ema", "ema", HashMap::from([("period".into(), 3.0)]), 0.2)
                    .unwrap(),
            ];
        update_indicator_panes(&mut panes, state.candles());
        state.set_markers(vec![
            Marker {
                time: Seconds::new(T0 + 600),
                position: MarkerPosition::Above,
                shape: MarkerShape::Circle,
                color: Color::rgb(255, 0, 0),
                text: None,
                id: None,
                detail: None,
            },
            // Außerhalb der Daten: zählt nicht.
            Marker {
                time: Seconds::new(T0 - 86_400),
                position: MarkerPosition::Below,
                shape: MarkerShape::Circle,
                color: Color::rgb(255, 0, 0),
                text: None,
                id: None,
                detail: None,
            },
        ]);
        let line = |id: &str, price: f64| PriceLine {
            id: id.into(),
            price,
            color: Color::rgb(0, 255, 0),
            style: PriceLineStyle::Solid,
            width: 1.0,
            label: None,
            axis_label: true,
            draggable: false,
        };
        state
            .set_price_lines(vec![line("a", 110.0), line("b", 900.0)])
            .unwrap();

        let text = describe_chart(&state, &panes, None, Lang::En, Detail::Full);
        assert!(
            text.contains("Indicators at the last bar: ema(3) 118.00."),
            "{text}"
        );
        assert!(text.ends_with("In view: 1 price line, 1 marker."), "{text}");
        let text = describe_chart(&state, &panes, None, Lang::De, Detail::Full);
        assert!(
            text.ends_with("Im Ausschnitt: 1 Preislinie, 1 Marker."),
            "{text}"
        );
    }

    #[test]
    fn describing_twice_gives_the_same_text() {
        let state = chart(&rising());
        let a = describe_chart(&state, &[], None, Lang::En, Detail::Full);
        assert_eq!(a, describe_chart(&state, &[], None, Lang::En, Detail::Full));
    }

    #[test]
    fn the_table_lists_visible_bars_with_indicator_columns() {
        let state = chart(&rising());
        let mut panes =
            vec![
                IndicatorPane::new("ema", "ema", HashMap::from([("period".into(), 3.0)]), 0.2)
                    .unwrap(),
            ];
        update_indicator_panes(&mut panes, state.candles());

        let table = data_table(&state, &panes, 100, Lang::En);
        assert_eq!(
            table.columns,
            ["Time", "Open", "High", "Low", "Close", "Volume", "ema(3)"]
        );
        assert_eq!(table.rows.len(), 20);
        assert_eq!(table.total, 20);
        assert!(!table.truncated);
        assert_eq!(
            table.rows[0],
            [
                "2026-09-11 08:00",
                "100.0",
                "100.5",
                "99.5",
                "100.0",
                "10",
                ""
            ],
            "die Einlaufphase hat keinen Wert"
        );
        assert_eq!(
            table.rows[19],
            [
                "2026-09-11 09:35",
                "118.0",
                "119.5",
                "117.5",
                "119.0",
                "29",
                "118.00"
            ]
        );

        let de = data_table(&state, &panes, 100, Lang::De);
        assert_eq!(de.columns[1], "Eröffnung");
        assert_eq!(de.rows[1][2], "101,5");
    }

    #[test]
    fn the_table_keeps_the_newest_rows_when_capped() {
        let state = chart(&rising());
        let table = data_table(&state, &[], 5, Lang::En);
        assert_eq!(table.rows.len(), 5);
        assert_eq!(table.total, 20);
        assert!(table.truncated);
        assert_eq!(table.rows[0][0], "2026-09-11 09:15");
        assert_eq!(table.rows[4][0], "2026-09-11 09:35");
        assert!(data_table(&state, &[], 0, Lang::En).rows.is_empty());
    }

    #[test]
    fn only_the_visible_range_is_described() {
        let mut state = chart(&rising());
        state.set_bars(10.0, 19.0);
        let table = data_table(&state, &[], 100, Lang::En);
        assert!(table.total < 20 && table.total >= 10, "{}", table.total);
        let text = describe_chart(&state, &[], None, Lang::En, Detail::Full);
        assert!(!text.contains("08:00"), "{text}");
    }

    #[test]
    fn language_tags_are_parsed_loosely() {
        assert_eq!(Lang::parse("de-AT"), Some(Lang::De));
        assert_eq!(Lang::parse("EN"), Some(Lang::En));
        assert_eq!(Lang::parse("fr"), None);
    }
}
