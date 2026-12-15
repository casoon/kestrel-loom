//! Tests der WASM-Fassade.
//!
//! Laufen über `wasm-pack test --node`: alles hier kommt ohne Canvas und ohne DOM
//! aus, also ohne Browser. Was einen angehängten Canvas braucht — Zeichnen,
//! Pixelverhältnis —, bleibt der Demo und der Einbindung vorbehalten.
//!
//! Bis 2026-09-09 hatte die Fassade gar keine Tests; der `resize`-Fehler
//! (`plan/spezifikation/04-befunde.md` B4) fiel deshalb erst im Browser auf.

use kestrel_loom_wasm::WasmChart;
use wasm_bindgen_test::*;

fn candles(n: usize) -> String {
    let mut out = String::from("[");
    let mut price = 100.0f64;
    for i in 0..n {
        let time = 1_600_000_000i64 + i as i64 * 300;
        let close = price + ((i % 7) as f64 - 3.0) * 0.2;
        out.push_str(&format!(
            "{}{{\"time\":{},\"o\":{},\"h\":{},\"l\":{},\"c\":{},\"v\":100}}",
            if i == 0 { "" } else { "," },
            time,
            price,
            price.max(close) + 0.3,
            price.min(close) - 0.3,
            close
        ));
        price = close;
    }
    out.push(']');
    out
}

fn chart_with_data(n: usize) -> WasmChart {
    let mut chart = WasmChart::new(800, 400, "5m").expect("Chart baubar");
    chart.set_candles(&candles(n)).expect("Kerzen annehmbar");
    chart
}

#[wasm_bindgen_test]
fn a_fresh_chart_needs_a_first_frame() {
    let chart = WasmChart::new(800, 400, "5m").unwrap();
    assert!(chart.is_dirty(), "der erste Frame muss gezeichnet werden");
}

#[wasm_bindgen_test]
fn candles_arrive_and_come_back() {
    let chart = chart_with_data(50);
    let json = chart.get_candles();
    assert!(json.contains("1600000000"), "Zeitstempel bleiben erhalten");
}

#[wasm_bindgen_test]
fn malformed_candles_are_rejected() {
    let mut chart = WasmChart::new(800, 400, "5m").unwrap();
    assert!(chart.set_candles("kein json").is_err());
}

/// Regression zu B4: Nach einer Größenänderung muss neu gezeichnet werden.
///
/// Der Browser leert den Canvas beim Setzen von `width`/`height`; bliebe der
/// Zustand sauber, käme `render()` sofort zurück und das Bild bliebe schwarz.
#[wasm_bindgen_test]
fn resizing_requires_a_redraw() {
    let mut chart = chart_with_data(50);
    chart.render().ok(); // ohne Canvas ein No-op, setzt den Zustand aber sauber
    chart.fit_to_data();
    let _ = chart.export_state();

    chart.resize(1000, 500).unwrap();
    assert!(
        chart.is_dirty(),
        "eine Größenänderung verlangt einen neuen Frame"
    );

    let viewport = format!("{:?}", chart.get_viewport_info());
    assert!(
        viewport.contains("1000"),
        "neue Breite im Viewport: {viewport}"
    );
}

/// Zeitfenster aus `getViewportInfo` — die Fassade liefert JSON als String.
fn time_span(chart: &WasmChart) -> i64 {
    let json = chart
        .get_viewport_info()
        .as_string()
        .expect("getViewportInfo liefert einen String");
    let value: serde_json::Value = serde_json::from_str(&json).expect("gültiges JSON");
    value["time"]["end"].as_i64().unwrap() - value["time"]["start"].as_i64().unwrap()
}

/// Der Befund vom 2026-09-16: jedes Rad-Ereignis zoomte um feste 10 %, also
/// zoomte ein Wischer der Magic Mouse dutzendfach. Ein Wischer darf den Zoom
/// gar nicht anfassen.
#[wasm_bindgen_test]
fn a_trackpad_swipe_does_not_zoom() {
    let mut chart = chart_with_data(200);
    let before = time_span(&chart);

    for step in 0..25 {
        chart.on_wheel(400.0, 200.0, 6.0, 0.0, false, 0, step as f64 * 16.0);
    }

    assert_eq!(
        before,
        time_span(&chart),
        "ein horizontaler Wischer verschiebt, er zoomt nicht"
    );
}

#[wasm_bindgen_test]
fn a_classic_wheel_notch_zooms() {
    let mut chart = chart_with_data(200);
    let before = time_span(&chart);

    chart.on_wheel(400.0, 200.0, 0.0, -100.0, false, 0, 0.0);

    assert!(
        time_span(&chart) < before,
        "hochscrollen mit dem Rad zoomt hinein"
    );
}

#[wasm_bindgen_test]
fn a_pinch_zooms_despite_a_small_delta() {
    let mut chart = chart_with_data(200);
    let before = time_span(&chart);

    chart.on_wheel(400.0, 200.0, 0.0, -4.0, true, 0, 0.0);

    assert!(
        time_span(&chart) < before,
        "ctrlKey ist das Pinch-Signal des Browsers"
    );
}

/// Kerzen mit einer 49-Stunden-Handelspause in der Mitte.
fn candles_with_a_weekend(before: usize, after: usize) -> String {
    let hour = 3600i64;
    let mut times: Vec<i64> = (0..before as i64)
        .map(|i| 1_789_084_800 + i * hour)
        .collect();
    let close = *times.last().unwrap();
    times.extend((1..=after as i64).map(|i| close + 49 * hour + i * hour));

    let mut out = String::from("[");
    for (i, time) in times.iter().enumerate() {
        out.push_str(&format!(
            "{}{{\"time\":{},\"o\":100,\"h\":101,\"l\":99,\"c\":100.5,\"v\":100}}",
            if i == 0 { "" } else { "," },
            time
        ));
    }
    out.push(']');
    out
}

/// Der Befund aus `plan/spezifikation/02-bar-index-achse.md`: auf der Zeitachse bekam eine
/// 49-Stunden-Pause 49 Bar-Breiten Platz, im Chart klaffte eine Lücke.
#[wasm_bindgen_test]
fn a_trading_break_does_not_open_a_gap() {
    let mut chart = WasmChart::new(800, 400, "1h").expect("Chart baubar");
    chart
        .set_candles(&candles_with_a_weekend(10, 10))
        .expect("Kerzen annehmbar");

    let hour = 3600i64;
    let friday_close = 1_789_084_800 + 9 * hour;

    let across_the_break =
        chart.time_to_x(friday_close + 50 * hour) - chart.time_to_x(friday_close);
    let between_two_bars = chart.time_to_x(hour) - chart.time_to_x(0);

    assert!(
        (across_the_break - between_two_bars).abs() < 0.001,
        "über die Pause {across_the_break} px, zwischen zwei Bars {between_two_bars} px"
    );
}

#[wasm_bindgen_test]
fn known_candle_styles_are_accepted_and_unknown_ones_refused() {
    let mut chart = chart_with_data(20);
    for style in [
        "candlestick",
        "ohlc",
        "hollow",
        "line",
        "area",
        "heikinashi",
        "renko:0.5",
        "footprint",
    ] {
        assert!(
            chart.set_candle_style(style).is_ok(),
            "{style} sollte bekannt sein"
        );
    }
    assert!(chart.set_candle_style("gibtsnicht").is_err());
}

#[wasm_bindgen_test]
fn the_indicator_catalogue_is_reachable_from_javascript() {
    let json = WasmChart::available_indicators();
    assert!(json.starts_with('['));
    assert!(json.contains("\"rsi\""), "Katalog enthält rsi: {json}");
}

#[wasm_bindgen_test]
fn an_unknown_indicator_is_refused_instead_of_ignored() {
    let mut chart = chart_with_data(60);
    assert!(chart.add_indicator_pane("rsi", "{}").is_ok());
    assert!(
        chart.add_indicator_pane("gibtsnicht", "{}").is_err(),
        "ein stillschweigend weggelassener Indikator wäre schlimmer als ein Fehler"
    );
}

#[wasm_bindgen_test]
fn an_overlay_has_no_pane_and_costs_no_height() {
    let mut chart = chart_with_data(60);
    assert!(WasmChart::indicator_has_own_pane("rsi"));
    assert!(!WasmChart::indicator_has_own_pane("ema"));
    assert_eq!(chart.add_indicator_pane("ema", "{}").unwrap(), "pane-ema");
    assert_eq!(chart.add_indicator_pane("rsi", "{}").unwrap(), "pane-rsi");
    let layout: serde_json::Value = serde_json::from_str(&chart.get_pane_layout()).unwrap();
    let ids: Vec<_> = layout
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["id"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(
        ids,
        ["main", "pane-rsi"],
        "Overlay taucht im Pane-Layout nicht auf"
    );
}

#[wasm_bindgen_test]
fn every_indicator_line_reports_the_colour_it_is_drawn_in() {
    let mut chart = chart_with_data(80);
    chart.add_indicator_pane("bb", "{}").unwrap();
    chart.add_indicator_pane("macd", "{}").unwrap();
    let list: serde_json::Value = serde_json::from_str(&chart.get_indicator_lines()).unwrap();
    let list = list.as_array().unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0]["placement"], "overlay");
    assert_eq!(list[1]["placement"], "pane");
    for indicator in list {
        let lines = indicator["lines"].as_array().unwrap();
        assert!(
            lines.len() > 1,
            "{} hat mehrere Linien",
            indicator["indicatorId"]
        );
        let colours: std::collections::HashSet<_> =
            lines.iter().map(|l| l["color"].as_str().unwrap()).collect();
        assert_eq!(colours.len(), lines.len().min(4), "Linien unterscheidbar");
    }
    chart.set_theme(false);
    let light = chart.get_indicator_lines();
    chart.set_theme(true);
    assert_ne!(
        chart.get_indicator_lines(),
        light,
        "das Theme wechselt die Linienfarben"
    );
}

#[wasm_bindgen_test]
fn volume_is_off_until_the_caller_asks_for_it() {
    let mut chart = chart_with_data(60);
    assert!(!chart.get_show_volume());
    chart.set_show_volume(true);
    assert!(chart.get_show_volume());
}

#[wasm_bindgen_test]
fn indicator_parameters_must_be_numbers() {
    let mut chart = chart_with_data(60);
    assert!(chart.add_indicator_pane("rsi", "{\"rsi_len\": 21}").is_ok());
    assert!(chart
        .add_indicator_pane("rsi", "{\"rsi_len\": \"lang\"}")
        .is_err());
    assert!(
        chart.add_indicator_pane("rsi", "").is_ok(),
        "leer = Standard"
    );
}

#[wasm_bindgen_test]
fn a_scene_can_be_set_and_cleared() {
    let mut chart = chart_with_data(20);
    let scene = r#"{"panes":[{"id":"p","height_ratio":1.0,"axes":[],"objects":[]}]}"#;
    assert!(chart.set_scene(scene).is_ok());
    assert!(chart.set_scene("").is_ok(), "leer entfernt sie wieder");
    assert!(chart.set_scene("{kaputt").is_err());
}

#[wasm_bindgen_test]
fn state_survives_an_export_import_roundtrip() {
    let mut chart = chart_with_data(100);
    chart.fit_to_data();
    let before = format!("{:?}", chart.get_viewport_info());
    let json = chart.export_state().unwrap();
    assert!(
        !json.contains("\"candles\""),
        "der Zustand trägt keine Daten: {json}"
    );

    // Die Kerzen holt sich die Einbettung selbst; der Zustand legt nur die Ansicht darüber.
    let mut restored = chart_with_data(100);
    restored.import_state(&json).unwrap();

    assert_eq!(format!("{:?}", restored.get_viewport_info()), before);
}

#[wasm_bindgen_test]
fn state_carries_indicators_tools_view_options_and_annotations() {
    let mut chart = chart_with_data(100);
    chart
        .add_indicator_instance("ema", r#"{"period":20}"#, "fast")
        .unwrap();
    chart.add_indicator_pane("rsi", "{}").unwrap();
    chart.create_horizontal_line("h", 100.5).unwrap();
    chart.set_show_volume(true);
    chart.set_log_scale(true);
    chart.set_wheel_mode("page").unwrap();
    chart.set_magnet_mode("weak").unwrap();
    chart.set_indicator_artifacts_enabled(true);
    chart.set_timezone(60);
    chart.set_price_format(r#"{"decimals":3}"#).unwrap();
    chart.set_theme(false);
    chart
        .set_markers(
            r##"[{"time":1600000600,"position":"above","shape":"circle","color":"#ff0000"}]"##,
        )
        .unwrap();
    chart
        .set_price_lines(r##"[{"id":"stop","price":99.5,"color":"#00ff00"}]"##)
        .unwrap();
    let json = chart.export_state().unwrap();

    let mut restored = chart_with_data(100);
    restored.import_state(&json).unwrap();
    assert_eq!(restored.export_state().unwrap(), json);
    assert!(restored.get_show_volume() && restored.is_log_scale());
    assert_eq!(restored.get_magnet_mode(), "weak");
    assert_eq!(restored.get_timezone_offset(), 60);
    assert_eq!(restored.get_price_format(), r#"{"decimals":3}"#);
    assert!(restored.get_indicator_lines().contains("fast"));
    assert!(restored.get_tools().contains("\"h\""));
    assert!(restored.get_markers().contains("circle"));
    assert!(restored.get_price_lines().contains("stop"));

    // Bad input leaves the chart as it was.
    assert!(restored
        .import_state(r#"{"v":2,"view":{"nope":1}}"#)
        .is_err());
    assert_eq!(restored.export_state().unwrap(), json);
}

#[wasm_bindgen_test]
fn the_earlier_export_with_candles_still_imports() {
    let v1 = {
        let chart = chart_with_data(40);
        let mut state = kestrel_loom::ChartState::new(800, 400, kestrel_loom::Timeframe::M5);
        let candles: Vec<kestrel_loom::Candle> =
            serde_json::from_str(&chart.get_candles()).unwrap();
        state.set_candles(candles);
        state.export().unwrap()
    };
    let mut fresh = WasmChart::new(800, 400, "5m").unwrap();
    fresh.import_state(&v1).unwrap();
    assert!(fresh.get_candles().contains("1600000000"));
}

#[wasm_bindgen_test]
fn the_url_form_roundtrips() {
    let mut chart = chart_with_data(100);
    chart.add_indicator_pane("ema", r#"{"period":9}"#).unwrap();
    chart.set_show_volume(true);
    let json = chart.export_state().unwrap();
    let url = chart.export_state_url().unwrap();
    assert!(url.len() < json.len(), "kürzer als das JSON");

    let mut restored = chart_with_data(100);
    restored.import_state_url(&url).unwrap();
    assert_eq!(restored.export_state().unwrap(), json);
    assert!(restored.import_state_url("***").is_err());
}

#[wasm_bindgen_test]
fn state_export_works_during_a_replay_and_import_is_refused() {
    let mut chart = chart_with_data(100);
    chart.add_indicator_pane("ema", "{}").unwrap();
    chart.replay_start(1_600_000_000 + 50 * 300).unwrap();
    let json = chart.export_state().unwrap();
    assert!(json.contains("pane-ema") && !json.contains("\"range\""));
    assert!(chart.import_state(&json).is_err());
}

#[wasm_bindgen_test]
fn the_chart_describes_itself_in_two_languages() {
    let mut chart = chart_with_data(60);
    chart.add_indicator_pane("ema", r#"{"period":5}"#).unwrap();
    let en = chart
        .get_description("en", Some("TEST".into()), false)
        .unwrap();
    assert!(en.starts_with("TEST, 5m chart: 60 bars"), "{en}");
    assert!(en.contains("Indicators at the last bar: ema(5)"), "{en}");
    let de = chart.get_description("de-DE", None, false).unwrap();
    assert!(de.starts_with("Chart 5m: 60 Bars"), "{de}");
    let short = chart
        .get_description("en", Some("TEST".into()), true)
        .unwrap();
    assert!(
        short.starts_with("TEST 5m: close") && !short.contains('\n'),
        "{short}"
    );
    assert!(chart.get_description("fr", None, false).is_err());
    assert_eq!(
        en,
        chart
            .get_description("en", Some("TEST".into()), false)
            .unwrap()
    );
}

#[wasm_bindgen_test]
fn the_data_table_lists_the_visible_bars() {
    let mut chart = chart_with_data(60);
    chart.add_indicator_pane("ema", r#"{"period":5}"#).unwrap();
    let table: serde_json::Value =
        serde_json::from_str(&chart.get_data_table(10, "en").unwrap()).unwrap();
    assert_eq!(table["rows"].as_array().unwrap().len(), 10);
    assert_eq!(table["truncated"], true);
    assert_eq!(table["columns"][0], "Time");
    assert_eq!(table["columns"][6], "ema(5)");
    let de: serde_json::Value =
        serde_json::from_str(&chart.get_data_table(10, "de").unwrap()).unwrap();
    assert_eq!(de["columns"][1], "Eröffnung");
}

#[wasm_bindgen_test]
fn tools_with_the_same_id_replace_each_other() {
    let mut chart = chart_with_data(20);
    chart.create_horizontal_line("dup", 100.0).unwrap();
    chart.create_horizontal_line("dup", 102.0).unwrap();

    let tools = chart.get_tools();
    assert_eq!(
        tools.matches("\"dup\"").count(),
        1,
        "eine ID, ein Werkzeug: {tools}"
    );
}

#[wasm_bindgen_test]
fn two_finger_pinch_zooms_in() {
    let mut chart = chart_with_data(200);
    let before = time_span(&chart);

    chart.on_touch_pinch(400.0, 200.0, 1.5, 0.0);

    assert!(
        time_span(&chart) < before,
        "auseinanderziehen muss hineinzoomen"
    );
}

/// Ein Finger auf dem Touchscreen hat keinen System-Nachlauf; `tick` liefert ihn.
#[wasm_bindgen_test]
fn a_released_touch_swipe_glides_after_the_gesture() {
    let mut chart = chart_with_data(200);

    chart.on_touch_start(400.0, 200.0, 0.0);
    for step in 1..=3 {
        chart.on_touch_move(400.0 - step as f64 * 20.0, 200.0, step as f64 * 16.0);
    }
    chart.on_touch_end(340.0, 200.0, 48.0);
    let at_rest = chart.x_to_time(400.0);

    assert!(
        chart.tick(64.0),
        "der Nachlauf muss den Ausschnitt weiterziehen"
    );
    assert_ne!(
        chart.x_to_time(400.0),
        at_rest,
        "der sichtbare Ausschnitt hat sich bewegt"
    );
}

/// macOS liefert das Ausrollen eines Trackpad-Wischers selbst als Rad-Ereignisse.
#[wasm_bindgen_test]
fn a_trackpad_swipe_has_no_glide_of_its_own() {
    let mut chart = chart_with_data(200);

    for step in 0..3 {
        chart.on_wheel(400.0, 200.0, 8.0, 0.0, false, 0, step as f64 * 16.0);
    }
    let at_rest = chart.x_to_time(400.0);

    let _ = chart.tick(300.0);
    assert!(!chart.tick(316.0));
    assert_eq!(chart.x_to_time(400.0), at_rest);
}

#[wasm_bindgen_test]
fn the_scrollbar_reports_a_cursor() {
    let chart = chart_with_data(200);

    // Die Leiste liegt über der Zeitachse am unteren Rand (Höhe 400,
    // Zeitachse 20 px, Leiste 10 px hoch → y ≈ 370–380).
    let cursor = chart.scrollbar_cursor_at(400.0, 375.0);
    assert!(
        !cursor.is_empty(),
        "über der Zeitleiste muss eine Cursor-Form gemeldet werden"
    );
    assert_eq!(
        chart.scrollbar_cursor_at(400.0, 10.0),
        "",
        "außerhalb der Leiste keine Form"
    );
}

#[wasm_bindgen_test]
fn a_palette_is_accepted_and_bad_input_rejected() {
    let mut chart = chart_with_data(20);
    chart
        .set_palette(r##"{"bg":"#202124","up":"#2e7d32","line":"#1565c0"}"##)
        .expect("gültige Palette");
    assert!(chart.is_dirty());
    assert!(chart.set_palette(r##"{"bg":"keine Farbe"}"##).is_err());
    assert!(chart.set_palette(r##"{"unbekannt":"#ffffff"}"##).is_err());
}

fn layout_ids(chart: &WasmChart) -> Vec<String> {
    let layout: serde_json::Value = serde_json::from_str(&chart.get_pane_layout()).unwrap();
    layout
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["id"].as_str().unwrap().to_string())
        .collect()
}

#[wasm_bindgen_test]
fn an_indicator_can_exist_several_times() {
    let mut chart = chart_with_data(80);
    assert_eq!(
        chart.add_indicator_pane("ema", "{\"period\": 20}").unwrap(),
        "pane-ema"
    );
    assert_eq!(
        chart.add_indicator_pane("ema", "{\"period\": 50}").unwrap(),
        "pane-ema-2"
    );
    assert_eq!(chart.add_indicator_pane("rsi", "{}").unwrap(), "pane-rsi");
    assert_eq!(chart.add_indicator_pane("rsi", "{}").unwrap(), "pane-rsi-2");
    assert_eq!(layout_ids(&chart), ["main", "pane-rsi", "pane-rsi-2"]);

    let list: serde_json::Value = serde_json::from_str(&chart.get_indicator_lines()).unwrap();
    let ema_colours: Vec<_> = list
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["indicatorId"] == "ema")
        .map(|i| i["lines"][0]["color"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(ema_colours.len(), 2);
    assert_ne!(
        ema_colours[0], ema_colours[1],
        "jede Instanz eine eigene Farbe"
    );

    // Entfernen und Höhe wirken je ID.
    assert!(chart.remove_pane("pane-rsi"));
    assert_eq!(layout_ids(&chart), ["main", "pane-rsi-2"]);
    assert!(chart.remove_pane("pane-ema-2"));
    assert_eq!(chart.add_indicator_pane("ema", "{}").unwrap(), "pane-ema-2");
}

#[wasm_bindgen_test]
fn an_explicit_id_is_kept_and_replaced_on_reuse() {
    let mut chart = chart_with_data(80);
    assert_eq!(
        chart
            .add_indicator_instance("rsi", "{}", "mein-rsi")
            .unwrap(),
        "mein-rsi"
    );
    assert_eq!(
        chart
            .add_indicator_instance("rsi", "{\"rsi_len\": 7}", "mein-rsi")
            .unwrap(),
        "mein-rsi"
    );
    assert_eq!(
        layout_ids(&chart),
        ["main", "mein-rsi"],
        "ersetzt, nicht verdoppelt"
    );
    assert_eq!(
        chart.add_indicator_instance("rsi", "{}", "").unwrap(),
        "pane-rsi"
    );
}

fn values(chart: &mut WasmChart, time: Option<i64>) -> serde_json::Value {
    serde_json::from_str(&chart.get_values_at(time)).unwrap()
}

#[wasm_bindgen_test]
fn values_at_returns_the_drawn_series_per_instance() {
    let mut chart = chart_with_data(80);
    chart.add_indicator_pane("ema", "{\"period\": 5}").unwrap();
    chart.add_indicator_pane("ema", "{\"period\": 30}").unwrap();
    chart.add_indicator_pane("macd", "{}").unwrap();
    let last = 1_600_000_000i64 + 79 * 300;

    // Ohne Fadenkreuz: letzte Bar.
    let v = values(&mut chart, None);
    assert_eq!(v["time"], last);
    assert_eq!(v["crosshair"], false);
    assert!(v["bar"]["close"].is_number());
    let list = v["indicators"].as_array().unwrap();
    assert_eq!(list.len(), 3);
    assert_eq!(list[0]["id"], "pane-ema");
    assert_eq!(list[1]["id"], "pane-ema-2");
    assert_eq!(list[1]["params"]["period"], 30.0);
    assert_ne!(list[0]["values"][0]["value"], list[1]["values"][0]["value"]);
    assert_ne!(list[0]["values"][0]["color"], list[1]["values"][0]["color"]);
    assert!(
        list[2]["values"].as_array().unwrap().len() > 1,
        "MACD mit allen Linien"
    );

    // Farben und Linien stimmen mit der Legende außerhalb des Charts überein.
    let lines: serde_json::Value = serde_json::from_str(&chart.get_indicator_lines()).unwrap();
    for (a, b) in list.iter().zip(lines.as_array().unwrap()) {
        let colours = |x: &serde_json::Value, key: &str| -> Vec<String> {
            x[key]
                .as_array()
                .unwrap()
                .iter()
                .map(|l| l["color"].to_string())
                .collect()
        };
        assert_eq!(colours(a, "values"), colours(b, "lines"));
    }

    // Einlaufphase: EMA 30 hat an der zweiten Bar noch keinen Wert -> null.
    let early = values(&mut chart, Some(1_600_000_000 + 300));
    assert!(early["indicators"][1]["values"][0]["value"].is_null());
    // Zeit zwischen Bars: nächste Bar.
    let near = values(&mut chart, Some(last + 100_000));
    assert_eq!(near["time"], last);
}

#[wasm_bindgen_test]
fn values_at_follows_the_crosshair() {
    let mut chart = chart_with_data(80);
    chart.add_indicator_pane("ema", "{\"period\": 5}").unwrap();
    assert!(chart.get_crosshair_bar_time().is_none());
    chart.on_mouse_move(300.0, 100.0);
    let at = chart
        .get_crosshair_bar_time()
        .expect("Fadenkreuz auf einer Bar");
    let v = values(&mut chart, None);
    assert_eq!(v["crosshair"], true);
    assert_eq!(v["time"], at);
    chart.on_mouse_leave();
    assert!(chart.get_crosshair_bar_time().is_none());
    assert_eq!(values(&mut chart, None)["crosshair"], false);
}

// --- Werkzeuge und Panes mit der Maus -------------------------------------------------

fn click(chart: &mut WasmChart, x: f64, y: f64) {
    chart.on_mouse_move(x, y);
    chart.on_mouse_down(x, y, 0);
    chart.on_mouse_up(x, y, 0);
}

fn tool_count(chart: &WasmChart) -> usize {
    chart.get_tools().matches("\"id\"").count()
}

#[wasm_bindgen_test]
fn an_armed_tool_is_placed_by_clicks_and_is_one_undo_step() {
    let mut chart = chart_with_data(100);
    chart.arm_tool(Some("trend".to_string())).unwrap();
    assert_eq!(chart.get_armed_tool(), "trend");

    click(&mut chart, 200.0, 100.0);
    assert_eq!(tool_count(&chart), 0, "ein Klick setzt noch nichts");
    click(&mut chart, 400.0, 200.0);

    assert_eq!(tool_count(&chart), 1);
    assert_eq!(chart.get_armed_tool(), "", "danach wieder Cursor");
    assert!(chart.undo());
    assert_eq!(tool_count(&chart), 0);
    assert!(!chart.undo());
}

#[wasm_bindgen_test]
fn an_unknown_tool_is_rejected_and_none_disarms() {
    let mut chart = chart_with_data(20);
    assert!(chart.arm_tool(Some("pinsel".to_string())).is_err());

    chart.arm_tool(Some("hline".to_string())).unwrap();
    chart.arm_tool(None).unwrap();
    click(&mut chart, 300.0, 150.0);
    assert_eq!(tool_count(&chart), 0);
}

#[wasm_bindgen_test]
fn escape_cancels_and_delete_removes_the_selection() {
    let mut chart = chart_with_data(100);
    chart.arm_tool(Some("trend".to_string())).unwrap();
    click(&mut chart, 200.0, 100.0);
    chart.on_key_down("Escape".to_string());
    assert_eq!(chart.get_armed_tool(), "");

    chart.arm_tool(Some("hline".to_string())).unwrap();
    click(&mut chart, 300.0, 150.0);
    assert_eq!(tool_count(&chart), 1);
    assert_eq!(chart.get_selected_tools(), "[\"hline-1\"]");

    chart.on_key_down("Delete".to_string());
    assert_eq!(tool_count(&chart), 0);
    assert!(chart.undo());
    assert_eq!(tool_count(&chart), 1);
}

#[wasm_bindgen_test]
fn the_text_tool_waits_for_a_label() {
    let mut chart = chart_with_data(100);
    chart.arm_tool(Some("text".to_string())).unwrap();
    click(&mut chart, 300.0, 150.0);

    assert!(chart.has_pending_text());
    assert!(chart.get_pending_text().contains("\"price\""));
    assert_eq!(tool_count(&chart), 0);

    assert_eq!(chart.commit_text("Ziel"), "text-1");
    assert!(!chart.has_pending_text());
    assert!(chart.get_tools().contains("Ziel"));

    chart.arm_tool(Some("text".to_string())).unwrap();
    click(&mut chart, 320.0, 150.0);
    chart.cancel_text();
    assert!(!chart.has_pending_text());
    assert_eq!(chart.get_armed_tool(), "");
    assert_eq!(tool_count(&chart), 1);
}

#[wasm_bindgen_test]
fn the_revision_grows_with_every_change_to_the_drawings() {
    let mut chart = chart_with_data(100);
    let start = chart.get_tools_revision();

    chart.arm_tool(Some("hline".to_string())).unwrap();
    assert_eq!(
        chart.get_tools_revision(),
        start,
        "Bereitlegen ändert nichts"
    );

    click(&mut chart, 300.0, 150.0);
    let placed = chart.get_tools_revision();
    assert!(placed != start);

    chart.undo();
    assert!(chart.get_tools_revision() != placed);
}

#[wasm_bindgen_test]
fn the_cursor_names_a_separator_between_panes() {
    let mut chart = chart_with_data(100);
    chart.add_indicator_pane("rsi", "{}").unwrap();
    chart.add_indicator_pane("macd", "{}").unwrap();

    // 400 px hoch, zwei Panes zu je 0,28: erste Trennlinie bei 400 · 0,44.
    assert_eq!(chart.cursor_at(300.0, 176.0), "row-resize");
    assert_eq!(chart.cursor_at(300.0, 60.0), "");

    chart.arm_tool(Some("trend".to_string())).unwrap();
    assert_eq!(chart.cursor_at(300.0, 60.0), "crosshair");
}

#[wasm_bindgen_test]
fn dragging_a_separator_resizes_the_panes_and_a_double_click_resets_them() {
    let mut chart = chart_with_data(100);
    chart.add_indicator_pane("rsi", "{}").unwrap();
    chart.add_indicator_pane("macd", "{}").unwrap();
    let before = chart.get_pane_layout();

    chart.on_mouse_move(300.0, 176.0);
    chart.on_mouse_down(300.0, 176.0, 0);
    chart.on_mouse_move(300.0, 200.0);
    chart.on_mouse_up(300.0, 200.0, 0);
    assert_ne!(
        chart.get_pane_layout(),
        before,
        "die Höhe hat sich geändert"
    );

    chart.on_double_click(300.0, 200.0);
    assert_eq!(
        chart.get_pane_layout(),
        before,
        "Doppelklick stellt die Standardhöhen her"
    );
}

/// Trackpad-Skalieren: über dem Plot zoomt senkrechtes Wischen die Zeit, über der
/// Preisachse skaliert es den Preis. `onWheel` meldet, ob der Chart das Ereignis
/// verbraucht hat — daran hängt `preventDefault` der Einbindung.
#[wasm_bindgen_test]
fn a_vertical_swipe_scales_the_price_only_on_the_price_axis() {
    let mut chart = chart_with_data(200);
    assert!(!chart.is_price_locked());

    // Plot (800x400): senkrechtes Wischen zoomt, sperrt den Preis aber nicht.
    assert!(chart.on_wheel(300.0, 150.0, 0.0, -8.0, false, 0, 0.0));
    assert!(!chart.is_price_locked());

    // Preisachse rechts: Preis skalieren und sperren.
    assert!(chart.on_wheel(780.0, 150.0, 0.0, 8.0, false, 0, 500.0));
    assert!(chart.is_price_locked());

    // Doppelklick auf der Preisachse: Auto-Skalierung wieder an.
    chart.on_double_click(780.0, 150.0);
    assert!(!chart.is_price_locked());
}

#[wasm_bindgen_test]
fn page_mode_hands_vertical_swipes_over_the_plot_back_to_the_page() {
    let mut chart = chart_with_data(200);
    assert!(chart.set_wheel_mode("seite").is_err(), "unbekannter Modus");
    chart.set_wheel_mode("page").unwrap();

    assert!(!chart.on_wheel(300.0, 150.0, 0.0, -8.0, false, 0, 0.0));
    assert!(
        chart.on_wheel(300.0, 150.0, 0.0, -8.0, true, 0, 500.0),
        "Pinch"
    );
    assert!(
        chart.on_wheel(780.0, 150.0, 0.0, 8.0, false, 0, 1000.0),
        "Achse"
    );

    chart.set_wheel_mode("chart").unwrap();
    assert!(chart.on_wheel(300.0, 150.0, 0.0, -8.0, false, 0, 2000.0));
}

#[wasm_bindgen_test]
fn the_cursor_names_the_axes() {
    let chart = chart_with_data(50);
    assert_eq!(chart.cursor_at(780.0, 150.0), "ns-resize");
    assert_eq!(chart.cursor_at(300.0, 395.0), "ew-resize");
    assert_eq!(chart.cursor_at(300.0, 150.0), "");
}

// --- Marker und Preislinien ---

const MARKER: &str = r##"{"time":1600000300,"position":"above","shape":"arrowDown","color":"#ef4444","text":"Short","id":"m1"}"##;

#[wasm_bindgen_test]
fn markers_are_set_read_and_cleared() {
    let mut chart = chart_with_data(50);
    chart.set_markers(&format!("[{MARKER}]")).unwrap();
    let json = chart.get_markers();
    assert!(
        json.contains("\"arrowDown\"") && json.contains("#ef4444"),
        "{json}"
    );
    assert!(chart.is_dirty(), "ein Marker verlangt einen neuen Frame");
    chart.clear_markers();
    assert_eq!(chart.get_markers(), "[]");
}

#[wasm_bindgen_test]
fn broken_markers_are_rejected_and_keep_the_old_ones() {
    let mut chart = chart_with_data(50);
    chart.set_markers(&format!("[{MARKER}]")).unwrap();
    assert!(chart.set_markers("kein json").is_err());
    assert!(chart
        .set_markers(r##"[{"time":1,"position":"left","shape":"circle","color":"#fff000"}]"##)
        .is_err());
    assert!(chart
        .set_markers(r#"[{"time":1,"position":"at","shape":"circle","color":"red"}]"#)
        .is_err());
    assert!(chart.get_markers().contains("m1"));
}

#[wasm_bindgen_test]
fn markers_at_finds_nothing_far_from_a_marker() {
    let mut chart = chart_with_data(50);
    chart.fit_to_data();
    chart.set_markers(&format!("[{MARKER}]")).unwrap();
    assert_eq!(chart.markers_at(5.0, 5.0), "[]");
}

const LINE: &str = r##"{"id":"stop","price":99.5,"color":"#ef4444","style":"dashed","label":"Stop","draggable":true}"##;

#[wasm_bindgen_test]
fn price_lines_are_set_updated_and_removed() {
    let mut chart = chart_with_data(50);
    chart.set_price_lines(&format!("[{LINE}]")).unwrap();
    let json = chart.get_price_lines();
    assert!(
        json.contains("\"axisLabel\":true"),
        "Standard: Marke an: {json}"
    );
    assert!(json.contains("\"width\":1.0"), "{json}");

    assert!(chart
        .update_price_line("stop", r#"{"price":98.0,"label":null}"#)
        .unwrap());
    let json = chart.get_price_lines();
    assert!(
        json.contains("98.0") && !json.contains("Stop") && json.contains("dashed"),
        "{json}"
    );

    assert!(!chart.update_price_line("nope", r#"{"price":1}"#).unwrap());
    assert!(chart
        .update_price_line("stop", r#"{"style":"wavy"}"#)
        .is_err());
    assert!(chart.remove_price_line("stop"));
    assert!(!chart.remove_price_line("stop"));
    assert_eq!(chart.get_price_lines(), "[]");
}

#[wasm_bindgen_test]
fn broken_price_lines_are_rejected() {
    let mut chart = chart_with_data(50);
    chart.set_price_lines(&format!("[{LINE}]")).unwrap();
    let twice = format!("[{LINE},{LINE}]");
    assert!(chart.set_price_lines(&twice).is_err(), "doppelte id");
    assert!(chart
        .set_price_lines(r##"[{"id":"x","price":1,"color":"#fff","style":"solid"}]"##)
        .is_err());
    assert!(
        chart.get_price_lines().contains("stop"),
        "alles bleibt, wie es war"
    );
    chart.clear_price_lines();
    assert_eq!(chart.get_price_lines(), "[]");
}

#[wasm_bindgen_test]
fn dragging_a_price_line_is_reported_once_collected() {
    let mut chart = chart_with_data(50);
    chart.fit_to_data();
    chart.set_price_lines(&format!("[{LINE}]")).unwrap();
    assert_eq!(chart.take_price_line_events(), "[]");
    // y der Linie aus dem Viewport schätzen: dazu den Preis zurückrechnen lassen.
    let y = (0..400)
        .map(f64::from)
        .min_by(|a, b| {
            let pa = chart_price_at(&chart, *a);
            let pb = chart_price_at(&chart, *b);
            (pa - 99.5).abs().total_cmp(&(pb - 99.5).abs())
        })
        .unwrap();
    chart.on_mouse_move(300.0, y);
    chart.on_mouse_down(300.0, y, 0);
    chart.on_mouse_move(300.0, y - 40.0);
    chart.on_mouse_up(300.0, y - 40.0, 0);
    let events = chart.take_price_line_events();
    assert!(events.contains("\"phase\":\"end\""), "{events}");
    assert_eq!(chart.take_price_line_events(), "[]");
}

fn chart_price_at(chart: &WasmChart, y: f64) -> f64 {
    let info: serde_json::Value =
        serde_json::from_str(&chart.get_viewport_info().as_string().unwrap()).unwrap();
    let (min, max) = (
        info["price"]["min"].as_f64().unwrap(),
        info["price"]["max"].as_f64().unwrap(),
    );
    max - (max - min) * y / 400.0
}

// ========== Schnappschüsse ==========

/// Der Chart der Fassade und die Beschreibung für `renderSvg` bauen denselben Zustand
/// auf — das Bild muss Zeichen für Zeichen dasselbe sein.
#[wasm_bindgen_test]
#[test]
fn a_snapshot_of_the_chart_equals_rendering_its_description() {
    let data = candles(120);
    let markers = r##"[{"time":1600003000,"position":"below","shape":"arrowUp","color":"#2e9e6a","text":"Long"}]"##;
    let lines =
        r##"[{"id":"stop","price":99.5,"color":"#d1494b","style":"dashed","label":"Stop"}]"##;

    let mut chart = WasmChart::new(640, 360, "5m").expect("Chart baubar");
    chart.set_candles(&data).unwrap();
    chart.set_theme(false);
    chart.set_show_scrollbar(false);
    chart.add_indicator_pane("rsi", "{}").unwrap();
    chart.set_markers(markers).unwrap();
    chart.set_price_lines(lines).unwrap();
    let from_chart = chart.snapshot_svg();

    let spec = format!(
        r#"{{"timeframe":"5m","theme":"light","candles":{data},"indicators":[{{"name":"rsi"}}],"markers":{markers},"priceLines":{lines}}}"#
    );
    let from_spec = kestrel_loom_wasm::render_svg(&spec, 640, 360).expect("Beschreibung gültig");

    assert!(from_chart.starts_with("<svg"), "{from_chart}");
    assert_eq!(from_chart, from_spec);
}

#[wasm_bindgen_test]
#[test]
fn a_snapshot_does_not_swallow_the_next_canvas_frame() {
    let mut chart = chart_with_data(50);
    assert!(chart.is_dirty());
    let _ = chart.snapshot_svg();
    assert!(
        chart.is_dirty(),
        "der Canvas hat den Frame noch nicht gezeichnet"
    );
}

#[wasm_bindgen_test]
fn the_price_format_round_trips_and_rejects_invalid_values() {
    let mut chart = chart_with_data(20);
    assert_eq!(chart.get_price_format(), "null");

    chart
        .set_price_format(r#"{"decimals":4,"tickSize":0.25}"#)
        .unwrap();
    let value: serde_json::Value = serde_json::from_str(&chart.get_price_format()).unwrap();
    assert_eq!(value["decimals"], 4);
    assert_eq!(value["tickSize"], 0.25);

    // Ungültig: das bisherige Format bleibt.
    assert!(chart.set_price_format(r#"{"decimals":9}"#).is_err());
    assert!(chart.set_price_format(r#"{"tickSize":0}"#).is_err());
    assert!(chart.set_price_format(r#"{"bogus":1}"#).is_err());
    let value: serde_json::Value = serde_json::from_str(&chart.get_price_format()).unwrap();
    assert_eq!(value["decimals"], 4);

    chart.set_price_format("null").unwrap();
    assert_eq!(chart.get_price_format(), "null");
}

fn replay_state(chart: &WasmChart) -> serde_json::Value {
    serde_json::from_str(&chart.get_replay_state()).unwrap()
}

fn indicator_values(chart: &mut WasmChart) -> String {
    // Werte der letzten sichtbaren Bar: die gezeichneten Reihen aller Instanzen.
    chart.get_values_at(None)
}

#[wasm_bindgen_test]
fn replay_shows_only_the_past_and_stop_restores_everything() {
    let mut chart = chart_with_data(200);
    for name in ["sma", "rsi", "macd", "supertrend", "zigzag"] {
        chart.add_indicator_pane(name, "{}").unwrap();
    }
    let all = chart.get_candles();
    let full = indicator_values(&mut chart);
    let revision = chart.get_replay_revision();

    chart.replay_start(1_600_000_000 + 100 * 300).unwrap();
    assert_ne!(chart.get_replay_revision(), revision);
    let state = replay_state(&chart);
    assert_eq!(state["active"], true);
    assert_eq!(state["index"], 100);
    assert_eq!(state["total"], 200);
    assert_eq!(state["time"], 1_600_000_000 + 100 * 300);

    let n = |chart: &WasmChart| {
        serde_json::from_str::<Vec<serde_json::Value>>(&chart.get_candles())
            .unwrap()
            .len()
    };
    assert_eq!(n(&chart), 101);
    assert!(chart.replay_step(5).unwrap());
    assert_eq!(n(&chart), 106);

    // Werte an Bar 105 im Replay = Werte eines frischen Charts mit nur 0..=105.
    let during = indicator_values(&mut chart);
    let mut fresh = WasmChart::new(800, 400, "5m").unwrap();
    let head: Vec<serde_json::Value> = serde_json::from_str(&all).unwrap();
    fresh
        .set_candles(&serde_json::to_string(&head[..106]).unwrap())
        .unwrap();
    for name in ["sma", "rsi", "macd", "supertrend", "zigzag"] {
        fresh.add_indicator_pane(name, "{}").unwrap();
    }
    assert_eq!(during, indicator_values(&mut fresh));

    // zurück und wieder vor ergibt dieselben Werte
    assert!(chart.replay_back(30).unwrap());
    assert!(chart.replay_step(30).unwrap());
    assert_eq!(indicator_values(&mut chart), during);

    chart.replay_stop();
    assert_eq!(replay_state(&chart)["active"], false);
    assert_eq!(chart.get_candles(), all);
    assert_eq!(indicator_values(&mut chart), full);
}

#[wasm_bindgen_test]
fn replay_errors_and_data_updates() {
    let mut chart = chart_with_data(50);
    assert!(chart.replay_step(1).is_err(), "ohne Start kein Schritt");
    assert!(
        chart.replay_start(1_500_000_000).is_err(),
        "vor der ersten Kerze"
    );
    assert_eq!(replay_state(&chart)["active"], false);

    chart.replay_start(1_600_000_000 + 10 * 300).unwrap();
    // Eine neue Kerze beendet das Replay; die Serie ist danach vollständig plus die neue.
    chart.add_candle(1_600_000_000 + 50 * 300, 1.0, 2.0, 0.5, 1.5, 10.0);
    assert_eq!(replay_state(&chart)["active"], false);
    let n: Vec<serde_json::Value> = serde_json::from_str(&chart.get_candles()).unwrap();
    assert_eq!(n.len(), 51);

    chart.replay_start(1_600_000_000 + 10 * 300).unwrap();
    chart.set_candles(&candles(20)).unwrap();
    assert_eq!(replay_state(&chart)["active"], false);

    chart.replay_start(1_600_000_000 + 5 * 300).unwrap();
    chart.append_candles(&candles(25)).unwrap();
    assert_eq!(replay_state(&chart)["active"], false);
    let n: Vec<serde_json::Value> = serde_json::from_str(&chart.get_candles()).unwrap();
    assert_eq!(n.len(), 25);
}

// --- Erklärungsebene ---

const T0: i64 = 1_600_000_000;

#[wasm_bindgen_test]
fn regime_bands_are_set_read_and_cleared() {
    let mut chart = chart_with_data(50);
    let bands = format!(
        r##"[{{"from":{},"to":{},"kind":"range","label":"Seitwärts"}},{{"from":{},"to":{},"kind":"trend-up","color":"#00ff00"}}]"##,
        T0,
        T0 + 20 * 300,
        T0 + 20 * 300,
        T0 + 40 * 300
    );
    chart.set_regime(&bands).unwrap();
    let json = chart.get_regime();
    assert!(
        json.contains("Seitwärts") && json.contains("#00ff00"),
        "{json}"
    );
    assert!(chart.is_dirty());

    // Der Wert an einer Bar nennt das Band darüber.
    let v = values(&mut chart, Some(T0 + 25 * 300));
    assert_eq!(v["regime"]["kind"], "trend-up");
    assert!(values(&mut chart, Some(T0 + 45 * 300))["regime"].is_null());

    chart.clear_regime();
    assert_eq!(chart.get_regime(), "[]");
}

#[wasm_bindgen_test]
fn broken_regime_bands_are_rejected_and_keep_the_old_ones() {
    let mut chart = chart_with_data(50);
    chart
        .set_regime(&format!(
            r#"[{{"from":{T0},"to":{},"kind":"range"}}]"#,
            T0 + 300
        ))
        .unwrap();
    assert!(chart.set_regime("kein json").is_err());
    assert!(chart
        .set_regime(&format!(r#"[{{"from":{T0},"to":{T0},"kind":""}}]"#))
        .is_err());
    assert!(chart
        .set_regime(&format!(
            r#"[{{"from":{},"to":{T0},"kind":"range"}}]"#,
            T0 + 300
        ))
        .is_err());
    assert!(chart.get_regime().contains("range"));
}

#[wasm_bindgen_test]
fn regime_can_be_derived_from_market_state_chain() {
    let mut chart = chart_with_data(200);
    let json = chart
        .set_regime_from_indicator("market_state_chain", "{}", "")
        .unwrap();
    let bands: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert!(bands.as_array().is_some_and(|b| !b.is_empty()), "{json}");
    assert_eq!(json, chart.get_regime(), "gesetzt und zurückgegeben");
    // Ein Indikator ohne Zustand liefert kein Regime und lässt die Bänder stehen.
    assert!(chart.set_regime_from_indicator("sma", "{}", "").is_err());
    assert_eq!(json, chart.get_regime());
    // Eigene Zuordnung.
    let custom = chart
        .set_regime_from_indicator(
            "market_state_chain",
            "{}",
            r##"{"compression":{"kind":"stille","color":"#123456"}}"##,
        )
        .unwrap();
    assert!(
        custom.contains("stille") && !custom.contains("trend-up"),
        "{custom}"
    );
}

const STRIP: &str = r##"{"values":[{"time":1600000300,"value":0.5},{"time":1600000600,"value":-1}],"min":-1,"max":1,"colors":["#ff0000","#808080","#00ff00"],"height":14}"##;

#[wasm_bindgen_test]
fn the_score_strip_is_set_read_queried_and_cleared() {
    let mut chart = chart_with_data(50);
    chart.set_score_strip(STRIP).unwrap();
    assert!(chart.get_score_strip().contains("\"height\":14.0"));

    let hit: serde_json::Value = serde_json::from_str(&chart.score_at(T0 + 300 + 20)).unwrap();
    assert_eq!(hit["value"], 0.5);
    assert_eq!(hit["time"], T0 + 300, "Zeit der Bar");
    assert_eq!(hit["min"], -1.0);
    assert!(hit["color"].as_str().unwrap().starts_with("rgba("));
    assert_eq!(chart.score_at(T0), "null", "ohne Wert nichts");

    // Auch der Wert-an-Bar-Abruf trägt den Streifen.
    assert_eq!(
        values(&mut chart, Some(T0 + 600))["scoreStrip"]["value"],
        -1.0
    );

    // Der Streifen steht im Pane-Layout, mit fester Pixelhöhe.
    let layout: serde_json::Value = serde_json::from_str(&chart.get_pane_layout()).unwrap();
    let strip = &layout.as_array().unwrap()[1];
    assert_eq!(strip["id"], "score-strip");
    assert_eq!(strip["heightPx"], 14.0);
    let total: f64 = layout
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["heightFraction"].as_f64().unwrap())
        .sum();
    assert!((total - 1.0).abs() < 1e-9);

    chart.clear_score_strip();
    assert_eq!(chart.get_score_strip(), "null");
    assert_eq!(chart.score_at(T0 + 300), "null");
    assert_eq!(chart.get_pane_layout().matches("score-strip").count(), 0);
}

#[wasm_bindgen_test]
fn a_broken_score_strip_is_rejected_and_keeps_the_old_one() {
    let mut chart = chart_with_data(50);
    chart.set_score_strip(STRIP).unwrap();
    assert!(chart.set_score_strip("kein json").is_err());
    assert!(chart
        .set_score_strip(r#"{"values":[],"min":1,"max":1}"#)
        .is_err());
    assert!(chart
        .set_score_strip(r##"{"values":[],"min":0,"max":1,"colors":["#fff000"]}"##)
        .is_err());
    assert!(chart.get_score_strip().contains("0.5"));
}

#[wasm_bindgen_test]
fn marker_details_survive_the_round_trip() {
    let mut chart = chart_with_data(50);
    chart
        .set_markers(
            r##"[{"time":1600000300,"position":"above","shape":"circle","color":"#ef4444","detail":"Zeile 1\nZeile 2"}]"##,
        )
        .unwrap();
    assert!(chart
        .get_markers()
        .contains(r#""detail":"Zeile 1\nZeile 2""#));
}

#[wasm_bindgen_test]
fn snapshots_include_regime_and_score_strip() {
    let mut chart = chart_with_data(50);
    chart.fit_to_data();
    let plain = chart.snapshot_svg();
    chart
        .set_regime(&format!(
            r#"[{{"from":{T0},"to":{},"kind":"trend-up"}}]"#,
            T0 + 20 * 300
        ))
        .unwrap();
    chart.set_score_strip(STRIP).unwrap();
    let explained = chart.snapshot_svg();
    assert!(explained.contains("Score"));
    assert!(explained.len() > plain.len());
}

// --- Höherer Zeitrahmen und verknüpfte Charts ---

#[wasm_bindgen_test]
fn the_higher_timeframe_is_set_read_cleared_and_refused_when_not_higher() {
    let mut chart = chart_with_data(80);
    chart
        .set_htf(r##"{"timeframe":"1h","style":"outline","levels":["prevHigh","open"],"color":"#ff8800"}"##)
        .unwrap();
    let json: serde_json::Value = serde_json::from_str(&chart.get_htf()).unwrap();
    assert_eq!(json["timeframe"], "1h");
    assert_eq!(json["style"], "outline");
    assert_eq!(json["levels"][1], "open");
    // Das Bild enthält die Überlagerung.
    let svg = chart.snapshot_svg();
    assert!(svg.contains("P1h H") && svg.contains("1h open"));

    // Nicht höher als der Chart (5m), unbekannt oder kaputt: Fehler, die alte bleibt.
    assert!(chart.set_htf(r#"{"timeframe":"5m"}"#).is_err());
    assert!(chart.set_htf(r#"{"timeframe":"15m","style":"x"}"#).is_err());
    assert!(chart.set_htf("kein json").is_err());
    assert!(chart.get_htf().contains("outline"));

    // Ein Wechsel auf einen gleich hohen Zeitrahmen nimmt sie weg.
    chart.set_timeframe("1h").unwrap();
    assert_eq!(chart.get_htf(), "null");
    chart.set_htf(r#"{"timeframe":"4h"}"#).unwrap();
    chart.clear_htf();
    assert_eq!(chart.get_htf(), "null");
}

#[wasm_bindgen_test]
fn a_foreign_crosshair_time_draws_a_line_without_a_price_box() {
    let mut chart = chart_with_data(50);
    let plain = chart.snapshot_svg();
    chart.set_crosshair_time(Some(T0 + 10 * 300));
    assert!(chart.is_dirty());
    let linked = chart.snapshot_svg();
    assert_ne!(plain, linked, "die Linie steht im Bild");
    // Weder Preis- noch Zeitmarke: dieselben Texte wie ohne.
    assert_eq!(
        plain.matches("<text").count(),
        linked.matches("<text").count()
    );
    chart.set_crosshair_time(None);
    assert_eq!(chart.snapshot_svg(), plain);
}

#[wasm_bindgen_test]
fn the_visible_time_range_is_read_and_set() {
    let mut chart = chart_with_data(100);
    chart.set_visible_time_range(T0 + 20 * 300, T0 + 60 * 300);
    assert!(chart.is_dirty());
    assert_eq!(
        chart.get_visible_time_range(),
        vec![T0 + 20 * 300, T0 + 60 * 300]
    );
}

// --- Indikatoren: ausblenden, Reihenfolge, stabile Farben ----------------------------

fn indicator_lines(chart: &mut WasmChart) -> Vec<serde_json::Value> {
    serde_json::from_str::<serde_json::Value>(&chart.get_indicator_lines())
        .unwrap()
        .as_array()
        .unwrap()
        .clone()
}

#[wasm_bindgen_test]
fn an_overlay_keeps_its_colour_when_an_earlier_one_is_removed() {
    let mut chart = chart_with_data(80);
    chart.add_indicator_pane("sma", "{\"period\": 5}").unwrap();
    chart.add_indicator_pane("sma", "{\"period\": 10}").unwrap();
    chart.add_indicator_pane("sma", "{\"period\": 20}").unwrap();
    let before = indicator_lines(&mut chart);
    let colour = |l: &serde_json::Value| l["lines"][0]["color"].to_string();
    assert!(chart.remove_pane("pane-sma"));
    let after = indicator_lines(&mut chart);
    assert_eq!(colour(&after[0]), colour(&before[1]));
    assert_eq!(colour(&after[1]), colour(&before[2]));
    // Ersetzen unter derselben ID (Parameteränderung) behält die Farbe.
    chart
        .add_indicator_instance("sma", "{\"period\": 11}", "pane-sma-2")
        .unwrap();
    assert_eq!(colour(&indicator_lines(&mut chart)[0]), colour(&before[1]));
}

#[wasm_bindgen_test]
fn a_hidden_instance_is_left_out_but_stays_listed() {
    let mut chart = chart_with_data(80);
    chart.add_indicator_pane("ema", "{\"period\": 5}").unwrap();
    chart.add_indicator_pane("rsi", "{}").unwrap();
    assert!(chart.set_indicator_visible("pane-ema", false));
    assert!(chart.set_indicator_visible("pane-rsi", false));
    assert!(!chart.set_indicator_visible("gibt-es-nicht", false));

    let lines = indicator_lines(&mut chart);
    assert_eq!(lines.len(), 2);
    assert!(lines.iter().all(|l| l["visible"] == false));
    assert_eq!(layout_ids(&chart), ["main"], "das Pane ist eingeklappt");
    assert_eq!(
        values(&mut chart, None)["indicators"],
        serde_json::json!([])
    );
    let text = chart.get_description("en", None, false).unwrap();
    assert!(!text.contains("EMA") && !text.contains("RSI"), "{text}");

    assert!(chart.set_indicator_visible("pane-rsi", true));
    assert_eq!(layout_ids(&chart), ["main", "pane-rsi"]);
    let v = values(&mut chart, None);
    assert_eq!(v["indicators"].as_array().unwrap().len(), 1);
    // Sie hat weitergerechnet: der Wert ist sofort da.
    assert!(v["indicators"][0]["values"][0]["value"].is_number());
}

#[wasm_bindgen_test]
fn move_changes_the_order_of_lines_and_panes() {
    let mut chart = chart_with_data(80);
    chart.add_indicator_pane("rsi", "{}").unwrap();
    chart.add_indicator_pane("macd", "{}").unwrap();
    chart.add_indicator_pane("ema", "{}").unwrap();
    assert_eq!(layout_ids(&chart), ["main", "pane-rsi", "pane-macd"]);
    assert!(chart.move_indicator("pane-macd", 0));
    assert_eq!(layout_ids(&chart), ["main", "pane-macd", "pane-rsi"]);
    let ids: Vec<String> = indicator_lines(&mut chart)
        .iter()
        .map(|l| l["id"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(ids, ["pane-macd", "pane-rsi", "pane-ema"]);
    assert!(chart.move_indicator("pane-macd", 99), "zu groß = ans Ende");
    assert_eq!(layout_ids(&chart), ["main", "pane-rsi", "pane-macd"]);
    assert!(!chart.move_indicator("nope", 0));
}

#[wasm_bindgen_test]
fn visibility_and_order_survive_export_and_import() {
    let mut chart = chart_with_data(80);
    chart.add_indicator_pane("sma", "{\"period\": 5}").unwrap();
    chart.add_indicator_pane("sma", "{\"period\": 10}").unwrap();
    chart.set_indicator_visible("pane-sma", false);
    chart.move_indicator("pane-sma", 1);
    let colours: Vec<String> = indicator_lines(&mut chart)
        .iter()
        .map(|l| l["lines"][0]["color"].to_string())
        .collect();
    let state = chart.export_state().unwrap();

    let mut fresh = chart_with_data(80);
    fresh.import_state(&state).unwrap();
    let lines = indicator_lines(&mut fresh);
    assert_eq!(lines[0]["id"], "pane-sma-2");
    assert_eq!(lines[1]["id"], "pane-sma");
    assert_eq!(lines[1]["visible"], false);
    let again: Vec<String> = lines
        .iter()
        .map(|l| l["lines"][0]["color"].to_string())
        .collect();
    assert_eq!(again, colours);
}
