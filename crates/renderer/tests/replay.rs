//! Replay ohne Blick in die Zukunft.
//!
//! Die Eigenschaft, auf die es ankommt: Die Indikatorwerte an Bar `n` während des
//! Replays sind dieselben wie bei einem frischen Chart, dem nur die Bars `0..=n`
//! gegeben wurden — und ändern sich nicht, wenn sich die Bars danach ändern.

use std::collections::HashMap;

use kestrel_loom::core::{
    update_indicator_panes, Candle, CandleGenerator, ChartState, GeneratorConfig, IndicatorPane,
    IndicatorSeries, Marker, Seconds, Timeframe,
};

const INDICATORS: &[&str] = &[
    "sma",
    "ema",
    "rsi",
    "macd",
    "bollinger",
    "supertrend",
    "zigzag",
];

type Lines = Vec<(&'static str, Vec<(Seconds, f64)>, Vec<usize>)>;

fn candles(n: usize) -> Vec<Candle> {
    CandleGenerator::new(GeneratorConfig::crypto().with_seed(7)).generate(n)
}

fn state_with(candles: &[Candle]) -> ChartState {
    let mut state = ChartState::new(800, 600, Timeframe::M5);
    state.set_candles(candles.to_vec());
    state
}

fn panes() -> Vec<IndicatorPane> {
    INDICATORS
        .iter()
        .map(|name| IndicatorPane::new(format!("pane-{name}"), name, HashMap::new(), 0.2).unwrap())
        .collect()
}

fn lines_of(series: &IndicatorSeries) -> Lines {
    series
        .lines()
        .map(|l| (l.label, l.points.clone(), l.breaks.clone()))
        .collect()
}

/// Alle Indikatoren eines frischen Charts, der nur `candles` kennt.
fn fresh(candles: &[Candle]) -> Vec<Lines> {
    let mut panes = panes();
    update_indicator_panes(&mut panes, candles);
    panes.iter().map(|p| lines_of(&p.series)).collect()
}

fn current(panes: &[IndicatorPane]) -> Vec<Lines> {
    panes.iter().map(|p| lines_of(&p.series)).collect()
}

#[test]
fn replay_values_equal_a_fresh_chart_fed_only_the_past() {
    let all = candles(260);
    let mut state = state_with(&all);
    let mut panes = panes();
    state.replay_start(all[120].time).unwrap();
    update_indicator_panes(&mut panes, state.candles());

    for n in 120..all.len() {
        assert_eq!(state.candles().len(), n + 1);
        assert_eq!(
            current(&panes),
            fresh(&all[..=n]),
            "Werte an Bar {n} weichen von einem Chart ab, der nur 0..={n} kennt"
        );
        assert!(state.replay_step(1).unwrap() || n == all.len() - 1);
        update_indicator_panes(&mut panes, state.candles());
    }
    assert!(!state.replay_step(1).unwrap(), "am Ende bewegt sich nichts");
    for (name, lines) in INDICATORS.iter().zip(fresh(&all)) {
        assert!(
            !lines.is_empty(),
            "{name} liefert keine Linie — der Vergleich wäre leer"
        );
    }
}

#[test]
fn the_future_does_not_leak_into_the_values() {
    let all = candles(200);
    let mut altered = all.clone();
    for c in &mut altered[151..] {
        c.o *= 3.0;
        c.h *= 3.0;
        c.l *= 0.2;
        c.c *= 2.5;
    }
    let values_at_150 = |series: &[Candle]| {
        let mut state = state_with(series);
        let mut panes = panes();
        state.replay_start(series[150].time).unwrap();
        update_indicator_panes(&mut panes, state.candles());
        current(&panes)
    };
    assert_eq!(values_at_150(&all), values_at_150(&altered));
}

#[test]
fn back_then_step_reproduces_the_same_values() {
    let all = candles(220);
    let mut state = state_with(&all);
    let mut panes = panes();
    state.replay_start(all[150].time).unwrap();
    update_indicator_panes(&mut panes, state.candles());
    let before = current(&panes);

    assert!(state.replay_back(40).unwrap());
    update_indicator_panes(&mut panes, state.candles());
    assert_eq!(state.candles().len(), 111);
    assert_eq!(current(&panes), fresh(&all[..=110]));

    assert!(state.replay_step(40).unwrap());
    update_indicator_panes(&mut panes, state.candles());
    assert_eq!(current(&panes), before);
}

#[test]
fn stop_restores_data_view_and_indicator_values() {
    let all = candles(220);
    let mut state = state_with(&all);
    state.viewport.set_bars(60.0, 140.0);
    let (bars, price) = (state.viewport.bars(), state.viewport.price);
    let mut panes = panes();
    update_indicator_panes(&mut panes, state.candles());
    let full = current(&panes);

    state.replay_start(all[100].time).unwrap();
    update_indicator_panes(&mut panes, state.candles());
    state.replay_step(5).unwrap();
    state.replay_back(2).unwrap();
    state.replay_stop();
    update_indicator_panes(&mut panes, state.candles());

    assert_eq!(state.candles(), all.as_slice());
    assert_eq!(state.viewport.bars(), bars);
    assert_eq!(state.viewport.price, price);
    assert_eq!(state.viewport.bar_count(), all.len());
    assert_eq!(current(&panes), full);
    assert!(!state.replay_info().active);
}

#[test]
fn info_follows_the_replay_point() {
    let all = candles(50);
    let mut state = state_with(&all);
    assert!(!state.replay_info().active);
    assert_eq!(state.replay_info().total, 50);

    state.replay_start(all[10].time).unwrap();
    let info = state.replay_info();
    assert!(info.active);
    assert_eq!((info.index, info.total), (10, 50));
    assert_eq!(info.time, Some(all[10].time.get()));

    state.replay_step(3).unwrap();
    assert_eq!(state.replay_info().index, 13);
    state.replay_back(100).unwrap();
    assert_eq!(state.replay_info().index, 0, "mindestens eine Bar bleibt");
    assert!(!state.replay_back(1).unwrap());
    state.replay_step(1000).unwrap();
    assert_eq!(state.replay_info().index, 49);
}

#[test]
fn start_inside_a_bar_picks_that_bar_and_before_the_first_fails() {
    let all = candles(30);
    let mut state = state_with(&all);
    let revision = state.replay_revision();
    assert!(state
        .replay_start(Seconds::new(all[0].time.get() - 1))
        .is_err());
    assert!(!state.replay_info().active);
    assert_eq!(
        state.replay_revision(),
        revision,
        "ein Fehler ändert nichts"
    );
    assert!(state.replay_step(1).is_err());
    assert!(state.replay_back(1).is_err());

    state
        .replay_start(Seconds::new(all[7].time.get() + 10))
        .unwrap();
    assert_eq!(state.replay_info().index, 7);
}

#[test]
fn restarting_keeps_the_first_view_and_all_data() {
    let all = candles(120);
    let mut state = state_with(&all);
    let bars = state.viewport.bars();
    state.replay_start(all[50].time).unwrap();
    state.replay_start(all[80].time).unwrap();
    assert_eq!(state.replay_info().index, 80);
    assert_eq!(state.replay_info().total, 120);
    state.replay_stop();
    assert_eq!(state.candles().len(), 120);
    assert_eq!(state.viewport.bars(), bars);
}

#[test]
fn markers_on_future_bars_are_not_visible() {
    let all = candles(100);
    let mut state = state_with(&all);
    let marker = |time: Seconds| -> Marker {
        serde_json::from_value(serde_json::json!({
            "time": time.get(), "position": "above", "shape": "circle", "color": "#ff0000",
        }))
        .unwrap()
    };
    state.set_markers(vec![marker(all[20].time), marker(all[90].time)]);
    state.replay_start(all[50].time).unwrap();
    let (x20, x90) = (
        state.viewport.bar_index().containing_index(all[20].time),
        state.viewport.bar_index().containing_index(all[90].time),
    );
    assert!(x20.is_some());
    assert!(x90.is_none(), "die Zeit des Markers liegt in der Zukunft");
    state.replay_step(39).unwrap();
    assert!(state
        .viewport
        .bar_index()
        .containing_index(all[90].time)
        .is_none());
    state.replay_step(1).unwrap();
    assert!(state
        .viewport
        .bar_index()
        .containing_index(all[90].time)
        .is_some());
}

#[test]
fn the_view_follows_the_newest_bar_unless_the_user_scrolled_away() {
    let all = candles(300);
    let mut state = state_with(&all);
    state.replay_start(all[100].time).unwrap();
    let span = state.viewport.bars().span();
    let gap = state.viewport.bars().last - state.candles().len() as f64;
    state.replay_step(10).unwrap();
    assert_eq!(state.viewport.bars().span(), span);
    assert!((state.viewport.bars().last - state.candles().len() as f64 - gap).abs() < 1e-9);

    // Nach links gescrollt: der Ausschnitt bleibt stehen.
    let b = state.viewport.bars();
    state.viewport.set_bars(b.first - 80.0, b.last - 80.0);
    let scrolled = state.viewport.bars();
    state.replay_step(10).unwrap();
    assert_eq!(state.viewport.bars(), scrolled);
}

#[test]
fn new_data_ends_the_replay() {
    let all = candles(100);
    let mut state = state_with(&all);
    state.replay_start(all[40].time).unwrap();
    state.set_candles(all[..60].to_vec());
    assert!(!state.replay_info().active);
    assert_eq!(state.candles().len(), 60);

    state.replay_start(all[40].time).unwrap();
    let mut next = all[0].clone();
    next.time = Seconds::new(all[99].time.get() + 300);
    state.add_candle(next);
    assert!(!state.replay_info().active);
    assert_eq!(state.candles().len(), 61);
}

#[test]
fn every_change_bumps_the_revision() {
    let all = candles(60);
    let mut state = state_with(&all);
    let r0 = state.replay_revision();
    state.replay_start(all[20].time).unwrap();
    let r1 = state.replay_revision();
    state.replay_step(1).unwrap();
    let r2 = state.replay_revision();
    state.replay_back(1).unwrap();
    let r3 = state.replay_revision();
    state.replay_stop();
    let r4 = state.replay_revision();
    state.replay_stop();
    assert!(r0 != r1 && r1 != r2 && r2 != r3 && r3 != r4);
    assert_eq!(state.replay_revision(), r4, "stop ohne Replay ist still");
}
