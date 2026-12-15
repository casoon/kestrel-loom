//! Golden-Fixtures über den `RenderCommand`-Strom.
//!
//! Das Renderer-Gegenstück zu `kestrel-chartkit`s Golden-Reference-Regel: eine
//! deterministische Eingabe erzeugt einen festgeschriebenen Befehlsstrom. Ändert
//! sich das Zeichenverhalten, schlägt der Test fehl — auch dann, wenn das Ergebnis
//! im Browser weiterhin "irgendwie aussieht".
//!
//! Fixture neu schreiben (nur nach bewusster Verhaltensänderung, Diff prüfen):
//!
//! ```sh
//! UPDATE_GOLDEN=1 cargo test -p kestrel-loom --test golden_render_commands
//! ```

use std::collections::HashMap;

use kestrel_loom::core::{
    render_chart, scene_from_indicator_panes, update_indicator_panes, Candle, CandleGenerator,
    ChartState, GeneratorConfig, IndicatorPane, IndicatorPlacement, Marker, MarkerPosition,
    MarkerShape, PriceLine, PriceLineStyle, PriceRange, RenderExtras, TimeRange, Timeframe,
    Viewport, SCROLLBAR_HEIGHT,
};
use kestrel_loom::primitives::Color;
use kestrel_loom::rendering::{cull_candles, DrawStyle};
use kestrel_loom::tools::{ChartTool, HorizontalLine, ToolManager, ToolNode, TrendLine};
use kestrel_loom::{BatchRenderer, RenderCommand};

/// Stabile Textform eines Befehls. Bewusst nicht `Debug`: feste Nachkommastellen,
/// damit belanglose Formatierungsunterschiede keine Fixture brechen.
fn format_command(cmd: &RenderCommand) -> String {
    fn style(s: &DrawStyle) -> String {
        format!(
            "fill={} stroke={} w={:.2}",
            s.fill_color.is_some(),
            s.stroke_color.is_some(),
            s.line_width
        )
    }

    match cmd {
        RenderCommand::Clear { .. } => "clear".to_string(),
        RenderCommand::Line {
            x1,
            y1,
            x2,
            y2,
            width,
            ..
        } => format!("line ({x1:.2},{y1:.2})-({x2:.2},{y2:.2}) w={width:.2}"),
        RenderCommand::Rect {
            x,
            y,
            width,
            height,
            style: s,
        } => format!("rect ({x:.2},{y:.2}) {width:.2}x{height:.2} {}", style(s)),
        RenderCommand::Text {
            text, x, y, size, ..
        } => {
            format!("text ({x:.2},{y:.2}) size={size:.2} {text:?}")
        }
        RenderCommand::Candle {
            x,
            open_y,
            high_y,
            low_y,
            close_y,
            width,
            ..
        } => format!(
            "candle x={x:.2} o={open_y:.2} h={high_y:.2} l={low_y:.2} c={close_y:.2} w={width:.2}"
        ),
        RenderCommand::CandlesBatch { candles, .. } => {
            format!("candles_batch n={}", candles.len())
        }
        RenderCommand::Circle { x, y, radius, .. } => {
            format!("circle ({x:.2},{y:.2}) r={radius:.2}")
        }
        RenderCommand::Ellipse {
            cx,
            cy,
            rx,
            ry,
            style: s,
        } => format!("ellipse ({cx:.2},{cy:.2}) {rx:.2}x{ry:.2} {}", style(s)),
        RenderCommand::IndicatorLine { points, width, .. } => {
            format!("indicator_line n={} w={width:.2}", points.len())
        }
    }
}

fn assert_golden(name: &str, actual: String) {
    let path = format!("tests/fixtures/{name}.txt");

    if std::env::var("UPDATE_GOLDEN").is_ok() {
        std::fs::write(&path, &actual).expect("Fixture schreiben");
        return;
    }

    let expected = std::fs::read_to_string(&path)
        .unwrap_or_else(|_| panic!("Fixture {path} fehlt — einmalig mit UPDATE_GOLDEN=1 erzeugen"));

    assert_eq!(
        expected.trim(),
        actual.trim(),
        "Befehlsstrom weicht von {path} ab"
    );
}

/// Deterministische Ausgangslage: fester Seed, feste Maße, feste Zeitspanne.
fn scene() -> (Viewport, ToolManager) {
    let mut generator = CandleGenerator::new(
        GeneratorConfig::crypto()
            .with_seed(42)
            .with_timeframe(Timeframe::M5),
    );
    let candles = generator.generate(200);

    let mut viewport = Viewport::new(800, 400);
    viewport.set_timeframe(Timeframe::M5);
    viewport.sync_bars(&candles);
    let min = candles.iter().map(|c| c.l).fold(f64::MAX, f64::min);
    let max = candles.iter().map(|c| c.h).fold(f64::MIN, f64::max);
    viewport.fit_to_data(
        TimeRange {
            start: candles[0].time,
            end: candles[candles.len() - 1].time,
        },
        PriceRange { min, max },
    );

    let mut tools = ToolManager::new();

    let mut trend = TrendLine::new("trend-1".to_string());
    trend.nodes_mut().push(ToolNode::new(candles[20].time, min));
    trend
        .nodes_mut()
        .push(ToolNode::new(candles[180].time, max));
    tools.add_tool(Box::new(trend));

    let mut level = HorizontalLine::new("level-1".to_string());
    level
        .nodes_mut()
        .push(ToolNode::new(candles[0].time, (min + max) / 2.0));
    tools.add_tool(Box::new(level));

    (viewport, tools)
}

#[test]
fn tools_render_to_a_stable_command_stream() {
    let (viewport, tools) = scene();

    let mut recorder = BatchRenderer::new(800, 400);
    tools.render_all(&mut recorder, &viewport);

    let actual = recorder
        .commands()
        .iter()
        .map(format_command)
        .collect::<Vec<_>>()
        .join("\n");

    assert_golden("tools_trend_and_level", actual);
}

#[test]
fn the_stream_is_reproducible() {
    let render = || {
        let (viewport, tools) = scene();
        let mut recorder = BatchRenderer::new(800, 400);
        tools.render_all(&mut recorder, &viewport);
        recorder
            .commands()
            .iter()
            .map(format_command)
            .collect::<Vec<_>>()
    };

    assert_eq!(
        render(),
        render(),
        "gleicher Seed muss gleichen Strom geben"
    );
}

#[test]
fn culling_keeps_only_visible_candles() {
    let mut generator = CandleGenerator::new(
        GeneratorConfig::crypto()
            .with_seed(42)
            .with_timeframe(Timeframe::M5),
    );
    let candles = generator.generate(500);

    let mut viewport = Viewport::new(800, 400);
    viewport.set_timeframe(Timeframe::M5);
    viewport.sync_bars(&candles);
    viewport.fit_to_data(
        TimeRange {
            start: candles[0].time,
            end: candles[candles.len() - 1].time,
        },
        PriceRange {
            min: 50.0,
            max: 150.0,
        },
    );

    let all = cull_candles(&candles, &viewport).len();
    viewport.zoom(0.25, None);
    let zoomed = cull_candles(&candles, &viewport).len();

    assert!(
        zoomed < all,
        "nach dem Hineinzoomen müssen weniger Kerzen übrig bleiben ({zoomed} statt {all})"
    );
    assert!(zoomed > 0, "es darf nicht alles weggefiltert werden");
}

/// Ein vollständiger Frame — Hintergrund, Gitter, Kerzen, Achsen.
///
/// Vor der Verlagerung des Renderloops in den Kern war dieser Test nicht
/// formulierbar: der Ablauf hing an `wasm-bindgen` und lief nur im Browser.
#[test]
fn a_full_frame_renders_to_a_stable_command_stream() {
    let mut generator = CandleGenerator::new(
        GeneratorConfig::crypto()
            .with_seed(42)
            .with_timeframe(Timeframe::M5),
    );

    let mut state = ChartState::new(800, 400, Timeframe::M5);
    state.set_candles(generator.generate(150));
    state.fit_to_data();

    let mut recorder = BatchRenderer::new(800, 400);
    render_chart(&mut state, &RenderExtras::default(), &mut recorder);

    assert!(
        !recorder.commands().is_empty(),
        "ein Frame muss Befehle erzeugen"
    );

    let actual = recorder
        .commands()
        .iter()
        .map(format_command)
        .collect::<Vec<_>>()
        .join("\n");

    assert_golden("full_frame_candlestick", actual);
}

#[test]
fn a_frame_is_only_drawn_when_the_state_is_dirty() {
    let mut generator = CandleGenerator::new(GeneratorConfig::crypto().with_seed(42));
    let mut state = ChartState::new(800, 400, Timeframe::M5);
    state.set_candles(generator.generate(50));
    state.fit_to_data();

    let mut first = BatchRenderer::new(800, 400);
    render_chart(&mut state, &RenderExtras::default(), &mut first);
    assert!(!first.commands().is_empty());

    // Ohne Zustandsänderung darf kein zweiter Frame entstehen.
    let mut second = BatchRenderer::new(800, 400);
    render_chart(&mut state, &RenderExtras::default(), &mut second);
    assert!(
        second.commands().is_empty(),
        "sauberer Zustand darf nicht neu zeichnen"
    );

    state.mark_dirty();
    let mut third = BatchRenderer::new(800, 400);
    render_chart(&mut state, &RenderExtras::default(), &mut third);
    assert_eq!(
        first.commands().len(),
        third.commands().len(),
        "nach mark_dirty muss derselbe Frame wieder entstehen"
    );
}

#[test]
fn the_viewport_height_survives_the_frame() {
    let mut generator = CandleGenerator::new(GeneratorConfig::crypto().with_seed(42));
    let mut state = ChartState::new(800, 400, Timeframe::M5);
    state.set_candles(generator.generate(50));
    state.fit_to_data();

    let before = state.viewport.dimensions.height;
    let mut recorder = BatchRenderer::new(800, 400);
    render_chart(&mut state, &RenderExtras::default(), &mut recorder);

    assert_eq!(
        before, state.viewport.dimensions.height,
        "der Loop verkleinert die Viewport-Höhe für Panes nur vorübergehend"
    );
}

/// Ein Frame mit einem RSI-Pane — die Werte stammen aus `kestrel-chartkit`.
#[test]
fn a_frame_with_an_indicator_pane_is_stable() {
    let mut generator = CandleGenerator::new(
        GeneratorConfig::crypto()
            .with_seed(42)
            .with_timeframe(Timeframe::M5),
    );

    let mut state = ChartState::new(800, 400, Timeframe::M5);
    state.set_candles(generator.generate(150));
    state.fit_to_data();

    let mut panes = vec![IndicatorPane::new("pane-rsi", "rsi", HashMap::new(), 0.28)
        .expect("rsi ist im Chartkit-Katalog")];
    update_indicator_panes(&mut panes, state.candles());

    assert!(
        !panes[0].series.values().is_empty(),
        "der RSI muss nach dem Warmup Werte liefern"
    );

    let extras = RenderExtras {
        indicator_panes: &panes,
        ..Default::default()
    };

    let mut recorder = BatchRenderer::new(800, 400);
    render_chart(&mut state, &extras, &mut recorder);

    let actual = recorder
        .commands()
        .iter()
        .map(format_command)
        .collect::<Vec<_>>()
        .join("\n");

    assert_golden("full_frame_with_rsi_pane", actual);
}

/// Zeitachse und Zeitleiste liegen unten über dem letzten Pane; seine Linien enden darüber.
#[test]
fn the_lowest_pane_ends_above_the_time_axis_and_the_scrollbar() {
    let mut state = fitted(150);
    let mut panes = vec![
        IndicatorPane::new("pane-macd", "macd", HashMap::new(), 0.28)
            .expect("macd ist im Chartkit-Katalog"),
    ];
    update_indicator_panes(&mut panes, state.candles());
    let extras = RenderExtras {
        indicator_panes: &panes,
        ..Default::default()
    };
    let lowest = frame(&mut state, &extras)
        .iter()
        .filter_map(|cmd| match cmd {
            RenderCommand::IndicatorLine { points, .. } => {
                points.iter().map(|(_, y)| *y).reduce(f64::max)
            }
            _ => None,
        })
        .reduce(f64::max)
        .expect("der MACD zeichnet Linien");
    // Zeitachse 20 px (`TIME_AXIS_HEIGHT_PX`), darüber die Zeitleiste.
    let limit = 400.0 - 20.0 - SCROLLBAR_HEIGHT;
    assert!(
        lowest <= limit,
        "unterster Linienpunkt bei {lowest}, Zeitleiste beginnt bei {limit}"
    );
}

#[test]
fn an_unknown_indicator_is_rejected() {
    assert!(IndicatorPane::new("pane-x", "gibtsnicht", HashMap::new(), 0.28).is_err());
}

/// Ein Overlay-Indikator gehört auf den Preischart, nicht in ein eigenes Pane —
/// und er zeichnet alle seine Bänder, nicht nur die Mittellinie.
#[test]
fn bollinger_renders_as_an_overlay_with_its_bands() {
    let mut generator = CandleGenerator::new(
        GeneratorConfig::crypto()
            .with_seed(42)
            .with_timeframe(Timeframe::M5),
    );

    let mut state = ChartState::new(800, 400, Timeframe::M5);
    state.set_candles(generator.generate(150));
    state.fit_to_data();

    let mut panes =
        vec![IndicatorPane::new("pane-bollinger", "bollinger", HashMap::new(), 0.28).unwrap()];
    update_indicator_panes(&mut panes, state.candles());

    assert_eq!(panes[0].placement(), IndicatorPlacement::Overlay);
    assert_eq!(
        panes[0].series.lines().count(),
        4,
        "Mittellinie, Basis, oberes und unteres Band"
    );

    let extras = RenderExtras {
        indicator_panes: &panes,
        ..Default::default()
    };

    let mut with_overlay = BatchRenderer::new(800, 400);
    render_chart(&mut state, &extras, &mut with_overlay);

    // Ohne Indikator: gleicher Frame, nur ohne die Overlay-Linien.
    state.mark_dirty();
    let mut without = BatchRenderer::new(800, 400);
    render_chart(&mut state, &RenderExtras::default(), &mut without);

    let count = |r: &BatchRenderer| {
        r.commands()
            .iter()
            .filter(|c| matches!(c, RenderCommand::IndicatorLine { .. }))
            .count()
    };
    assert_eq!(count(&without), 0);
    assert_eq!(
        count(&with_overlay),
        4,
        "vier Linien auf dem Preischart, kein eigenes Pane"
    );

    let actual = with_overlay
        .commands()
        .iter()
        .map(format_command)
        .collect::<Vec<_>>()
        .join("\n");

    assert_golden("full_frame_with_bollinger_overlay", actual);
}

/// Ein Overlay darf dem Hauptchart keine Höhe wegnehmen, ein Pane schon.
#[test]
fn an_overlay_does_not_shrink_the_main_chart() {
    let mut generator = CandleGenerator::new(GeneratorConfig::crypto().with_seed(42));
    let candles = generator.generate(100);

    // Unterster Punkt aller gezeichneten Kerzenkörper — er zeigt, wie viel Höhe
    // dem Hauptchart geblieben ist.
    let lowest_candle_y = |indicator: Option<&str>| {
        let mut state = ChartState::new(800, 400, Timeframe::M5);
        state.set_candles(candles.clone());
        state.fit_to_data();
        // Die Preisskala bleibt stehen: Overlay-Bänder weiten die Auto-Skalierung
        // sonst auf, und der Vergleich mäße deren Spanne statt der Höhe.
        state.viewport.price_locked = true;
        let mut panes = match indicator {
            Some(name) => vec![IndicatorPane::new("p", name, HashMap::new(), 0.28).unwrap()],
            None => Vec::new(),
        };
        update_indicator_panes(&mut panes, state.candles());
        let extras = RenderExtras {
            indicator_panes: &panes,
            ..Default::default()
        };
        let mut r = BatchRenderer::new(800, 400);
        render_chart(&mut state, &extras, &mut r);
        r.commands()
            .iter()
            .filter_map(|c| match c {
                // Kerzenkörper, nicht die vollbreiten Flächen der Panes.
                RenderCommand::Rect {
                    y, height, width, ..
                } if *width < 50.0 => Some(y + height),
                _ => None,
            })
            .fold(f64::NEG_INFINITY, f64::max)
    };

    let plain = lowest_candle_y(None);
    let overlay = lowest_candle_y(Some("bollinger"));
    let pane = lowest_candle_y(Some("rsi"));

    assert!(
        (plain - overlay).abs() < 0.5,
        "Overlay verändert die Höhe des Hauptcharts nicht ({plain} vs {overlay})"
    );
    assert!(
        pane < plain,
        "ein Pane verkleinert den Hauptchart ({pane} statt {plain})"
    );
}

/// Jede Darstellung muss zeichnen, ohne zu panieren.
///
/// Ein `unreachable!()` im Kerzen-Match ließ eine neu hinzugefügte
/// `CandleStyle`-Variante den Renderer abstürzen — im Browser als leerer Chart
/// sichtbar, in den Tests gar nicht, weil keiner alle Darstellungen durchging.
#[test]
fn every_candle_style_renders() {
    let styles = [
        "candlestick",
        "ohlc",
        "hollow",
        "line",
        "area",
        "heikinashi",
        "renko",
        "footprint",
    ];

    for style in styles {
        let mut generator = CandleGenerator::new(GeneratorConfig::crypto().with_seed(42));
        let mut state = ChartState::new(800, 400, Timeframe::M5);
        state.set_candles(generator.generate(120));
        state.fit_to_data();
        state.options.candle_style = parse_style(style);

        let mut recorder = BatchRenderer::new(800, 400);
        render_chart(&mut state, &RenderExtras::default(), &mut recorder);

        assert!(
            !recorder.commands().is_empty(),
            "{style} hat nichts gezeichnet"
        );
    }
}

fn parse_style(name: &str) -> kestrel_loom::primitives::CandleStyle {
    use kestrel_loom::primitives::CandleStyle;
    match name {
        "candlestick" => CandleStyle::Candlestick,
        "ohlc" => CandleStyle::OHLC,
        "hollow" => CandleStyle::Hollow,
        "line" => CandleStyle::Line,
        "area" => CandleStyle::Area,
        "heikinashi" => CandleStyle::HeikinAshi,
        "renko" => CandleStyle::Renko { brick_size: 0.5 },
        "footprint" => CandleStyle::Footprint,
        other => panic!("unbekannte Darstellung {other}"),
    }
}

/// Artefakte eines Indikators werden als Szene gezeichnet — Zonen und Profile, die
/// bisher berechnet und dann verworfen wurden.
#[test]
fn indicator_artifacts_are_drawn_when_asked_for() {
    let mut generator = CandleGenerator::new(
        GeneratorConfig::crypto()
            .with_seed(42)
            .with_timeframe(Timeframe::M5),
    );

    let mut state = ChartState::new(800, 400, Timeframe::M5);
    state.set_candles(generator.generate(300));
    state.fit_to_data();

    let mut panes =
        vec![
            IndicatorPane::new("pane-vp", "extended_volume_profile", HashMap::new(), 0.28).unwrap(),
        ];
    update_indicator_panes(&mut panes, state.candles());

    assert!(
        !panes[0].series.artifacts().is_empty(),
        "das Volumenprofil meldet Artefakte"
    );

    let span = (
        state.candles()[0].time,
        state.candles()[state.candles().len() - 1].time,
    );
    let scene = scene_from_indicator_panes(&panes, Some((span.0.get(), span.1.get())))
        .expect("Artefakte ergeben eine Szene");
    let objects: usize = scene.panes().iter().map(|p| p.objects().len()).sum();
    assert!(objects > 0, "die Szene enthält Objekte");

    // Ohne Flag: keine Artefaktobjekte im Strom.
    let without = {
        let mut r = BatchRenderer::new(800, 400);
        render_chart(
            &mut state,
            &RenderExtras {
                indicator_panes: &panes,
                ..Default::default()
            },
            &mut r,
        );
        r.commands().len()
    };

    state.mark_dirty();
    let with = {
        let mut r = BatchRenderer::new(800, 400);
        render_chart(
            &mut state,
            &RenderExtras {
                indicator_panes: &panes,
                draw_indicator_artifacts: true,
                ..Default::default()
            },
            &mut r,
        );
        r.commands().len()
    };

    assert!(
        with > without,
        "mit Artefakten müssen mehr Befehle entstehen ({with} statt {without})"
    );
}

/// Ein Vergleichsinstrument wird über den Bar-Index des **Hauptinstruments**
/// abgebildet, nicht über Zeitstempel. Liegt eine Bar des zweiten Instruments in
/// einer Handelspause des ersten, sitzt sie zwischen dessen beiden Nachbarbars,
/// statt eine Position vorzutäuschen — und außerhalb des Bestands wird über die
/// Bar-Dauer extrapoliert.
#[test]
fn a_compare_bar_in_a_trading_break_sits_between_the_neighbours() {
    use kestrel_loom::core::{CompareSymbol, Seconds};
    use kestrel_loom::primitives::Color;

    let hour = 3600i64;
    let friday = 1_789_084_800i64;
    let mut main_times: Vec<i64> = (0..10).map(|i| friday + i * hour).collect();
    let friday_close = *main_times.last().unwrap();
    // 49 Stunden Pause, dann Montag.
    let monday_open = friday_close + 49 * hour + hour;
    main_times.extend((0..5).map(|i| monday_open + i * hour));

    let main: Vec<Candle> = main_times
        .iter()
        .map(|&t| Candle::new(Seconds::new(t), 100.0, 101.0, 99.0, 100.5, 1.0))
        .collect();

    // Das zweite Instrument handelt auch am Samstag — dort gibt es im
    // Hauptinstrument keine Bar.
    let saturday = friday_close + 25 * hour;
    let compare: Vec<Candle> = [friday_close, saturday, monday_open]
        .iter()
        .map(|&t| Candle::new(Seconds::new(t), 200.0, 201.0, 199.0, 200.5, 1.0))
        .collect();

    let mut state = ChartState::new(800, 400, Timeframe::H1);
    state.set_candles(main);
    state.fit_to_data();

    let symbols = vec![CompareSymbol {
        symbol: "IDX".to_string(),
        candles: compare,
        color: Color::rgba(255, 0, 0, 1.0),
    }];
    let extras = RenderExtras {
        compare_symbols: &symbols,
        ..Default::default()
    };

    let mut recorder = BatchRenderer::new(800, 400);
    render_chart(&mut state, &extras, &mut recorder);

    let points = recorder
        .commands()
        .iter()
        .find_map(|command| match command {
            RenderCommand::IndicatorLine { points, .. } if points.len() >= 3 => {
                Some(points.clone())
            }
            _ => None,
        })
        .expect("die Vergleichslinie wird gezeichnet");

    let x_friday = state.viewport.time_to_x(Seconds::new(friday_close));
    let x_monday = state.viewport.time_to_x(Seconds::new(monday_open));
    let x_saturday = state.viewport.time_to_x(Seconds::new(saturday));

    assert!(
        x_saturday > x_friday && x_saturday < x_monday,
        "der Samstag liegt zwischen Freitag ({x_friday}) und Montag ({x_monday}), nicht bei {x_saturday}"
    );
    assert!(
        (points[1].0 - x_saturday).abs() < 1e-6,
        "die Linie folgt derselben Bar-Achse wie der Chart: Punkt {} gegen {x_saturday}",
        points[1].0
    );
}

// --- Ruhiger Chart: Achsen, Datenbereich, Volumen, Fadenkreuz ---

fn frame(state: &mut ChartState, extras: &RenderExtras) -> Vec<RenderCommand> {
    let mut r = BatchRenderer::new(800, 400);
    render_chart(state, extras, &mut r);
    r.commands().to_vec()
}

fn fitted(count: usize) -> ChartState {
    let mut generator = CandleGenerator::new(GeneratorConfig::crypto().with_seed(7));
    let mut state = ChartState::new(800, 400, Timeframe::M5);
    state.set_candles(generator.generate(count));
    state.fit_to_data();
    state
}

#[test]
fn the_price_grid_sits_on_the_labelled_ticks() {
    let mut state = fitted(150);
    let commands = frame(&mut state, &RenderExtras::default());

    let label_ys: Vec<f64> = commands
        .iter()
        .filter_map(|c| match c {
            // Preisbeschriftungen stehen in der Achsenspalte, rechts.
            RenderCommand::Text { x, y, text, .. }
                if *x > 700.0 && text.chars().next().is_some_and(|c| c.is_ascii_digit()) =>
            {
                Some(*y)
            }
            _ => None,
        })
        .collect();
    let grid_ys: Vec<f64> = commands
        .iter()
        .filter_map(|c| match c {
            RenderCommand::Line { y1, y2, x1, .. } if y1 == y2 && *x1 == 0.0 => Some(*y1),
            _ => None,
        })
        .collect();

    assert!(label_ys.len() >= 3, "es gibt Preisbeschriftungen");
    for y in &label_ys {
        assert!(
            grid_ys.iter().any(|g| (g - y).abs() < 1e-6),
            "zur Beschriftung bei y={y} gehört eine Gitterlinie"
        );
    }
}

#[test]
fn every_axis_label_has_the_same_number_of_decimals() {
    let mut state = fitted(150);
    // Die Marke des letzten Kurses trägt die Stellen des Instruments, nicht die der Achse.
    state.options.show_last_price = false;
    let commands = frame(&mut state, &RenderExtras::default());
    let decimals: Vec<usize> = commands
        .iter()
        .filter_map(|c| match c {
            RenderCommand::Text { x, text, .. } if *x > 700.0 => {
                Some(text.split('.').nth(1).map_or(0, str::len))
            }
            _ => None,
        })
        .collect();
    assert!(decimals.windows(2).all(|w| w[0] == w[1]), "{decimals:?}");
}

#[test]
fn the_data_ends_before_the_price_axis() {
    let state = fitted(150);
    let last = state.candles().last().unwrap().time;
    let x = state.viewport.time_to_x(last);
    assert!(
        x < state.viewport.plot_width() && state.viewport.plot_width() <= 800.0 - 64.0,
        "die jüngste Kerze (x={x}) liegt links der Achsenspalte"
    );
}

#[test]
fn the_grid_stops_at_the_axis_column() {
    let mut state = fitted(150);
    let commands = frame(&mut state, &RenderExtras::default());
    for c in &commands {
        if let RenderCommand::Line { x1, x2, y1, y2, .. } = c {
            // Gitterlinien beginnen links außen; Doji-Körper und Ähnliches nicht.
            if y1 == y2 && *x1 == 0.0 {
                assert!(*x2 <= 800.0 - 64.0 + 1e-6, "Gitterlinie reicht bis {x2}");
            }
        }
    }
}

fn wide_rects(commands: &[RenderCommand]) -> usize {
    commands
        .iter()
        .filter(|c| matches!(c, RenderCommand::Rect { height, .. } if *height > 0.0))
        .count()
}

#[test]
fn volume_is_only_drawn_when_asked_for() {
    let mut state = fitted(150);
    let without = wide_rects(&frame(&mut state, &RenderExtras::default()));

    state.options.show_volume = true;
    state.mark_dirty();
    let with = wide_rects(&frame(&mut state, &RenderExtras::default()));

    assert!(
        with > without + 50,
        "Histogramm kommt hinzu ({without} → {with})"
    );
}

#[test]
fn zero_volume_draws_no_histogram() {
    let mut state = fitted(150);
    let candles: Vec<Candle> = state
        .candles()
        .iter()
        .map(|c| Candle::new(c.time, c.o, c.h, c.l, c.c, 0.0))
        .collect();
    state.set_candles(candles);
    state.options.show_volume = true;
    let with = wide_rects(&frame(&mut state, &RenderExtras::default()));

    state.options.show_volume = false;
    state.mark_dirty();
    let without = wide_rects(&frame(&mut state, &RenderExtras::default()));
    assert_eq!(
        with, without,
        "ohne Volumen in den Kerzen gibt es nichts zu zeichnen"
    );
}

#[test]
fn the_crosshair_snaps_to_the_candle_under_the_pointer() {
    let mut state = fitted(150);
    state.update_crosshair(300.3, 120.0);
    let commands = frame(&mut state, &RenderExtras::default());

    // Das Fadenkreuz geht in die Befehle als senkrechte Linie ein, die nicht zum Gitter
    // gehört: sie steht genau auf dem Mittelpunkt einer Kerze.
    let candle_xs: Vec<f64> = state
        .candles()
        .iter()
        .map(|c| state.viewport.time_to_x(c.time))
        .collect();
    let snapped = commands.iter().any(|c| match c {
        RenderCommand::Line { x1, x2, y1, y2, .. } if x1 == x2 && y1 != y2 => {
            candle_xs.iter().any(|cx| (cx - x1).abs() < 1e-6)
        }
        _ => false,
    });
    assert!(snapped, "eine senkrechte Linie steht auf einer Kerze");
}

#[test]
fn an_overlay_does_not_move_the_panes() {
    let mut generator = CandleGenerator::new(GeneratorConfig::crypto().with_seed(42));
    let candles = generator.generate(100);

    let rsi_title_y = |with_overlay: bool| {
        let mut state = ChartState::new(800, 400, Timeframe::M5);
        state.set_candles(candles.clone());
        state.fit_to_data();
        let mut panes = vec![IndicatorPane::new("rsi", "rsi", HashMap::new(), 0.28).unwrap()];
        if with_overlay {
            panes.push(IndicatorPane::new("b", "bollinger", HashMap::new(), 0.28).unwrap());
        }
        update_indicator_panes(&mut panes, state.candles());
        let extras = RenderExtras {
            indicator_panes: &panes,
            ..Default::default()
        };
        frame(&mut state, &extras)
            .iter()
            .find_map(|c| match c {
                RenderCommand::Text { text, y, .. } if text == "RSI" => Some(*y),
                _ => None,
            })
            .expect("Pane-Titel")
    };

    assert_eq!(rsi_title_y(false), rsi_title_y(true));
}

// --- Skala mit Indikator-Panes ---

fn scene_with(
    objects: Vec<kestrel_chartkit::viz::scene::SceneObject>,
) -> kestrel_chartkit::viz::scene::Scene {
    use kestrel_chartkit::viz::scene::{Pane, Scene};
    let mut pane = Pane::new("price", 1.0);
    for object in objects {
        pane.upsert_object(object);
    }
    let mut scene = Scene::new();
    scene.upsert_pane(pane);
    scene
}

/// Ein Pane verkleinert den Hauptbereich. Szenen und Overlays müssen über dieselbe
/// Preisskala abgebildet werden wie die Kerzen — mit der vollen Zeichenhöhe lägen sie
/// bei jedem Pane neben den Kerzen (so stand es bis 2026-10-06).
#[test]
fn a_scene_line_uses_the_same_price_scale_as_the_candles_when_a_pane_is_present() {
    use kestrel_chartkit::viz::scene::{LineStyle, SceneObject, SceneObjectKind};

    let mut generator = CandleGenerator::new(GeneratorConfig::crypto().with_seed(42));
    let mut state = ChartState::new(800, 400, Timeframe::M5);
    state.set_candles(generator.generate(100));
    state.fit_to_data();

    // Ein Preis, an dem das Gitter eine Linie hat: dort muss die Szenenlinie liegen.
    let ticks = kestrel_loom::utils::ticks::price_ticks(
        state.viewport.price.min,
        state.viewport.price.max,
        kestrel_loom::utils::ticks::TARGET_INTERVALS,
    );
    let price = ticks.values[ticks.values.len() / 2];
    let (start, end) = (state.candles()[0].time, state.candles()[99].time);
    let scene = scene_with(vec![SceneObject::new(
        "line",
        1,
        1.0,
        SceneObjectKind::Polyline {
            points: vec![(start.get() as f64, price), (end.get() as f64, price)],
            color: "#58a6ff".to_string(),
            style: LineStyle::Solid,
            width: 1.0,
        },
    )]);

    let mut panes = vec![IndicatorPane::new("rsi", "rsi", HashMap::new(), 0.28).unwrap()];
    update_indicator_panes(&mut panes, state.candles());
    let extras = RenderExtras {
        indicator_panes: &panes,
        scene: Some(&scene),
        ..Default::default()
    };
    let commands = frame(&mut state, &extras);

    let line_y = commands
        .iter()
        .find_map(|c| match c {
            RenderCommand::IndicatorLine { points, .. } if points.len() == 2 => Some(points[0].1),
            _ => None,
        })
        .expect("Szenenlinie");
    let grid_ys: Vec<f64> = commands
        .iter()
        .filter_map(|c| match c {
            RenderCommand::Line { y1, y2, x1, .. } if y1 == y2 && *x1 == 0.0 => Some(*y1),
            _ => None,
        })
        .collect();
    assert!(
        grid_ys.iter().any(|g| (g - line_y).abs() < 1e-6),
        "Szenenlinie bei y={line_y} liegt nicht auf der Gitterlinie desselben Preises ({grid_ys:?})"
    );
}

#[test]
fn zones_sit_behind_the_candles_and_labels_in_front() {
    use kestrel_chartkit::viz::scene::{SceneObject, SceneObjectKind};

    let mut state = fitted(120);
    let (start, end) = (state.candles()[0].time, state.candles()[119].time);
    let price = state.candles()[60].c;
    let scene = scene_with(vec![
        SceneObject::new(
            "zone",
            0,
            0.2,
            SceneObjectKind::BoundedBox {
                x0: start.get() as f64,
                y0: price - 0.0005,
                x1: end.get() as f64,
                y1: price + 0.0005,
                fill_color: Some("#888888".to_string()),
                border_color: None,
            },
        ),
        SceneObject::new(
            "label",
            2,
            1.0,
            SceneObjectKind::Text {
                x: start.get() as f64,
                y: price,
                content: "Niveau".to_string(),
                color: "#ffffff".to_string(),
            },
        ),
    ]);
    let extras = RenderExtras {
        scene: Some(&scene),
        ..Default::default()
    };
    let commands = frame(&mut state, &extras);

    let index_of = |pred: &dyn Fn(&RenderCommand) -> bool| commands.iter().position(pred).unwrap();
    // Die Zone ist das einzige Rechteck, das fast die ganze Datenbreite füllt.
    let zone = index_of(&|c| matches!(c, RenderCommand::Rect { width, .. } if *width > 300.0));
    let first_body = index_of(&|c| matches!(c, RenderCommand::Rect { width, .. } if *width < 20.0));
    let label = index_of(&|c| matches!(c, RenderCommand::Text { text, .. } if text == "Niveau"));
    let last_body = commands
        .iter()
        .rposition(|c| matches!(c, RenderCommand::Rect { width, .. } if *width < 20.0))
        .unwrap();

    assert!(zone < first_body, "die Zone liegt hinter den Kerzen");
    assert!(label > last_body, "die Beschriftung liegt vor den Kerzen");
}

/// Das Fadenkreuz liest den Preis, den die Kerzen an dieser Stelle zeigen — auch dann,
/// wenn Indikator-Panes den Hauptbereich verkleinern. Bis 2026-10-06 rechnete es mit der
/// vollen Zeichenhöhe und las neben den Kerzen ab.
#[test]
fn the_crosshair_price_matches_the_candles_when_a_pane_is_present() {
    let mut state = fitted(100);
    let mut panes = vec![IndicatorPane::new("rsi", "rsi", HashMap::new(), 0.28).unwrap()];
    update_indicator_panes(&mut panes, state.candles());
    let extras = RenderExtras {
        indicator_panes: &panes,
        ..Default::default()
    };
    let commands = frame(&mut state, &extras);

    let close = state.candles()[50].c;
    let y = state.viewport.price_to_y(close);
    assert!(
        state.viewport.pane_inset > 0.0 && y < 400.0 - state.viewport.pane_inset,
        "die Kerze liegt im Hauptbereich"
    );
    assert!((state.viewport.y_to_price(y) - close).abs() < 1e-9);

    // Die Skala **nach** dem Frame ist die, mit der der Frame gezeichnet hat: der Körper
    // der 51. Kerze hat den Schlusskurs als Ober- oder Unterkante.
    let x = state.viewport.time_to_x(state.candles()[50].time);
    let on_edge = commands.iter().any(|c| match c {
        RenderCommand::Rect {
            x: rx,
            y: ry,
            width,
            height,
            ..
        } if *width < 20.0 && (rx - x).abs() < 1.0 => {
            (ry - y).abs() < 1e-6 || (ry + height - y).abs() < 1e-6
        }
        _ => false,
    });
    assert!(
        on_edge,
        "die gezeichnete Kerze liegt auf der Skala des Viewports"
    );

    // Und das Fadenkreuz selbst: Zeiger auf der Höhe des Schlusskurses → derselbe Preis.
    state.update_crosshair(state.viewport.time_to_x(state.candles()[50].time), y);
    assert!((state.crosshair.price - close).abs() < 1e-6);
}

#[test]
fn without_panes_the_price_scale_covers_the_whole_height() {
    let mut state = fitted(100);
    let _ = frame(&mut state, &RenderExtras::default());
    assert_eq!(state.viewport.pane_inset, 0.0);
    assert_eq!(state.viewport.price_height(), 400.0);
}

// --- Indikator-Panes: Skala und Lage ---

/// Frame mit genau einem Pane; Kerzenpreise mit `price_scale` multipliziert.
fn pane_frame(indicator: &str, price_scale: f64) -> Vec<RenderCommand> {
    let mut generator = CandleGenerator::new(GeneratorConfig::crypto().with_seed(42));
    let mut candles = generator.generate(200);
    for c in &mut candles {
        c.o *= price_scale;
        c.h *= price_scale;
        c.l *= price_scale;
        c.c *= price_scale;
    }
    let mut state = ChartState::new(800, 400, Timeframe::M5);
    state.set_candles(candles);
    state.fit_to_data();
    let mut panes =
        vec![IndicatorPane::new("p", indicator, HashMap::new(), 0.28).expect("im Katalog")];
    update_indicator_panes(&mut panes, state.candles());
    let extras = RenderExtras {
        indicator_panes: &panes,
        ..Default::default()
    };
    frame(&mut state, &extras)
}

fn line_ys(commands: &[RenderCommand]) -> Vec<f64> {
    commands
        .iter()
        .filter_map(|c| match c {
            RenderCommand::IndicatorLine { points, .. } => Some(points.iter().map(|p| p.1)),
            _ => None,
        })
        .flatten()
        .collect()
}

#[test]
fn williams_r_is_scaled_to_its_zero_to_one_hundred_range() {
    // Chartkit liefert Williams %R in 0…100; die Linie muss im Pane liegen.
    let ys = line_ys(&pane_frame("williams_r", 1.0));
    assert!(!ys.is_empty());
    let (lo, hi) = (400.0 * 0.62, 400.0);
    assert!(
        ys.iter().all(|y| *y >= lo && *y <= hi),
        "Williams-%R-Linie außerhalb des Panes"
    );
}

#[test]
fn small_oscillator_values_use_the_whole_pane() {
    // MACD bei Kursen um 0,0001: Werte um 1e-6. Eine feste Mindestspanne von 1
    // drückte die Linie zu einem Strich.
    let ys = line_ys(&pane_frame("macd", 0.0001));
    assert!(!ys.is_empty());
    let spread =
        ys.iter().cloned().fold(f64::MIN, f64::max) - ys.iter().cloned().fold(f64::MAX, f64::min);
    assert!(spread > 30.0, "MACD-Linie flach: Streuung {spread:.2} px");
}

// --- Achsenmarken: Fadenkreuz, letzter Kurs, Auto-Skalierung mit Overlays ---

fn texts(commands: &[RenderCommand]) -> Vec<String> {
    commands
        .iter()
        .filter_map(|c| match c {
            RenderCommand::Text { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

/// Gestrichelte Waagerechte auf Höhe `y`: viele kurze Linien.
fn dashes_at(commands: &[RenderCommand], y: f64) -> usize {
    commands
        .iter()
        .filter(|c| match c {
            RenderCommand::Line { y1, y2, x1, x2, .. } => {
                (y1 - y).abs() < 1e-6 && (y2 - y).abs() < 1e-6 && (x2 - x1) <= 4.0 + 1e-9
            }
            _ => false,
        })
        .count()
}

#[test]
fn the_last_close_gets_a_dashed_line_and_a_price_box() {
    let mut state = fitted(150);
    let commands = frame(&mut state, &RenderExtras::default());

    let last = state.candles().last().unwrap().c;
    let y = state.viewport.price_to_y(last);
    assert!(
        dashes_at(&commands, y) > 20,
        "gestrichelte Linie über den Chart"
    );

    let tag = commands
        .iter()
        .position(|c| matches!(c, RenderCommand::Text { text, .. } if text.parse::<f64>().is_ok_and(|v| (v - last).abs() < 0.01 * last.abs().max(1.0) && (v-last).abs() < 1.0)))
        .is_some();
    assert!(tag, "die Marke zeigt den letzten Schlusskurs");
}

#[test]
fn the_last_price_can_be_switched_off() {
    let mut state = fitted(150);
    state.options.show_last_price = false;
    let commands = frame(&mut state, &RenderExtras::default());

    let last = state.candles().last().unwrap().c;
    let y = state.viewport.price_to_y(last);
    assert_eq!(dashes_at(&commands, y), 0);
}

#[test]
fn the_crosshair_labels_price_and_time() {
    let mut state = fitted(150);
    state.options.show_last_price = false;
    state.viewport.timezone_offset_minutes = 120;
    state.update_crosshair(300.3, 120.0);
    let commands = frame(&mut state, &RenderExtras::default());

    let price = state.viewport.y_to_price(120.0);
    let all = texts(&commands);
    // Die Preismarke ist der Text am rechten Rand auf der Höhe des Fadenkreuzes.
    let tag = commands.iter().find_map(|c| match c {
        RenderCommand::Text { text, x, y, .. }
            if (*x - 794.0).abs() < 1e-6 && (*y - 120.0).abs() < 1e-6 =>
        {
            text.parse::<f64>().ok()
        }
        _ => None,
    });
    let tag = tag.expect("Preismarke am Fadenkreuz");
    assert!(
        (tag - price).abs() < 0.01 * price.abs(),
        "{tag} gegen {price}"
    );

    let bar = state.viewport.x_to_bar(300.3).round() as usize;
    let time = state.candles()[bar].time;
    let expected = kestrel_loom::core::time_axis::crosshair_label(time, 120, true);
    assert!(all.contains(&expected), "Zeitmarke {expected} in {all:?}");
}

#[test]
fn the_crosshair_over_a_pane_labels_the_pane_scale() {
    let mut state = fitted(100);
    state.options.show_last_price = false;
    let mut panes = vec![IndicatorPane::new("rsi", "rsi", HashMap::new(), 0.28).unwrap()];
    update_indicator_panes(&mut panes, state.candles());
    let extras = RenderExtras {
        indicator_panes: &panes,
        ..Default::default()
    };
    // Pane liegt unten; 330 ist im RSI-Pane (Höhe 400, Pane ab ~288).
    state.update_crosshair(300.0, 330.0);
    let commands = frame(&mut state, &extras);

    let value = commands.iter().rev().find_map(|c| match c {
        RenderCommand::Text { text, x, .. } if (*x - 794.0).abs() < 1e-6 => {
            text.parse::<f64>().ok()
        }
        _ => None,
    });
    let value = value.expect("Marke am rechten Rand");
    assert!(
        (-10.0..=110.0).contains(&value),
        "RSI-Skala statt Preisskala: {value}"
    );
}

#[test]
fn auto_scale_keeps_the_overlay_bands_in_view() {
    let mut state = fitted(150);
    let mut panes = vec![IndicatorPane::new("bb", "bollinger", HashMap::new(), 0.28).unwrap()];
    update_indicator_panes(&mut panes, state.candles());
    let extras = RenderExtras {
        indicator_panes: &panes,
        ..Default::default()
    };
    frame(&mut state, &extras);

    let range = state.viewport.time_range();
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for line in panes[0].series.lines() {
        for (t, v) in &line.points {
            if *t >= range.start && *t <= range.end && v.is_finite() {
                lo = lo.min(*v);
                hi = hi.max(*v);
            }
        }
    }
    let price = state.viewport.price;
    assert!(
        price.min <= lo && price.max >= hi,
        "{price:?} gegen {lo}..{hi}"
    );
}

// --- Darstellungsarten: Histogramm, Referenzlinien, Supertrend, ZigZag ---

fn indicator_state_and_panes(
    indicator: &str,
    params: HashMap<String, f64>,
) -> (ChartState, Vec<IndicatorPane>) {
    let mut generator = CandleGenerator::new(
        GeneratorConfig::crypto()
            .with_seed(42)
            .with_timeframe(Timeframe::M5),
    );
    let mut state = ChartState::new(800, 400, Timeframe::M5);
    state.set_candles(generator.generate(150));
    state.fit_to_data();
    let mut panes = vec![IndicatorPane::new("p", indicator, params, 0.28).expect("im Katalog")];
    update_indicator_panes(&mut panes, state.candles());
    (state, panes)
}

fn indicator_frame(
    indicator: &str,
    params: HashMap<String, f64>,
) -> (Vec<RenderCommand>, Vec<IndicatorPane>) {
    let (mut state, panes) = indicator_state_and_panes(indicator, params);
    let extras = RenderExtras {
        indicator_panes: &panes,
        ..Default::default()
    };
    (frame(&mut state, &extras), panes)
}

fn stream(commands: &[RenderCommand]) -> String {
    commands
        .iter()
        .map(format_command)
        .collect::<Vec<_>>()
        .join("\n")
}

/// Kurze Waagerechte (Strich einer gestrichelten Linie) je y-Wert, gezählt.
fn dash_rows(commands: &[RenderCommand]) -> Vec<(i64, usize)> {
    let mut rows: std::collections::BTreeMap<i64, usize> = Default::default();
    for c in commands {
        if let RenderCommand::Line { y1, y2, x1, x2, .. } = c {
            if (y1 - y2).abs() < 1e-9 && (x2 - x1) <= 4.0 + 1e-9 {
                *rows.entry((y1 * 100.0).round() as i64).or_default() += 1;
            }
        }
    }
    rows.into_iter().collect()
}

#[test]
fn the_macd_histogram_is_drawn_as_bars_from_zero() {
    let (commands, panes) = indicator_frame("macd", HashMap::new());
    let hist = panes[0]
        .series
        .lines()
        .find(|l| l.label == "hist")
        .expect("hist");
    assert!(!hist.points.is_empty());

    // Balken des Panes: gefüllte Rechtecke unterhalb des Hauptcharts, schmaler als 12 px;
    // Balken mit Mindesthöhe (Wert ≈ 0) haben keine eindeutige Kante.
    let pane_top = 400.0 * (1.0 - 0.28);
    let bars: Vec<(f64, f64)> = commands
        .iter()
        .filter_map(|c| match c {
            RenderCommand::Rect {
                y,
                width,
                height,
                style,
                ..
            } if *y >= pane_top
                && *width < 12.0
                && *height > 1.0 + 1e-6
                && style.fill_color.is_some() =>
            {
                Some((*y, *y + *height))
            }
            _ => None,
        })
        .collect();
    assert!(bars.len() > 20, "Balken gezeichnet: {}", bars.len());

    // Alle Balken beginnen oder enden auf derselben Nulllinie.
    let zero_candidates = |(top, bottom): &(f64, f64)| [*top, *bottom];
    let zero = zero_candidates(&bars[0])
        .into_iter()
        .find(|z| {
            bars.iter()
                .all(|b| zero_candidates(b).iter().any(|v| (v - z).abs() < 1e-6))
        })
        .expect("gemeinsame Nulllinie");
    assert!(
        bars.iter().any(|(top, _)| (top - zero).abs() > 1e-6),
        "Balken nach unten"
    );
    assert!(
        bars.iter().any(|(_, bottom)| (bottom - zero).abs() > 1e-6),
        "Balken nach oben"
    );

    assert_golden("full_frame_with_macd_histogram", stream(&commands));
}

#[test]
fn rsi_gets_dashed_reference_lines_at_its_current_thresholds() {
    let pane_top = 400.0 * (1.0 - 0.28) * 100.0;
    let rows = |commands: &[RenderCommand]| -> Vec<i64> {
        dash_rows(commands)
            .into_iter()
            .filter(|(y, n)| *y as f64 > pane_top && *n > 20)
            .map(|(y, _)| y)
            .collect()
    };

    let (default_frame, _) = indicator_frame("rsi", HashMap::new());
    let default_rows = rows(&default_frame);
    assert_eq!(default_rows.len(), 2, "70 und 30: {default_rows:?}");
    assert!(default_rows[0] < default_rows[1], "70 liegt über 30");

    let params = HashMap::from([("overbought".to_string(), 80.0)]);
    let (tuned_frame, _) = indicator_frame("rsi", params);
    let tuned_rows = rows(&tuned_frame);
    assert_eq!(tuned_rows.len(), 2);
    assert!(tuned_rows[0] < default_rows[0], "80 liegt höher als 70");
    assert_eq!(tuned_rows[1], default_rows[1], "die untere Schwelle bleibt");
}

#[test]
fn macd_gets_a_zero_line_and_an_indicator_without_levels_none() {
    let pane_top = 400.0 * (1.0 - 0.28) * 100.0;
    let dashed = |name: &str| {
        let (commands, _) = indicator_frame(name, HashMap::new());
        dash_rows(&commands)
            .into_iter()
            .filter(|(y, n)| *y as f64 > pane_top && *n > 20)
            .count()
    };
    assert_eq!(dashed("macd"), 1);
    assert_eq!(dashed("atr"), 0);
}

#[test]
fn supertrend_draws_only_the_active_side_without_connectors() {
    let (commands, panes) = indicator_frame("supertrend", HashMap::new());
    let expected: usize = panes[0]
        .series
        .lines()
        .map(|l| {
            let segments = l.breaks.iter().filter(|b| **b > 0).count() + 1;
            segments
        })
        .sum();
    let drawn = commands
        .iter()
        .filter(|c| matches!(c, RenderCommand::IndicatorLine { .. }))
        .count();
    assert!(
        panes[0].series.lines().any(|l| !l.breaks.is_empty()),
        "die Szene enthält einen Trendwechsel"
    );
    assert_eq!(
        drawn, expected,
        "ein Pfad je Trendabschnitt, kein Verbinder"
    );

    // Jede Kerze gehört genau einer Seite: die Zeiten beider Linien überlappen nicht.
    let times = |label: &str| -> Vec<_> {
        panes[0]
            .series
            .lines()
            .find(|l| l.label == label)
            .map(|l| l.points.iter().map(|p| p.0).collect())
            .unwrap_or_default()
    };
    let bull = times("bullish");
    assert!(times("bearish").iter().all(|t| !bull.contains(t)));

    assert_golden("full_frame_with_supertrend_overlay", stream(&commands));
}

#[test]
fn zigzag_connects_pivots_with_straight_segments() {
    let params = HashMap::from([
        ("depth".to_string(), 4.0),
        ("deviation_pct".to_string(), 0.5),
    ]);
    let (state, panes) = indicator_state_and_panes("zigzag", params.clone());
    let vertices = panes[0].series.values().len();
    assert!(
        (3..60).contains(&vertices),
        "nur Eckpunkte, nicht eine Stufe je Kerze: {vertices}"
    );

    let (commands, _) = indicator_frame("zigzag", params);
    let paths: Vec<usize> = commands
        .iter()
        .filter_map(|c| match c {
            RenderCommand::IndicatorLine { points, .. } => Some(points.len()),
            _ => None,
        })
        .collect();
    assert_eq!(paths.len(), 1);
    assert!(paths[0] <= vertices + 2 && paths[0] >= 2);
    assert!(
        paths[0] < state.candles().len() / 3,
        "weit weniger Stützstellen als Kerzen: {}",
        paths[0]
    );

    assert_golden("full_frame_with_zigzag_overlay", stream(&commands));
}

/// Befehle, die ein Frame mit Werkzeug-Eingabe gegenüber demselben Frame ohne sie
/// zusätzlich zeichnet — Vorschau, gesetzte Punkte, Anker.
fn overlay_commands(arm: impl FnOnce(&mut ChartState)) -> Vec<String> {
    let build = || {
        let mut generator = CandleGenerator::new(
            GeneratorConfig::crypto()
                .with_seed(42)
                .with_timeframe(Timeframe::M5),
        );
        let mut state = ChartState::new(800, 400, Timeframe::M5);
        state.set_candles(generator.generate(150));
        state.fit_to_data();
        state
    };
    let frame = |state: &mut ChartState| {
        let mut recorder = BatchRenderer::new(800, 400);
        render_chart(state, &RenderExtras::default(), &mut recorder);
        recorder
            .commands()
            .iter()
            .map(format_command)
            .collect::<Vec<_>>()
    };

    let mut plain = build();
    let base = frame(&mut plain);

    let mut state = build();
    arm(&mut state);
    let with = frame(&mut state);

    // Die Basis ist eine Teilfolge des Frames mit Eingabe; was übrig bleibt, ist neu.
    let mut rest = base.iter().peekable();
    with.into_iter()
        .filter(|line| {
            if rest.peek() == Some(&line) {
                rest.next();
                false
            } else {
                true
            }
        })
        .collect()
}

fn node_at(state: &ChartState, x: f64, y: f64) -> ToolNode {
    ToolNode::new(state.viewport.x_to_time(x), state.viewport.y_to_price(y))
}

#[test]
fn the_preview_of_a_trend_line_is_stable() {
    use kestrel_loom::tools::ToolKind;

    let extra = overlay_commands(|state| {
        state.arm_tool(Some(ToolKind::Trend));
        let first = node_at(state, 200.0, 120.0);
        state.tool_input.anchors.push(first);
        state.tool_input.preview = Some(node_at(state, 420.0, 220.0));
    });

    assert!(!extra.is_empty(), "die Vorschau zeichnet etwas");
    assert_golden("tool_preview_trend", extra.join("\n"));
}

#[test]
fn handles_of_a_selected_drawing_are_stable_and_the_hovered_one_stands_out() {
    let setup = |hover: bool| {
        move |state: &mut ChartState| {
            let from = node_at(state, 200.0, 120.0);
            let to = node_at(state, 420.0, 220.0);
            state
                .tool_manager
                .add_tool(Box::new(TrendLine::with_nodes("t".to_string(), from, to)));
            state.selected_tools = vec!["t".to_string()];
            if hover {
                state.tool_input.hover_handle = Some(("t".to_string(), 1));
            }
        }
    };
    // Die Linie selbst gehört zu beiden Frames; verglichen wird nur der Unterschied.
    let plain = overlay_commands(setup(false));
    let hovered = overlay_commands(setup(true));

    assert_ne!(
        plain, hovered,
        "der Anker unter dem Zeiger sieht anders aus"
    );
    assert_golden("tool_handles", plain.join("\n"));
    assert_golden("tool_handles_hovered", hovered.join("\n"));
}

// --- Marker und Preislinien ---

fn format_frame(commands: &[RenderCommand]) -> Vec<String> {
    commands.iter().map(format_command).collect()
}

/// Die Befehle, die `with` über `without` hinaus enthält — in ihrer Reihenfolge. So
/// hält die Fixture nur fest, was Marker oder Preislinien beitragen, nicht den ganzen
/// Frame darunter.
fn added_lines(without: &[RenderCommand], with: &[RenderCommand]) -> String {
    let mut remaining = format_frame(without);
    let mut added = Vec::new();
    for line in format_frame(with) {
        match remaining.iter().position(|l| *l == line) {
            Some(i) => {
                remaining.remove(i);
            }
            None => added.push(line),
        }
    }
    added.join("\n")
}

fn marker(
    time: kestrel_loom::core::Seconds,
    position: MarkerPosition,
    shape: MarkerShape,
) -> Marker {
    Marker {
        time,
        position,
        shape,
        color: Color::rgb(34, 197, 94),
        text: None,
        detail: None,
        id: None,
    }
}

#[test]
fn markers_sit_above_below_and_at_the_candles_and_stack() {
    let mut state = fitted(60);
    let before = frame(&mut state, &RenderExtras::default());
    let times: Vec<_> = state.candles().iter().map(|c| c.time).collect();

    let mut labelled = marker(times[30], MarkerPosition::At, MarkerShape::Square);
    labelled.text = Some("Hammer".to_string());
    state.set_markers(vec![
        marker(times[10], MarkerPosition::Above, MarkerShape::ArrowDown),
        marker(times[10], MarkerPosition::Above, MarkerShape::Circle),
        marker(times[20], MarkerPosition::Below, MarkerShape::ArrowUp),
        marker(times[20], MarkerPosition::Below, MarkerShape::ArrowUp),
        labelled,
    ]);
    let after = frame(&mut state, &RenderExtras::default());

    assert_golden(
        "markers_above_below_at_stacking",
        added_lines(&before, &after),
    );
}

#[test]
fn markers_follow_the_visible_range() {
    let mut state = fitted(60);
    let time = state.candles()[5].time;
    state.set_markers(vec![marker(
        time,
        MarkerPosition::Above,
        MarkerShape::Circle,
    )]);
    let drawn = |state: &mut ChartState| {
        frame(state, &RenderExtras::default())
            .iter()
            .filter(|c| matches!(c, RenderCommand::Circle { .. }))
            .count()
    };
    assert_eq!(drawn(&mut state), 1);
    // Den Ausschnitt hinter die Bar schieben: der Marker verschwindet.
    state.set_bars(30.0, 59.0);
    assert_eq!(drawn(&mut state), 0);
}

fn price_line(id: &str, price: f64, style: PriceLineStyle) -> PriceLine {
    PriceLine {
        id: id.to_string(),
        price,
        color: Color::rgb(239, 68, 68),
        style,
        width: 1.0,
        label: None,
        axis_label: true,
        draggable: false,
    }
}

#[test]
fn price_lines_draw_their_style_label_and_axis_box() {
    // Schmal gehalten: gestrichelte und gepunktete Linien sind viele Befehle.
    let mut generator = CandleGenerator::new(GeneratorConfig::crypto().with_seed(7));
    let mut state = ChartState::new(180, 200, Timeframe::M5);
    state.set_candles(generator.generate(30));
    state.fit_to_data();
    let before = frame(&mut state, &RenderExtras::default());
    let (lo, hi) = (state.viewport.price.min, state.viewport.price.max);
    let at = |share: f64| lo + (hi - lo) * share;

    let mut entry = price_line("entry", at(0.5), PriceLineStyle::Solid);
    entry.label = Some("Entry".to_string());
    let mut hidden_box = price_line("note", at(0.7), PriceLineStyle::Dotted);
    hidden_box.axis_label = false;
    state
        .set_price_lines(vec![
            entry,
            price_line("stop", at(0.3), PriceLineStyle::Dashed),
            hidden_box,
        ])
        .unwrap();
    let after = frame(&mut state, &RenderExtras::default());

    assert_golden(
        "price_lines_styles_and_axis_box",
        added_lines(&before, &after),
    );
}

#[test]
fn a_price_line_outside_the_view_is_not_drawn_and_does_not_widen_the_scale() {
    let mut state = fitted(60);
    let before = frame(&mut state, &RenderExtras::default());
    let range = state.viewport.price;
    state
        .set_price_lines(vec![price_line(
            "far",
            range.max * 3.0,
            PriceLineStyle::Solid,
        )])
        .unwrap();
    let after = frame(&mut state, &RenderExtras::default());
    assert_eq!(state.viewport.price, range, "die Skala bleibt");
    assert_eq!(added_lines(&before, &after), "", "nichts wird gezeichnet");
}

/// Die Spitzen der Pfeile: `IndicatorLine` mit Breite 0 ist ein Füllpolygon.
fn polygons(commands: &[RenderCommand]) -> Vec<Vec<(f64, f64)>> {
    commands
        .iter()
        .filter_map(|c| match c {
            RenderCommand::IndicatorLine { points, width, .. }
                if *width == 0.0 && points.len() == 3 =>
            {
                Some(points.clone())
            }
            _ => None,
        })
        .collect()
}

#[test]
fn an_arrow_stands_clear_of_the_high_or_the_low() {
    let mut state = fitted(60);
    let candle = state.candles()[20].clone();
    state.set_markers(vec![
        marker(candle.time, MarkerPosition::Above, MarkerShape::ArrowDown),
        marker(candle.time, MarkerPosition::Below, MarkerShape::ArrowUp),
    ]);
    let commands = frame(&mut state, &RenderExtras::default());
    let (high_y, low_y) = (
        state.viewport.price_to_y(candle.h),
        state.viewport.price_to_y(candle.l),
    );
    let arrows = polygons(&commands);
    assert_eq!(arrows.len(), 2);
    let bottom = |p: &[(f64, f64)]| p.iter().map(|q| q.1).fold(f64::MIN, f64::max);
    let top = |p: &[(f64, f64)]| p.iter().map(|q| q.1).fold(f64::MAX, f64::min);
    assert!(bottom(&arrows[0]) < high_y, "über dem Hoch");
    assert!(top(&arrows[1]) > low_y, "unter dem Tief");
}

/// Text der Preismarke am rechten Rand auf Höhe `y`.
fn price_tag_at(commands: &[RenderCommand], y: f64) -> Option<String> {
    commands.iter().find_map(|c| match c {
        RenderCommand::Text { text, x, y: ty, .. }
            if (*x - 794.0).abs() < 1e-6 && (*ty - y).abs() < 1e-6 =>
        {
            Some(text.clone())
        }
        _ => None,
    })
}

/// Ganzzahlige Preise, Marken im Zehnerabstand: das Fadenkreuz zeigt trotzdem die
/// Stellen des Instruments, solange es welche hat.
fn two_decimal_state() -> ChartState {
    let mut state = ChartState::new(800, 400, Timeframe::M5);
    let candles: Vec<_> = (0..60)
        .map(|i| {
            let base = 100.0 + f64::from(i % 20);
            Candle::new(
                kestrel_loom::core::Seconds::new(1_000_200 + i64::from(i) * 300),
                base,
                base + 8.25,
                base - 6.5,
                base + 1.37,
                10.0,
            )
        })
        .collect();
    state.set_candles(candles);
    state.fit_to_data();
    state.options.show_last_price = false;
    state.update_crosshair(300.0, 120.0);
    state
}

#[test]
fn the_crosshair_uses_the_instrument_precision_not_the_tick_decimals() {
    let mut state = two_decimal_state();
    assert_eq!(state.data_decimals(), 2);
    let commands = frame(&mut state, &RenderExtras::default());
    let tag = price_tag_at(&commands, 120.0).expect("Preismarke");
    assert_eq!(tag.split('.').nth(1).map(str::len), Some(2), "{tag}");
}

#[test]
fn an_explicit_price_format_drives_every_label() {
    let mut state = two_decimal_state();
    state
        .set_price_format(kestrel_loom::core::PriceFormat {
            decimals: Some(4),
            tick_size: None,
        })
        .unwrap();
    let commands = frame(&mut state, &RenderExtras::default());
    let tag = price_tag_at(&commands, 120.0).expect("Preismarke");
    assert_eq!(tag.split('.').nth(1).map(str::len), Some(4), "{tag}");
    // Auch die Achsenmarken tragen vier Stellen.
    let axis = commands.iter().find_map(|c| match c {
        RenderCommand::Text { text, x, y, .. }
            if (*x - 794.0).abs() < 1e-6 && (*y - 120.0).abs() > 1.0 =>
        {
            Some(text.clone())
        }
        _ => None,
    });
    assert_eq!(axis.unwrap().split('.').nth(1).map(str::len), Some(4));
}

#[test]
fn a_tick_size_snaps_the_crosshair_price() {
    let mut state = two_decimal_state();
    state
        .set_price_format(kestrel_loom::core::PriceFormat {
            decimals: None,
            tick_size: Some(0.25),
        })
        .unwrap();
    let commands = frame(&mut state, &RenderExtras::default());
    let tag: f64 = price_tag_at(&commands, 120.0)
        .expect("Preismarke")
        .parse()
        .unwrap();
    assert!(((tag / 0.25).round() * 0.25 - tag).abs() < 1e-9, "{tag}");
}

#[test]
fn an_invalid_price_format_is_rejected_and_keeps_the_old_one() {
    let mut state = two_decimal_state();
    let bad = kestrel_loom::core::PriceFormat {
        decimals: Some(9),
        tick_size: None,
    };
    assert!(state.set_price_format(bad).is_err());
    let zero = kestrel_loom::core::PriceFormat {
        decimals: None,
        tick_size: Some(0.0),
    };
    assert!(state.set_price_format(zero).is_err());
    assert_eq!(
        state.price_format,
        kestrel_loom::core::PriceFormat::default()
    );
}

// --- Erklärungsebene: Regime-Bänder und Score-Streifen ---

fn regime_band(
    state: &ChartState,
    first: usize,
    after_last: usize,
    kind: &str,
) -> kestrel_loom::core::RegimeBand {
    let time = |bar: usize| state.candles()[bar].time;
    kestrel_loom::core::RegimeBand {
        from: time(first),
        to: time(after_last),
        kind: kind.to_string(),
        color: None,
        label: None,
    }
}

/// Ein Kerzendocht: kurze senkrechte Linie (Gitterlinien laufen über die ganze Höhe).
fn is_candle(command: &RenderCommand) -> bool {
    matches!(
        command,
        RenderCommand::Line { x1, y1, x2, y2, .. } if x1 == x2 && (y2 - y1).abs() < 100.0
    )
}

/// Breite der Preisachsenspalte: ihr deckendes Rechteck ist so hoch wie der Preischart
/// und kein Band.
const AXIS_COLUMN_X: f64 = 736.0;

#[test]
fn regime_bands_are_drawn_behind_the_candles_on_the_bars_they_cover() {
    let mut state = fitted(60);
    let before = frame(&mut state, &RenderExtras::default());
    let mut labelled = regime_band(&state, 30, 50, "trend-down");
    labelled.label = Some("Abwärts".to_string());
    let bands = vec![regime_band(&state, 5, 30, "range"), labelled];
    state.set_regime(bands).unwrap();
    let after = frame(&mut state, &RenderExtras::default());

    assert_golden("regime_bands_behind_candles", added_lines(&before, &after));

    // Reihenfolge: die Bänder kommen vor der ersten Kerze und vor dem Volumen.
    let first_candle = after.iter().position(is_candle).expect("Kerzen");
    let band_rects: Vec<(usize, f64, f64)> = after
        .iter()
        .enumerate()
        .filter_map(|(i, c)| match c {
            RenderCommand::Rect {
                x, width, height, ..
            } if *height == 400.0 && *x < AXIS_COLUMN_X => Some((i, *x, *width)),
            _ => None,
        })
        .collect();
    assert_eq!(band_rects.len(), 2, "{band_rects:?}");
    assert!(band_rects.iter().all(|(i, _, _)| *i < first_candle));

    // Das erste Band reicht von der linken Kante der Bar 5 bis zur rechten der Bar 29;
    // das zweite beginnt genau dort, ohne Lücke.
    let vp = &state.viewport;
    let (a, b) = (band_rects[0], band_rects[1]);
    assert!((a.1 - vp.bar_to_x(4.5)).abs() < 1e-9);
    assert!((a.1 + a.2 - vp.bar_to_x(29.5)).abs() < 1e-9);
    assert!((b.1 - (a.1 + a.2)).abs() < 1e-9);
}

#[test]
fn regime_bands_follow_the_visible_range_and_clear() {
    let mut state = fitted(60);
    let band = regime_band(&state, 5, 15, "trend-up");
    state.set_regime(vec![band]).unwrap();
    let bands_drawn = |state: &mut ChartState| {
        frame(state, &RenderExtras::default())
            .iter()
            .filter(|c| {
                matches!(c, RenderCommand::Rect { x, height, .. }
                    if *height == 400.0 && *x < AXIS_COLUMN_X)
            })
            .count()
    };
    assert_eq!(bands_drawn(&mut state), 1);
    state.set_bars(30.0, 59.0);
    assert_eq!(bands_drawn(&mut state), 0, "außerhalb des Ausschnitts");
    state.set_bars(0.0, 59.0);
    assert_eq!(bands_drawn(&mut state), 1);
    state.clear_regime();
    assert_eq!(bands_drawn(&mut state), 0);
}

fn strip_values(state: &ChartState, bars: std::ops::Range<usize>) -> Vec<(i64, f64)> {
    bars.map(|bar| {
        let phase = bar as f64 / 6.0;
        (state.candles()[bar].time.get(), phase.sin())
    })
    .collect()
}

fn score_strip(values: Vec<(i64, f64)>, height: f64) -> kestrel_loom::core::ScoreStrip {
    kestrel_loom::core::ScoreStrip {
        values: values
            .into_iter()
            .map(|(time, value)| kestrel_loom::core::ScoreValue {
                time: kestrel_loom::core::Seconds::new(time),
                value,
            })
            .collect(),
        min: -1.0,
        max: 1.0,
        colors: Some([
            Color::rgb(220, 60, 60),
            Color::rgb(120, 120, 120),
            Color::rgb(60, 200, 90),
        ]),
        height,
    }
}

#[test]
fn the_score_strip_draws_one_cell_per_bar_above_the_time_axis() {
    let mut state = fitted(60);
    let before = frame(&mut state, &RenderExtras::default());
    let values = strip_values(&state, 10..40);
    state
        .set_score_strip(Some(score_strip(values, 12.0)))
        .unwrap();
    let after = frame(&mut state, &RenderExtras::default());

    // Zeitachse (20) und Zeitleiste liegen unter dem Streifen.
    let below = 20.0 + SCROLLBAR_HEIGHT;
    assert_eq!(state.viewport.pane_inset, below + 12.0);
    let top = 400.0 - below - 12.0;
    let cells: Vec<(f64, f64)> = after
        .iter()
        .filter_map(|c| match c {
            RenderCommand::Rect {
                x,
                y,
                width,
                height,
                ..
            } if *y == top && *height == 12.0 => Some((*x, *width)),
            _ => None,
        })
        .collect();
    assert_eq!(cells.len(), 30, "eine Zelle je Bar mit Wert");
    // Die Zellen stoßen ohne Naht aneinander.
    for pair in cells.windows(2) {
        assert!((pair[0].0 + pair[0].1 - pair[1].0).abs() < 1e-9, "{pair:?}");
    }
    // Die Kerzen sind kleiner geworden: der Preischart hat den Platz abgegeben.
    assert!(
        added_lines(&before, &after).contains(&format!(
            "text (794.00,{:.2}) size=9.00 \"Score\"",
            top + 6.0
        )),
        "{}",
        added_lines(&before, &after)
    );
    assert_golden("score_strip_cells", cells_text(&after, top));
}

/// Nur die Streifenzellen und ihre Beschriftung, als stabiler Text.
fn cells_text(commands: &[RenderCommand], top: f64) -> String {
    commands
        .iter()
        .filter(|c| match c {
            RenderCommand::Rect { y, height, .. } => *y == top && *height < 40.0,
            RenderCommand::Text { text, .. } => text == "Score",
            _ => false,
        })
        .map(format_command)
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn the_score_strip_takes_its_height_from_the_price_chart_and_keeps_the_panes() {
    let pane = |id: &str| {
        let mut p = IndicatorPane::new(id, "rsi", HashMap::new(), 0.28).unwrap();
        update_indicator_panes(std::slice::from_mut(&mut p), &[]);
        p
    };
    let rsi = vec![pane("pane-rsi")];

    let mut state = fitted(120);
    let mut panes = rsi;
    update_indicator_panes(&mut panes, state.candles());
    let extras = RenderExtras {
        indicator_panes: &panes,
        ..RenderExtras::default()
    };
    let without = frame(&mut state, &extras);
    let main_without = 400.0 - state.viewport.pane_inset;

    let values = strip_values(&state, 0..120);
    state
        .set_score_strip(Some(score_strip(values, 16.0)))
        .unwrap();
    let with = frame(&mut state, &extras);
    let main_with = 400.0 - state.viewport.pane_inset;

    // Der Preischart verliert genau die Streifenhöhe …
    assert_eq!(main_without - main_with, 16.0);
    // … und der Streifen sitzt auf der Kante zum ersten Pane.
    let region = 400.0 * (1.0 - 0.28);
    assert_eq!(main_with, region - 16.0);
    let strip_rows = with
        .iter()
        .filter(|c| matches!(c, RenderCommand::Rect { y, height, .. } if *y == region - 16.0 && *height == 16.0))
        .count();
    assert!(strip_rows > 0);
    // Die Pane-Fläche liegt unverändert: dieselben Hintergrundrechtecke wie zuvor.
    let pane_backgrounds = |commands: &[RenderCommand]| -> Vec<String> {
        commands
            .iter()
            .filter(|c| matches!(c, RenderCommand::Rect { y, .. } if *y == region))
            .map(format_command)
            .collect()
    };
    assert_eq!(pane_backgrounds(&without), pane_backgrounds(&with));
    assert!(!pane_backgrounds(&with).is_empty());
}

#[test]
fn the_axis_zone_and_crosshair_follow_the_strip() {
    use kestrel_loom::core::{IndicatorPane as Pane, Seconds};
    let panes: Vec<Pane> = Vec::new();
    let mut state = fitted(60);
    let values = strip_values(&state, 0..60);
    state
        .set_score_strip(Some(score_strip(values, 12.0)))
        .unwrap();
    frame(
        &mut state,
        &RenderExtras {
            indicator_panes: &panes,
            ..RenderExtras::default()
        },
    );

    // Der Wert unter dem Fadenkreuz steht im Abruf, mit der Bar-Zeit.
    let time = state.candles()[20].time;
    let reading = state.score_at(Seconds::new(time.get() + 30)).unwrap();
    assert_eq!(reading.time, time);
    assert!((reading.value - (20.0_f64 / 6.0).sin()).abs() < 1e-12);
}

#[test]
fn removing_the_strip_restores_the_full_price_chart() {
    let mut state = fitted(60);
    let values = strip_values(&state, 0..60);
    state
        .set_score_strip(Some(score_strip(values, 12.0)))
        .unwrap();
    frame(&mut state, &RenderExtras::default());
    assert!(state.viewport.pane_inset > 0.0);
    state.set_score_strip(None).unwrap();
    frame(&mut state, &RenderExtras::default());
    assert_eq!(state.viewport.pane_inset, 0.0);
}

// --- Höherer Zeitrahmen ---

fn htf_overlay(style: &str, levels: &str) -> kestrel_loom::core::HtfOverlay {
    serde_json::from_str(&format!(
        r#"{{ "timeframe": "1h", "style": "{style}", "levels": {levels} }}"#
    ))
    .unwrap()
}

#[test]
fn htf_boxes_sit_above_the_regime_bands_and_behind_the_candles() {
    let mut state = fitted(60);
    let band = regime_band(&state, 0, 59, "range");
    state.set_regime(vec![band]).unwrap();
    let before = frame(&mut state, &RenderExtras::default());
    state.set_htf(Some(htf_overlay("boxes", "[]"))).unwrap();
    let after = frame(&mut state, &RenderExtras::default());

    assert_golden("htf_boxes", added_lines(&before, &after));

    let first_candle = after.iter().position(is_candle).expect("Kerzen");
    let band_at = after
        .iter()
        .position(|c| matches!(c, RenderCommand::Rect { height, .. } if *height == 400.0))
        .expect("Band");
    let htf_rects: Vec<usize> = after
        .iter()
        .enumerate()
        .filter(|(i, c)| {
            *i > band_at && *i < first_candle && matches!(c, RenderCommand::Rect { .. })
        })
        .map(|(i, _)| i)
        .collect();
    // 60 Fünf-Minuten-Bars liegen in sechs Stundenabschnitten (die Kerzen beginnen mitten
    // in einer Stunde): je Abschnitt Spanne und Körper.
    assert!(htf_rects.len() >= 12, "{}", htf_rects.len());
}

#[test]
fn htf_levels_run_from_the_current_bucket_to_the_right_edge() {
    let mut state = fitted(60);
    let before = frame(&mut state, &RenderExtras::default());
    state
        .set_htf(Some(htf_overlay(
            "outline",
            r#"["prevHigh", "prevLow", "open"]"#,
        )))
        .unwrap();
    let after = frame(&mut state, &RenderExtras::default());
    assert_golden("htf_outline_and_levels", added_lines(&before, &after));

    let texts: Vec<&str> = after
        .iter()
        .filter_map(|c| match c {
            RenderCommand::Text { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    for label in ["P1h H", "P1h L", "1h open"] {
        assert!(texts.contains(&label), "{label} fehlt: {texts:?}");
    }
}

#[test]
fn a_linked_crosshair_is_a_vertical_line_without_labels() {
    let mut state = fitted(60);
    let before = frame(&mut state, &RenderExtras::default());
    let time = state.candles()[20].time;
    state.set_crosshair_time(Some(time));
    let after = frame(&mut state, &RenderExtras::default());
    assert_golden("crosshair_foreign_time", added_lines(&before, &after));
    let x = state.viewport.bar_to_x(20.0);
    assert!(after.iter().any(|c| matches!(
        c,
        RenderCommand::Line { x1, x2, .. } if x1 == x2 && (*x1 - x).abs() < 1e-9
    )));
    let texts = |frame: &[RenderCommand]| {
        frame
            .iter()
            .filter(|c| matches!(c, RenderCommand::Text { .. }))
            .count()
    };
    assert_eq!(texts(&before), texts(&after), "weder Preis- noch Zeitmarke");

    // Ein eigenes Fadenkreuz hat Vorrang; ohne Zeit verschwindet die Linie.
    state.set_crosshair_time(None);
    let cleared = frame(&mut state, &RenderExtras::default());
    assert_eq!(format_frame(&before), format_frame(&cleared));
}
