//! Golden-Fixtures für den SVG-Renderer.
//!
//! Dieselben deterministischen Szenen wie in `golden_render_commands`, aber als
//! Dokument: eine Änderung am Zeichenverhalten oder am SVG-Format schlägt hier an.
//!
//! Fixture neu schreiben (nur nach bewusster Änderung, Diff prüfen):
//!
//! ```sh
//! UPDATE_GOLDEN=1 cargo test -p kestrel-loom --test svg_snapshot
//! ```

use kestrel_loom::core::{
    render_chart, Candle, CandleGenerator, GeneratorConfig, Marker, MarkerPosition, MarkerShape,
    PriceLine, PriceLineStyle, Reveal, Timeframe,
};
use kestrel_loom::primitives::Color;
use kestrel_loom::snapshot::{
    render_svg, render_svg_json, IndicatorSpec, PresentationSpec, SnapshotScene, SnapshotSpec,
    ToolSpec, VisibleSpec,
};
use kestrel_loom::{BatchRenderer, RenderCommand};

fn candles(count: usize) -> Vec<Candle> {
    CandleGenerator::new(
        GeneratorConfig::crypto()
            .with_seed(42)
            .with_timeframe(Timeframe::M5),
    )
    .generate(count)
}

fn base_spec(count: usize) -> SnapshotSpec {
    SnapshotSpec {
        candles: candles(count),
        timeframe: Some("5m".to_string()),
        ..SnapshotSpec::default()
    }
}

fn assert_golden(name: &str, actual: &str) {
    let path = format!("tests/fixtures/{name}.svg");
    if std::env::var("UPDATE_GOLDEN").is_ok() {
        std::fs::write(&path, actual).expect("Fixture schreiben");
        return;
    }
    let expected = std::fs::read_to_string(&path)
        .unwrap_or_else(|_| panic!("Fixture {path} fehlt — einmalig mit UPDATE_GOLDEN=1 erzeugen"));
    assert_eq!(expected.trim(), actual.trim(), "SVG weicht von {path} ab");
}

/// Kleine Wohlgeformtheitsprüfung: Tags paaren sich, Attribute sind gequotet, `&`
/// steht nur in bekannten Entitäten. Gibt die Elementnamen in Dokumentreihenfolge
/// zurück.
fn check_well_formed(svg: &str) -> Vec<String> {
    let mut stack: Vec<String> = Vec::new();
    let mut elements = Vec::new();
    let mut rest = svg;
    let mut root_closed = false;
    while let Some(start) = rest.find('<') {
        let text = &rest[..start];
        assert!(
            !root_closed || text.trim().is_empty(),
            "Text nach dem Wurzelelement"
        );
        check_entities(text);
        let end = rest[start..].find('>').expect("Tag ohne '>'") + start;
        let tag = &rest[start + 1..end];
        rest = &rest[end + 1..];

        if let Some(name) = tag.strip_prefix('/') {
            let open = stack.pop().expect("schließender Tag ohne offenen");
            assert_eq!(open, name.trim(), "Tags nicht ineinander verschachtelt");
            root_closed = stack.is_empty();
            continue;
        }
        let self_closing = tag.ends_with('/');
        let body = tag.trim_end_matches('/');
        let name = body.split_whitespace().next().expect("leerer Tag");
        assert!(
            name.chars().all(|c| c.is_ascii_alphanumeric()),
            "ungültiger Elementname {name:?}"
        );
        // Attribute: gerade Zahl an '"', jedes `=` wird von einem Anführungszeichen gefolgt.
        assert_eq!(body.matches('"').count() % 2, 0, "Anführungszeichen: {tag}");
        check_entities(body);
        elements.push(name.to_string());
        if !self_closing {
            stack.push(name.to_string());
        } else {
            root_closed = stack.is_empty();
        }
    }
    assert!(stack.is_empty(), "ungeschlossene Tags: {stack:?}");
    assert_eq!(elements.first().map(String::as_str), Some("svg"));
    elements
}

fn check_entities(text: &str) {
    let mut rest = text;
    while let Some(i) = rest.find('&') {
        let tail = &rest[i..];
        let end = tail.find(';').expect("& ohne Entität");
        assert!(
            matches!(
                &tail[..=end],
                "&amp;" | "&lt;" | "&gt;" | "&quot;" | "&apos;"
            ),
            "unbekannte Entität {}",
            &tail[..=end]
        );
        rest = &tail[end + 1..];
    }
}

fn count(elements: &[String], name: &str) -> usize {
    elements.iter().filter(|e| e.as_str() == name).count()
}

#[test]
fn a_full_frame_candlestick_svg_is_stable() {
    let svg = render_svg(&base_spec(150), 800, 400).unwrap();
    check_well_formed(&svg);
    assert_golden("svg_full_frame_candlestick", &svg);
}

#[test]
fn a_frame_with_overlay_and_rsi_pane_is_stable() {
    let mut spec = base_spec(150);
    spec.indicators = vec![
        IndicatorSpec {
            name: "bollinger".to_string(),
            params: Default::default(),
            id: None,
            height: None,

            opacity: None,
        },
        IndicatorSpec {
            name: "rsi".to_string(),
            params: Default::default(),
            id: None,
            height: None,

            opacity: None,
        },
    ];
    let svg = render_svg(&spec, 800, 400).unwrap();
    check_well_formed(&svg);
    assert_golden("svg_overlay_and_rsi_pane", &svg);
}

fn annotated_spec(style: &str) -> SnapshotSpec {
    let mut spec = base_spec(150);
    spec.candle_style = Some(style.to_string());
    spec.theme = Some("light".to_string());
    let (t_a, t_b) = (spec.candles[30].time.0, spec.candles[120].time.0);
    let (lo, hi) = (spec.candles[30].l, spec.candles[120].h);
    spec.markers = vec![
        Marker {
            time: spec.candles[60].time,
            position: MarkerPosition::Below,
            shape: MarkerShape::ArrowUp,
            color: Color::rgb(46, 158, 106),
            text: Some("Long <1> & \"co\"".to_string()),
            detail: None,
            id: None,
        },
        Marker {
            time: spec.candles[90].time,
            position: MarkerPosition::Above,
            shape: MarkerShape::Circle,
            color: Color::rgb(209, 73, 75),
            text: None,
            detail: None,
            id: None,
        },
    ];
    spec.price_lines = vec![PriceLine {
        id: "entry".to_string(),
        price: (lo + hi) / 2.0,
        color: Color::rgb(79, 143, 247),
        style: PriceLineStyle::Dashed,
        width: 1.0,
        label: Some("Entry".to_string()),
        axis_label: true,
        draggable: false,
    }];
    spec.tools = vec![ToolSpec::Trend {
        id: Some("trend".to_string()),
        t1: t_a,
        p1: lo,
        t2: t_b,
        p2: hi,
    }];
    spec
}

#[test]
fn markers_a_price_line_and_a_trend_line_are_stable() {
    let svg = render_svg(&annotated_spec("candlestick"), 800, 400).unwrap();
    check_well_formed(&svg);
    // Der Text wird maskiert, nicht abgeschnitten.
    assert!(svg.contains("Long &lt;1&gt; &amp; &quot;co&quot;"));
    // Die Preislinie ist gestrichelt: der Kern zerlegt sie in Striche, also viele
    // kurze waagrechte Linien in derselben Farbe.
    assert!(svg.matches("stroke=\"#4f8ff7\"").count() > 10);
    assert_golden("svg_markers_price_line_trend", &svg);
}

/// Zahl der Elemente je Art im Befehlsstrom desselben Frames. Mit Linienstil gibt es
/// keine Kerzen: deren Zerlegung (Docht als Linie vs. Rechteck) unterscheidet sich
/// zwischen Befehlsstrom und Canvas/SVG absichtlich.
#[test]
fn the_svg_has_one_element_per_recorded_command() {
    let mut spec = annotated_spec("line");
    spec.indicators = vec![IndicatorSpec {
        name: "rsi".to_string(),
        params: Default::default(),
        id: None,
        height: None,

        opacity: None,
    }];

    let svg = render_svg(&spec, 800, 400).unwrap();
    let elements = check_well_formed(&svg);

    let mut scene = SnapshotScene::build(&spec, 800, 400).unwrap();
    let extras = kestrel_loom::core::RenderExtras {
        indicator_panes: &scene.indicator_panes,
        ..Default::default()
    };
    let mut recorder = BatchRenderer::new(800, 400);
    render_chart(&mut scene.state, &extras, &mut recorder);

    let mut lines = 0;
    let mut rects = 0;
    let mut texts = 0;
    let mut circles = 0;
    let mut ellipses = 0;
    let mut polys = 0;
    for cmd in recorder.commands() {
        match cmd {
            RenderCommand::Line { .. } => lines += 1,
            // Füllung und Kontur eines Befehls sind zwei Aufrufe am Renderer, aber hier
            // nie beides zugleich.
            RenderCommand::Rect { .. } => rects += 1,
            RenderCommand::Clear { .. } => rects += 1,
            RenderCommand::Text { .. } => texts += 1,
            RenderCommand::Circle { .. } => circles += 1,
            RenderCommand::Ellipse { .. } => ellipses += 1,
            RenderCommand::IndicatorLine { points, .. } => polys += usize::from(points.len() >= 2),
            other => panic!("unerwarteter Befehl {other:?}"),
        }
    }

    assert_eq!(count(&elements, "text"), texts, "Text");
    assert_eq!(count(&elements, "line"), lines, "Linien");
    // Die Beschnittrechtecke in <defs> sind keine Zeichnung.
    let clip_rects = count(&elements, "clipPath");
    assert_eq!(count(&elements, "rect") - clip_rects, rects, "Rechtecke");
    assert_eq!(count(&elements, "circle"), circles, "Kreise");
    assert_eq!(count(&elements, "ellipse"), ellipses, "Ellipsen");
    assert_eq!(
        count(&elements, "polyline") + count(&elements, "polygon"),
        polys,
        "Linienzüge und Flächen"
    );
    assert!(
        texts > 0 && lines > 0 && rects > 0,
        "der Frame ist nicht leer"
    );
}

#[test]
fn candles_are_drawn_as_rectangles() {
    let svg = render_svg(&base_spec(60), 600, 300).unwrap();
    let elements = check_well_formed(&svg);
    // Je sichtbarer Kerze mindestens der Docht als Rechteck.
    assert!(
        count(&elements, "rect") > 60,
        "{}",
        count(&elements, "rect")
    );
}

#[test]
fn clip_groups_pair_up_and_every_clip_has_a_definition() {
    let svg = render_svg(&annotated_spec("candlestick"), 800, 400).unwrap();
    let groups = svg.matches("<g clip-path").count();
    assert!(groups > 0);
    assert_eq!(svg.matches("</g>").count(), groups);
    assert_eq!(svg.matches("<clipPath id=").count(), groups);
}

#[test]
fn rendering_is_reproducible() {
    let spec = annotated_spec("candlestick");
    assert_eq!(
        render_svg(&spec, 800, 400).unwrap(),
        render_svg(&spec, 800, 400).unwrap()
    );
}

#[test]
fn the_json_entry_point_matches_the_typed_one() {
    let json = r##"{
        "timeframe": "5m",
        "theme": "light",
        "palette": { "up": "#00aa00" },
        "visible": { "lastBars": 40 },
        "candles": [
            {"time": 0, "o": 10, "h": 12, "l": 9, "c": 11, "v": 1},
            {"time": 300, "o": 11, "h": 13, "l": 10, "c": 12, "v": 1},
            {"time": 600, "o": 12, "h": 12.5, "l": 8, "c": 9, "v": 1}
        ]
    }"##;
    let svg = render_svg_json(json, 400, 300).unwrap();
    check_well_formed(&svg);
    assert!(svg.contains("width=\"400\" height=\"300\" viewBox=\"0 0 400 300\""));
    assert!(svg.contains("#00aa00"), "die Palette greift");

    let again = render_svg(
        &SnapshotSpec {
            visible: Some(VisibleSpec {
                last_bars: Some(40),
                ..VisibleSpec::default()
            }),
            ..serde_json::from_str(
                json.replace("\"visible\": { \"lastBars\": 40 },", "")
                    .as_str(),
            )
            .unwrap()
        },
        400,
        300,
    )
    .unwrap();
    assert_eq!(svg, again);
}

#[test]
fn bad_input_is_an_error_not_an_empty_chart() {
    let err = |json: &str| render_svg_json(json, 400, 300).unwrap_err();
    assert!(err(r#"{"candles": [], "timeframe": "7x"}"#).contains("Zeitrahmen"));
    assert!(err(r#"{"candles": [], "theme": "pink"}"#).contains("Theme"));
    assert!(
        err(r#"{"candles": [], "indicators": [{"name": "nope"}]}"#).contains("nope")
            || !err(r#"{"candles": [], "indicators": [{"name": "nope"}]}"#).is_empty()
    );
    assert!(err(r#"{"candles": [], "bogus": 1}"#).contains("bogus"));
    assert!(render_svg_json(r#"{"candles": []}"#, 0, 300).is_err());
}

#[test]
fn an_empty_chart_still_renders_a_document() {
    let svg = render_svg_json(r#"{"candles": []}"#, 320, 200).unwrap();
    check_well_formed(&svg);
}

fn explained_spec() -> SnapshotSpec {
    let mut spec = base_spec(120);
    spec.theme = Some("light".to_string());
    let time = |bar: usize| spec.candles[bar].time.0;
    spec.regime = serde_json::from_str(&format!(
        r##"[
            {{ "from": {}, "to": {}, "kind": "range", "label": "Seitwärts" }},
            {{ "from": {}, "to": {}, "kind": "trend-up" }},
            {{ "from": {}, "to": {}, "kind": "etwas-eigenes", "color": "#8844cc" }}
        ]"##,
        time(0),
        time(40),
        time(40),
        time(80),
        time(80),
        time(119)
    ))
    .unwrap();
    spec.score_strip = Some(
        serde_json::from_str(&format!(
            r##"{{ "values": [{}], "min": -1, "max": 1, "height": 14 }}"##,
            (0..120)
                .map(|i| format!(
                    r#"{{ "time": {}, "value": {:.3} }}"#,
                    time(i),
                    (i as f64 / 9.0).sin()
                ))
                .collect::<Vec<_>>()
                .join(",")
        ))
        .unwrap(),
    );
    spec
}

#[test]
fn regime_bands_and_the_score_strip_are_stable() {
    let svg = render_svg(&explained_spec(), 800, 400).unwrap();
    check_well_formed(&svg);
    assert!(
        svg.contains("Seitwärts"),
        "die Bandbeschriftung steht im Bild"
    );
    assert!(svg.contains("Score"));
    assert_golden("svg_regime_and_score_strip", &svg);
}

#[test]
fn regime_and_score_strip_come_through_the_json_entry_point() {
    let json = r##"{
        "timeframe": "5m",
        "regime": [ { "from": 0, "to": 600, "kind": "trend-down", "color": "#ff0000" } ],
        "scoreStrip": { "values": [ { "time": 300, "value": 0.5 } ], "min": 0, "max": 1,
                        "colors": ["#000000", "#808080", "#ffffff"] },
        "candles": [
            {"time": 0, "o": 10, "h": 12, "l": 9, "c": 11, "v": 1},
            {"time": 300, "o": 11, "h": 13, "l": 10, "c": 12, "v": 1},
            {"time": 600, "o": 12, "h": 12.5, "l": 8, "c": 9, "v": 1}
        ]
    }"##;
    let svg = render_svg_json(json, 400, 300).unwrap();
    check_well_formed(&svg);
    // 0.5 auf [0, 1] ist die Mitte der Skala.
    assert!(svg.contains("fill=\"#808080\""), "Mittelwert der Skala");
    assert!(render_svg_json(&json.replace("\"min\": 0", "\"min\": 1"), 400, 300).is_err());
    assert!(render_svg_json(&json.replace("trend-down", ""), 400, 300).is_err());
}

fn htf_spec() -> SnapshotSpec {
    let mut spec = base_spec(120);
    spec.htf = Some(
        serde_json::from_str(
            r#"{ "timeframe": "1h", "style": "boxes", "levels": ["prevHigh", "prevLow", "open"] }"#,
        )
        .unwrap(),
    );
    spec
}

#[test]
fn the_higher_timeframe_overlay_is_stable() {
    let svg = render_svg(&htf_spec(), 800, 400).unwrap();
    check_well_formed(&svg);
    assert!(svg.contains("P1h H") && svg.contains("1h open"));
    assert_golden("svg_htf_boxes_and_levels", &svg);
}

#[test]
fn the_higher_timeframe_comes_through_the_json_entry_point() {
    let json = r##"{
        "timeframe": "5m",
        "htf": { "timeframe": "1h", "style": "outline", "color": "#ff8800" },
        "candles": [
            {"time": 0, "o": 10, "h": 12, "l": 9, "c": 11, "v": 1},
            {"time": 300, "o": 11, "h": 13, "l": 10, "c": 12, "v": 1},
            {"time": 3600, "o": 12, "h": 12.5, "l": 8, "c": 9, "v": 1}
        ]
    }"##;
    let svg = render_svg_json(json, 400, 300).unwrap();
    check_well_formed(&svg);
    assert!(svg.contains("#ff8800"));
    // Nicht höher als der Chart, oder unbekannt: ein Fehler statt eines stillen Bildes.
    assert!(render_svg_json(&json.replace("\"1h\"", "\"5m\""), 400, 300).is_err());
    assert!(render_svg_json(&json.replace("\"outline\"", "\"fancy\""), 400, 300).is_err());
}

// --- Präsentationsprofil -------------------------------------------------------------

fn presented(scale: f64, quiet: Option<bool>) -> SnapshotSpec {
    let mut spec = base_spec(120);
    spec.indicators = vec![IndicatorSpec {
        name: "rsi".to_string(),
        params: Default::default(),
        id: None,
        height: None,

        opacity: None,
    }];
    spec.presentation = Some(PresentationSpec {
        scale: Some(scale),
        font_family: None,
        soft_candles: None,
        quiet,
    });
    spec
}

/// Alles nach der ersten Zeile: der Kopf trägt Ausgabegröße und `viewBox`.
fn body(svg: &str) -> &str {
    svg.split_once('\n').expect("Kopfzeile").1
}

#[test]
fn the_presentation_scale_enlarges_the_whole_image_uniformly() {
    let mut spec = presented(2.0, Some(false));
    spec.presentation.as_mut().unwrap().soft_candles = Some(false);
    let big = render_svg(&spec, 1600, 800).unwrap();
    assert!(
        big.starts_with(r#"<svg xmlns="http://www.w3.org/2000/svg" width="1600" height="800" viewBox="0 0 800 400">"#),
        "{}",
        big.lines().next().unwrap()
    );
    // Derselbe Inhalt wie ohne Profil in halber Größe: alles wächst gemeinsam.
    let mut plain = presented(1.0, Some(false));
    plain.presentation = None;
    plain.candle_width = Some(0.8);
    let small = render_svg(&plain, 800, 400).unwrap();
    assert_eq!(body(&big), body(&small));
    check_well_formed(&big);
}

#[test]
fn the_presentation_font_family_reaches_every_label() {
    let mut spec = presented(1.0, None);
    spec.presentation.as_mut().unwrap().font_family =
        Some("'Newsreader', Georgia, serif".to_string());
    let svg = render_svg(&spec, 800, 400).unwrap();
    assert!(svg.contains(r#"font-family="&apos;Newsreader&apos;, Georgia, serif""#));
    assert!(!svg.contains("Inter"), "keine Standardschrift mehr");
    check_well_formed(&svg);
}

#[test]
fn a_quiet_profile_drops_the_busy_parts_unless_asked_for() {
    let scene = SnapshotScene::build(&presented(2.0, None), 800, 400).unwrap();
    assert!(!scene.state.options.show_last_price);
    assert!(!scene.state.options.show_volume);
    assert!(!scene.state.options.show_crosshair);

    let mut spec = presented(2.0, None);
    spec.show_last_price = Some(true);
    let scene = SnapshotScene::build(&spec, 800, 400).unwrap();
    assert!(
        scene.state.options.show_last_price,
        "ausdrückliches Feld gewinnt"
    );

    let scene = SnapshotScene::build(&presented(2.0, Some(false)), 800, 400).unwrap();
    assert!(scene.state.options.show_last_price);
}

#[test]
fn a_bad_presentation_is_an_error() {
    let err = |json: &str| render_svg_json(json, 400, 300).unwrap_err();
    assert!(err(r#"{"candles": [], "presentation": {"scale": 0.2}}"#).contains("Vergrößerung"));
    assert!(err(r#"{"candles": [], "presentation": {"scale": 9}}"#).contains("Vergrößerung"));
    assert!(err(r#"{"candles": [], "presentation": {"fontFamily": " "}}"#).contains("Schrift"));
    assert!(err(r#"{"candles": [], "presentation": {"zoom": 2}}"#).contains("zoom"));
}

#[test]
fn palette_line_slots_colour_the_lines_in_order() {
    let mut spec = base_spec(120);
    spec.theme = Some("light".to_string());
    spec.palette = [
        ("line".to_string(), "#028baa".to_string()),
        ("line2".to_string(), "#b45309".to_string()),
        ("line3".to_string(), "#6d28d9".to_string()),
    ]
    .into_iter()
    .collect();
    spec.indicators = vec![IndicatorSpec {
        name: "bollinger".to_string(),
        params: Default::default(),
        id: None,
        height: None,

        opacity: None,
    }];
    let scene = SnapshotScene::build(&spec, 800, 400).unwrap();
    let pane = &scene.indicator_panes[0];
    let colors: Vec<(u8, u8, u8)> = pane
        .line_colors(&scene.state, &scene.indicator_panes)
        .iter()
        .map(|(_, _, c)| (c.r, c.g, c.b))
        .collect();
    assert_eq!(colors[..3], [(2, 139, 170), (180, 83, 9), (109, 40, 217)]);

    let err = |json: &str| render_svg_json(json, 400, 300).unwrap_err();
    assert!(err(r##"{"candles": [], "palette": {"line9": "#000000"}}"##).contains("line9"));
    assert!(err(r##"{"candles": [], "palette": {"line1": "#000000"}}"##).contains("line1"));
}

// --- Aufbau, Kerzenbreite, Zeitachse ---------------------------------------------------

/// Breite des ersten Beschnitts im Dokument (der Beschnitt der Kerzen).
fn first_clip(svg: &str) -> (f64, f64) {
    let rect = svg
        .split("<clipPath id=\"clip0\"><rect ")
        .nth(1)
        .expect("Beschnitt");
    let attr = |name: &str| -> f64 {
        rect.split(&format!("{name}=\""))
            .nth(1)
            .and_then(|r| r.split('"').next())
            .and_then(|v| v.parse().ok())
            .expect(name)
    };
    (attr("x"), attr("width"))
}

#[test]
fn a_reveal_clips_the_drawing_but_keeps_the_axes_still() {
    let full = presented(1.0, None);
    let mut left = presented(1.0, None);
    left.reveal = Some(Reveal {
        from: None,
        to: Some(59.0),
    });
    let mut right = presented(1.0, None);
    right.reveal = Some(Reveal {
        from: Some(60.0),
        to: None,
    });

    let svg_full = render_svg(&full, 800, 400).unwrap();
    let svg_left = render_svg(&left, 800, 400).unwrap();
    let svg_right = render_svg(&right, 800, 400).unwrap();
    for svg in [&svg_left, &svg_right] {
        check_well_formed(svg);
    }

    let (x_full, w_full) = first_clip(&svg_full);
    let (x_left, w_left) = first_clip(&svg_left);
    let (x_right, w_right) = first_clip(&svg_right);
    assert_eq!(x_full, 0.0);
    assert_eq!(x_left, 0.0);
    assert!(
        w_left < w_full && w_left > w_full * 0.3,
        "{w_left} von {w_full}"
    );
    // Bis Bar 59 und ab Bar 60 treffen sich an derselben Kante (59,5).
    assert!((x_right - w_left).abs() < 0.02, "{x_right} gegen {w_left}");
    assert!((x_right + w_right - w_full).abs() < 0.02);

    // Die Achsen stehen still: dieselben Beschriftungen in allen drei Bildern.
    let labels = |svg: &str| -> Vec<String> {
        svg.lines()
            .filter(|l| l.starts_with("<text"))
            .map(str::to_string)
            .collect()
    };
    assert_eq!(labels(&svg_full), labels(&svg_left));
    assert_eq!(labels(&svg_full), labels(&svg_right));
}

#[test]
fn a_growing_reveal_grows_the_drawing_monotonically() {
    let mut last = -1.0;
    for step in 0..=20 {
        let mut spec = presented(1.0, None);
        spec.reveal = Some(Reveal {
            from: None,
            to: Some(20.0 + step as f64 * 0.37),
        });
        let (_, width) = first_clip(&render_svg(&spec, 800, 400).unwrap());
        assert!(width > last, "Schritt {step}: {width} nach {last}");
        last = width;
    }
}

#[test]
fn candle_width_and_german_time_labels() {
    let mut spec = presented(1.0, None);
    spec.candle_width = Some(0.9);
    let wide = SnapshotScene::build(&spec, 800, 400).unwrap();
    assert_eq!(wide.state.viewport.bar_width_ratio, 0.9);
    let default = SnapshotScene::build(&presented(1.0, None), 800, 400).unwrap();
    assert_eq!(
        default.state.viewport.bar_width_ratio, 0.8,
        "Profil-Standard"
    );

    let mut daily = SnapshotSpec {
        candles: CandleGenerator::new(
            GeneratorConfig::crypto()
                .with_seed(7)
                .with_timeframe(Timeframe::D1),
        )
        .generate(90),
        timeframe: Some("1d".to_string()),
        time_labels: Some("de".to_string()),
        ..SnapshotSpec::default()
    };
    let svg = render_svg(&daily, 800, 400).unwrap();
    assert!(
        [
            "Jan.", "Feb.", "März", "Apr.", "Mai", "Juni", "Juli", "Aug.", "Sept.", "Okt.", "Nov.",
            "Dez."
        ]
        .iter()
        .any(|m| svg.contains(m)),
        "deutsche Monatsnamen"
    );
    daily.time_labels = Some("fr".to_string());
    assert!(render_svg(&daily, 800, 400).unwrap_err().contains("fr"));

    let err = |json: &str| render_svg_json(json, 400, 300).unwrap_err();
    assert!(err(r#"{"candles": [], "candleWidth": 1.5}"#).contains("Kerzenbreite"));
    assert!(err(r#"{"candles": [], "reveal": {"until": 3}}"#).contains("until"));
}

#[test]
fn a_presentation_draws_soft_candles() {
    let mut spec = presented(1.0, None);
    spec.candle_style = Some("hollow".to_string());
    let svg = render_svg(&spec, 800, 400).unwrap();
    check_well_formed(&svg);
    assert!(svg.contains(" rx=\""), "abgerundete Körper");
    assert!(svg.contains("stroke-linecap=\"round\""), "runde Dochte");
    assert!(
        svg.contains("fill-opacity=\"0.16\""),
        "getönte steigende Kerzen"
    );

    spec.presentation.as_mut().unwrap().soft_candles = Some(false);
    let crisp = render_svg(&spec, 800, 400).unwrap();
    assert!(!crisp.contains(" rx=\""));
    assert!(!crisp.contains("fill-opacity=\"0.16\""));
}

// --- Erklärbild: Zonen, Fokus, Wertmarken, Quelle, Zahlformat ------------------------

fn explained(json_extra: &str) -> String {
    let candles = serde_json::to_string(&candles(120)).unwrap();
    format!(
        r#"{{"candles": {candles}, "timeframe": "5m", "theme": "light",
            "indicators": [{{"name": "rsi"}}] {json_extra} }}"#
    )
}

#[test]
fn a_pane_zone_is_filled_and_labelled() {
    let svg = render_svg_json(
        &explained(
            r##", "zones": [{"pane": "rsi", "from": 70, "color": "#8f5a09", "label": "über 70"}]"##,
        ),
        800,
        400,
    )
    .unwrap();
    check_well_formed(&svg);
    assert!(
        svg.contains(r##"fill="#8f5a09" fill-opacity="0.12""##),
        "Zonenfläche"
    );
    assert!(svg.contains(">über 70</text>"), "Zonenbeschriftung");
    // Eine Zone eines fehlenden Panes zeichnet nichts und ist kein Fehler.
    let none = render_svg_json(
        &explained(r##", "zones": [{"pane": "macd", "from": 0, "color": "#8f5a09"}]"##),
        800,
        400,
    )
    .unwrap();
    assert!(!none.contains("#8f5a09"));
}

#[test]
fn focus_dims_both_sides_and_callouts_stay_inside() {
    let c = candles(120);
    let (from, to) = (c[50].time.get(), c[70].time.get());
    let svg = render_svg_json(
        &explained(&format!(
            r##", "focus": {{"from": {from}, "to": {to}, "dim": 0.6}},
                "callouts": [{{"time": {t}, "value": {v}, "text": "Hoch", "anchor": "above"}}],
                "source": "Quelle: Probe""##,
            t = c[60].time.get(),
            v = c.iter().map(|k| k.h).fold(f64::MIN, f64::max),
        )),
        800,
        400,
    )
    .unwrap();
    check_well_formed(&svg);
    assert_eq!(
        svg.matches(r##"fill="#ffffff" fill-opacity="0.6""##)
            .count(),
        2,
        "links und rechts gedämpft"
    );
    assert!(svg.contains(">Quelle: Probe</text>"));
    // Der höchste Wert liegt am oberen Rand: die Marke klappt nach unten, statt aus dem
    // Bild zu ragen.
    let attr = |line: &str, name: &str| -> f64 {
        line.split(&format!(" {name}=\""))
            .nth(1)
            .and_then(|r| r.split('"').next())
            .and_then(|v| v.parse().ok())
            .expect(name)
    };
    let text = svg
        .lines()
        .find(|l| l.contains(">Hoch</text>"))
        .expect("Wertmarke");
    let dot = svg
        .lines()
        .rev()
        .find(|l| l.starts_with("<circle"))
        .expect("Punkt der Wertmarke");
    assert!(attr(text, "y") > attr(dot, "cy"), "unter dem Punkt: {text}");
}

#[test]
fn the_german_number_format_uses_a_decimal_comma() {
    let small: Vec<Candle> = candles(120)
        .into_iter()
        .map(|mut c| {
            c.o /= 10_000.0;
            c.h /= 10_000.0;
            c.l /= 10_000.0;
            c.c /= 10_000.0;
            c
        })
        .collect();
    let spec = |format: &str| {
        format!(
            r#"{{"candles": {}, "timeframe": "5m", "numberFormat": "{format}"}}"#,
            serde_json::to_string(&small).unwrap()
        )
    };
    let de = render_svg_json(&spec("de"), 800, 400).unwrap();
    let plain = render_svg_json(&spec("plain"), 800, 400).unwrap();
    let axis = |svg: &str| -> Vec<String> {
        svg.lines()
            .filter(|l| l.contains(r#"text-anchor="end""#))
            .map(str::to_string)
            .collect()
    };
    assert!(axis(&plain).iter().any(|l| l.contains('.')));
    assert!(axis(&de).iter().any(|l| l.contains(',')));
    assert!(render_svg_json(&spec("fr"), 800, 400)
        .unwrap_err()
        .contains("fr"));
}

#[test]
fn a_bad_explanation_is_an_error() {
    let err = |extra: &str| render_svg_json(&explained(extra), 400, 300).unwrap_err();
    assert!(err(r#", "focus": {"from": 10, "to": 5}"#).contains("Fokus"));
    assert!(err(r#", "focus": {"from": 1, "to": 5, "dim": 2}"#).contains("dim"));
    assert!(err(r#", "callouts": [{"time": 1, "value": 1, "text": " "}]"#).contains("Wertmarke"));
    assert!(
        err(r#", "callouts": [{"time": 1, "value": 1, "text": "x", "anchor": "up"}]"#)
            .contains("up")
    );
    assert!(err(r#", "zones": [{"pane": "rsi", "below": 3}]"#).contains("below"));
}

#[test]
fn the_same_indicator_can_appear_twice_in_an_image() {
    let mut spec = base_spec(120);
    spec.indicators = ["rsi", "rsi"]
        .iter()
        .map(|name| IndicatorSpec {
            name: name.to_string(),
            params: Default::default(),
            id: None,
            height: None,

            opacity: None,
        })
        .collect();
    let scene = SnapshotScene::build(&spec, 800, 400).unwrap();
    let ids: Vec<&str> = scene
        .indicator_panes
        .iter()
        .map(|p| p.pane_id.as_str())
        .collect();
    assert_eq!(ids, ["pane-rsi", "pane-rsi-2"]);
}

// --- Kamerafahrt und Einblenden ---------------------------------------------------

fn camera(extra: &str) -> String {
    let candles = serde_json::to_string(&candles(200)).unwrap();
    format!(r#"{{"candles": {candles}, "timeframe": "5m", "showLastPrice": false {extra} }}"#)
}

#[test]
fn a_fractional_view_moves_the_candles_by_a_fraction() {
    let x_of_first_body = |svg: &str| -> f64 {
        svg.lines()
            .filter(|l| l.starts_with("<rect") && !l.contains("width=\"800\""))
            .filter_map(|l| {
                l.split(" x=\"")
                    .nth(1)
                    .and_then(|r| r.split('"').next())
                    .and_then(|v| v.parse::<f64>().ok())
            })
            .find(|x| *x > 100.0)
            .expect("eine Kerze")
    };
    let at = |from: f64| {
        render_svg_json(
            &camera(&format!(
                r#", "visible": {{"fromBar": {from}, "toBar": {}}}, "priceScale": {{"fit": "all"}}"#,
                from + 60.0
            )),
            800,
            400,
        )
        .unwrap()
    };
    let (a, b, c) = (at(100.0), at(100.25), at(100.5));
    let (xa, xb, xc) = (
        x_of_first_body(&a),
        x_of_first_body(&b),
        x_of_first_body(&c),
    );
    // Gleichmäßige Schritte nach links: kein Einrasten auf ganze Bars.
    assert!(xb < xa && xc < xb, "{xa} {xb} {xc}");
    assert!(((xa - xb) - (xb - xc)).abs() < 0.5, "{xa} {xb} {xc}");
}

#[test]
fn a_whole_series_price_scale_stays_still_while_the_view_moves() {
    let axis = |svg: &str| -> Vec<String> {
        svg.lines()
            .filter(|l| l.contains(r#"text-anchor="end""#))
            .map(str::to_string)
            .collect()
    };
    let at = |from: f64, scale: &str| {
        render_svg_json(
            &camera(&format!(
                r#", "visible": {{"fromBar": {from}, "toBar": {}}} {scale}"#,
                from + 40.0
            )),
            800,
            400,
        )
        .unwrap()
    };
    let fixed = r#", "priceScale": {"fit": "all"}"#;
    assert_eq!(axis(&at(20.0, fixed)), axis(&at(140.0, fixed)));
    // Ohne festgelegte Skala folgt sie dem Ausschnitt.
    assert_ne!(axis(&at(20.0, "")), axis(&at(140.0, "")));
    let own = r#", "priceScale": {"min": 50, "max": 150}"#;
    assert!(at(20.0, own).contains(">100</text>"));
}

#[test]
fn an_indicator_can_be_faded() {
    let svg = render_svg_json(
        &camera(r#", "indicators": [{"name": "rsi", "opacity": 0.25}, {"name": "sma"}]"#),
        800,
        400,
    )
    .unwrap();
    check_well_formed(&svg);
    assert_eq!(svg.matches(r#"<g opacity="0.25">"#).count(), 1);
}

#[test]
fn bad_camera_values_are_errors() {
    let err = |extra: &str| render_svg_json(&camera(extra), 400, 300).unwrap_err();
    assert!(err(r#", "visible": {"fromBar": 10}"#).contains("zusammen"));
    assert!(err(r#", "visible": {"fromBar": 10, "toBar": 10.5}"#).contains("toBar"));
    assert!(err(r#", "priceScale": {"min": 5, "max": 5}"#).contains("Preisskala"));
    assert!(err(r#", "priceScale": {"fit": "some"}"#).contains("some"));
    assert!(err(r#", "indicators": [{"name": "rsi", "opacity": 2}]"#).contains("opacity"));
}
