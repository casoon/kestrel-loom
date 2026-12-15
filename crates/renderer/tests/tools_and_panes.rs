//! Zeichenwerkzeuge und Pane-Trennlinien über den `EventHandler`: Ereignisfolgen
//! hinein, Zustand heraus — so, wie die Einbindung sie liefert.

use std::collections::HashMap;

use kestrel_loom::core::{
    Candle, ChartState, EventHandler, IndicatorPane, KeyboardEvent, MagnetMode, MouseButton,
    MouseEvent, PriceLine, PriceLinePhase, PriceLineStyle, Seconds, Timeframe,
    DEFAULT_PANE_FRACTION, MAX_PANES_SHARE, PANE_MIN_HEIGHT_PX,
};
use kestrel_loom::tools::{ToolKind, ToolNode, TrendLine};

const HEIGHT: f64 = 600.0;

fn state() -> ChartState {
    let mut state = ChartState::new(800, HEIGHT as u32, Timeframe::H1);
    let candles: Vec<_> = (0..200)
        .map(|i| {
            Candle::new(
                Seconds::new(1_600_000_000 + i * 3600),
                100.0,
                105.0,
                95.0,
                102.0,
                10.0,
            )
        })
        .collect();
    state.set_candles(candles);
    state
}

struct Rig {
    handler: EventHandler,
    state: ChartState,
    panes: Vec<IndicatorPane>,
}

impl Rig {
    fn new() -> Self {
        Self {
            handler: EventHandler::new(),
            state: state(),
            panes: Vec::new(),
        }
    }

    fn with_panes() -> Self {
        let mut rig = Self::new();
        for (id, name) in [("pane-rsi", "rsi"), ("pane-macd", "macd")] {
            rig.panes
                .push(IndicatorPane::new(id, name, HashMap::new(), DEFAULT_PANE_FRACTION).unwrap());
        }
        rig
    }

    fn send(&mut self, event: MouseEvent) {
        self.handler
            .handle_mouse_event_with_panes(event, &mut self.state, &mut self.panes);
    }

    fn down(&mut self, x: f64, y: f64) {
        self.send(MouseEvent::Down {
            x,
            y,
            button: MouseButton::Left,
        });
    }

    fn mv(&mut self, x: f64, y: f64) {
        self.send(MouseEvent::Move { x, y });
    }

    fn up(&mut self, x: f64, y: f64) {
        self.send(MouseEvent::Up {
            x,
            y,
            button: MouseButton::Left,
        });
    }

    fn click(&mut self, x: f64, y: f64) {
        self.mv(x, y);
        self.down(x, y);
        self.up(x, y);
    }

    fn drag(&mut self, from: (f64, f64), to: (f64, f64)) {
        self.mv(from.0, from.1);
        self.down(from.0, from.1);
        self.mv((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0);
        self.mv(to.0, to.1);
        self.up(to.0, to.1);
    }

    fn key(&mut self, key: &str) {
        self.handler.handle_keyboard_event(
            KeyboardEvent::KeyDown {
                key: key.to_string(),
            },
            &mut self.state,
        );
    }

    fn tool_count(&self) -> usize {
        self.state.tool_manager.count()
    }

    fn fractions(&self) -> Vec<f64> {
        self.panes.iter().map(|p| p.height_fraction).collect()
    }

    /// Bildschirmlage eines Knotens.
    fn at(&self, node: &ToolNode) -> (f64, f64) {
        (
            self.state.viewport.time_to_x(node.time),
            self.state.viewport.price_to_y(node.price),
        )
    }

    fn nodes(&self, id: &str) -> Vec<ToolNode> {
        self.state
            .tool_manager
            .get_tool(id)
            .unwrap()
            .nodes()
            .to_vec()
    }
}

// ---------------------------------------------------------------------------
// Werkzeuge setzen
// ---------------------------------------------------------------------------

#[test]
fn two_clicks_place_a_trend_line_and_disarm() {
    let mut rig = Rig::new();
    rig.state.arm_tool(Some(ToolKind::Trend));

    rig.click(200.0, 200.0);
    assert_eq!(rig.tool_count(), 0, "ein Klick setzt noch nichts");
    assert_eq!(rig.state.tool_input.anchors.len(), 1);

    rig.click(400.0, 300.0);
    assert_eq!(rig.tool_count(), 1);
    assert_eq!(rig.state.tool_input.armed, None, "danach wieder Cursor");
    assert_eq!(
        rig.state.selected_tools.len(),
        1,
        "die neue Zeichnung ist gewählt"
    );

    let id = rig.state.selected_tools[0].clone();
    let nodes = rig.nodes(&id);
    let (x0, y0) = rig.at(&nodes[0]);
    let (x1, y1) = rig.at(&nodes[1]);
    assert!((x0 - 200.0).abs() < 1.0 && (y0 - 200.0).abs() < 1.0);
    assert!((x1 - 400.0).abs() < 1.0 && (y1 - 300.0).abs() < 1.0);
}

#[test]
fn one_click_tools_finish_on_the_first_click() {
    for kind in [ToolKind::HLine, ToolKind::VLine] {
        let mut rig = Rig::new();
        rig.state.arm_tool(Some(kind));
        rig.click(300.0, 250.0);
        assert_eq!(rig.tool_count(), 1, "{kind:?}");
        assert_eq!(rig.state.tool_input.armed, None);
    }
}

#[test]
fn a_preview_follows_the_pointer_between_clicks() {
    let mut rig = Rig::new();
    rig.state.arm_tool(Some(ToolKind::Rect));

    rig.mv(100.0, 100.0);
    let first = rig
        .state
        .tool_input
        .preview
        .clone()
        .expect("Vorschau vor dem ersten Klick");
    rig.click(100.0, 100.0);
    rig.mv(250.0, 180.0);
    let second = rig
        .state
        .tool_input
        .preview
        .clone()
        .expect("Vorschau nach dem ersten Klick");

    assert_ne!(first, second, "die Vorschau folgt dem Zeiger");
    assert_eq!(rig.tool_count(), 0, "die Vorschau ist keine Zeichnung");
}

#[test]
fn escape_cancels_a_placement_in_progress() {
    let mut rig = Rig::new();
    rig.state.arm_tool(Some(ToolKind::Trend));
    rig.click(200.0, 200.0);

    rig.key("Escape");

    assert_eq!(rig.state.tool_input.armed, None);
    assert!(rig.state.tool_input.anchors.is_empty());
    rig.click(300.0, 300.0);
    assert_eq!(rig.tool_count(), 0, "ohne Werkzeug setzt der Klick nichts");
}

#[test]
fn arming_none_disarms() {
    let mut rig = Rig::new();
    rig.state.arm_tool(Some(ToolKind::HLine));
    rig.state.arm_tool(None);
    rig.click(300.0, 250.0);
    assert_eq!(rig.tool_count(), 0);
}

#[test]
fn the_chart_does_not_pan_while_a_tool_is_armed() {
    let mut rig = Rig::new();
    let before = rig.state.viewport.bars();
    rig.state.arm_tool(Some(ToolKind::Trend));

    rig.drag((300.0, 200.0), (150.0, 220.0));

    assert_eq!(rig.state.viewport.bars(), before);
    assert!(!rig.state.viewport.price_locked);
}

#[test]
fn a_double_click_that_finishes_a_tool_does_not_reset_the_view() {
    let mut rig = Rig::new();
    rig.state.arm_tool(Some(ToolKind::Trend));
    rig.click(200.0, 200.0);
    rig.mv(260.0, 240.0);
    rig.down(260.0, 240.0);
    rig.state.viewport.price_locked = true;
    rig.up(260.0, 240.0);
    rig.send(MouseEvent::DoubleClick { x: 260.0, y: 240.0 });

    assert!(rig.state.viewport.price_locked, "die Ansicht bleibt");
}

#[test]
fn the_magnet_snaps_placement_to_the_candle_high() {
    let mut rig = Rig::new();
    rig.state.magnet_mode = MagnetMode::Strong;
    rig.state.arm_tool(Some(ToolKind::HLine));

    let candle = rig.state.candles()[100].clone();
    let x = rig.state.viewport.time_to_x(candle.time);
    // Ein paar Pixel unter dem Hoch der Kerze.
    let y = rig.state.viewport.price_to_y(candle.h) + 6.0;
    rig.click(x, y);

    let id = rig.state.selected_tools[0].clone();
    assert_eq!(rig.nodes(&id)[0].price, candle.h);
    assert_eq!(rig.nodes(&id)[0].time, candle.time);
}

#[test]
fn without_the_magnet_placement_is_exact() {
    let mut rig = Rig::new();
    rig.state.arm_tool(Some(ToolKind::HLine));
    let candle = rig.state.candles()[100].clone();
    let x = rig.state.viewport.time_to_x(candle.time);
    let y = rig.state.viewport.price_to_y(candle.h) + 6.0;
    rig.click(x, y);

    let id = rig.state.selected_tools[0].clone();
    assert!((rig.nodes(&id)[0].price - candle.h).abs() > 0.01);
}

#[test]
fn clicks_outside_the_price_chart_do_not_place() {
    let mut rig = Rig::with_panes();
    rig.state.arm_tool(Some(ToolKind::HLine));
    // Unten, im Indikator-Pane.
    rig.state.viewport.pane_inset = HEIGHT * 0.5;
    rig.click(300.0, HEIGHT - 60.0);
    assert_eq!(rig.tool_count(), 0);
    assert_eq!(
        rig.state.tool_input.armed,
        Some(ToolKind::HLine),
        "bleibt bereit"
    );
}

#[test]
fn the_text_tool_waits_for_its_label() {
    let mut rig = Rig::new();
    rig.state.arm_tool(Some(ToolKind::Text));
    rig.click(300.0, 250.0);

    assert_eq!(
        rig.tool_count(),
        0,
        "ohne Beschriftung noch keine Zeichnung"
    );
    assert!(rig.state.tool_input.pending_text.is_some());

    let id = rig.state.commit_pending_text("Widerstand").expect("ID");
    assert_eq!(rig.tool_count(), 1);
    assert!(rig.state.tool_manager.get_tool(&id).is_some());
    assert!(rig.state.tool_input.pending_text.is_none());
    assert_eq!(rig.state.tool_input.armed, None);

    assert!(rig.state.undo_tools());
    assert_eq!(rig.tool_count(), 0, "ein Schritt");
}

#[test]
fn an_empty_label_sets_nothing() {
    let mut rig = Rig::new();
    rig.state.arm_tool(Some(ToolKind::Text));
    rig.click(300.0, 250.0);

    assert_eq!(rig.state.commit_pending_text("   "), None);
    assert_eq!(rig.tool_count(), 0);
    assert_eq!(rig.state.tool_input.armed, None);
    assert!(!rig.state.undo_tools(), "nichts zum Rückgängigmachen");
}

#[test]
fn placing_is_one_undo_step_and_redo_brings_it_back() {
    let mut rig = Rig::new();
    rig.state.arm_tool(Some(ToolKind::Trend));
    rig.click(200.0, 200.0);
    rig.click(400.0, 300.0);

    assert!(rig.state.undo_tools());
    assert_eq!(rig.tool_count(), 0);
    assert!(!rig.state.undo_tools());
    assert!(rig.state.redo_tools());
    assert_eq!(rig.tool_count(), 1);
}

#[test]
fn ids_stay_unique_after_undo_and_redo() {
    let mut rig = Rig::new();
    rig.state.arm_tool(Some(ToolKind::HLine));
    rig.click(200.0, 200.0);
    rig.state.undo_tools();
    rig.state.redo_tools();

    rig.state.arm_tool(Some(ToolKind::HLine));
    rig.click(300.0, 300.0);

    assert_eq!(rig.tool_count(), 2, "die zweite ersetzt die erste nicht");
}

// ---------------------------------------------------------------------------
// Zeichnungen ändern
// ---------------------------------------------------------------------------

/// Eine Trendlinie fest im Bild, ausgewählt, mit leerem Verlauf.
fn rig_with_trend() -> (Rig, String) {
    let mut rig = Rig::new();
    let vp = &rig.state.viewport;
    let node = |x: f64, y: f64| ToolNode::new(vp.x_to_time(x), vp.y_to_price(y));
    let line = TrendLine::with_nodes(
        "trend-1".to_string(),
        node(200.0, 200.0),
        node(400.0, 300.0),
    );
    rig.state.tool_manager.add_tool(Box::new(line));
    rig.state.selected_tools = vec!["trend-1".to_string()];
    (rig, "trend-1".to_string())
}

#[test]
fn dragging_a_handle_moves_that_anchor_only() {
    let (mut rig, id) = rig_with_trend();
    let before = rig.nodes(&id);
    let end = rig.at(&before[1]);

    rig.drag(end, (end.0 + 80.0, end.1 - 40.0));

    let after = rig.nodes(&id);
    assert_eq!(after[0], before[0], "der andere Anker bleibt");
    let moved = rig.at(&after[1]);
    assert!((moved.0 - (end.0 + 80.0)).abs() < 1.0);
    assert!((moved.1 - (end.1 - 40.0)).abs() < 1.0);
}

#[test]
fn hovering_a_selected_anchor_marks_it_and_changes_the_cursor() {
    let (mut rig, id) = rig_with_trend();
    let start = rig.at(&rig.nodes(&id)[0]);

    rig.mv(start.0 + 2.0, start.1 + 2.0);

    assert_eq!(rig.state.tool_input.hover_handle, Some((id, 0)));
    assert_eq!(
        rig.handler
            .cursor_at(start.0, start.1, &rig.state, &rig.panes),
        Some("grab")
    );
    rig.mv(300.0, 100.0);
    assert_eq!(rig.state.tool_input.hover_handle, None);
}

#[test]
fn dragging_the_body_moves_the_whole_drawing() {
    let (mut rig, id) = rig_with_trend();
    let before = rig.nodes(&id);
    let (x0, y0) = rig.at(&before[0]);
    let (x1, y1) = rig.at(&before[1]);
    let mid = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);

    rig.drag(mid, (mid.0 + 60.0, mid.1 + 30.0));

    let after = rig.nodes(&id);
    for (a, b) in after.iter().zip(&before) {
        let (ax, ay) = rig.at(a);
        let (bx, by) = rig.at(b);
        assert!((ax - bx - 60.0).abs() < 1.0, "x: {ax} gegen {bx}");
        assert!((ay - by - 30.0).abs() < 1.0, "y: {ay} gegen {by}");
    }
}

#[test]
fn one_edit_is_one_undo_step() {
    let (mut rig, id) = rig_with_trend();
    let before = rig.nodes(&id);
    let end = rig.at(&before[1]);

    rig.drag(end, (end.0 + 80.0, end.1 - 40.0));
    assert_ne!(rig.nodes(&id), before);

    assert!(rig.state.undo_tools());
    assert_eq!(
        rig.nodes(&id),
        before,
        "ein Schritt macht das ganze Ziehen rückgängig"
    );
    assert!(!rig.state.undo_tools());
}

#[test]
fn a_click_on_a_drawing_selects_without_an_undo_step_or_a_change() {
    let (mut rig, id) = rig_with_trend();
    rig.state.selected_tools.clear();
    let revision = rig.state.tool_input.revision;
    let (x0, y0) = rig.at(&rig.nodes(&id)[0]);
    let (x1, y1) = rig.at(&rig.nodes(&id)[1]);
    let mid = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);

    rig.click(mid.0, mid.1);

    assert_eq!(rig.state.selected_tools, vec![id]);
    assert_eq!(rig.state.tool_input.revision, revision, "keine Änderung");
    assert!(!rig.state.undo_tools());
}

#[test]
fn a_click_on_empty_chart_clears_the_selection_and_pans() {
    let (mut rig, _) = rig_with_trend();
    let before = rig.state.viewport.bars();

    rig.drag((600.0, 100.0), (500.0, 100.0));

    assert!(rig.state.selected_tools.is_empty());
    assert_ne!(
        rig.state.viewport.bars(),
        before,
        "der Chart wurde verschoben"
    );
}

#[test]
fn delete_removes_the_selection_as_one_undo_step() {
    let (mut rig, id) = rig_with_trend();

    rig.key("Delete");
    assert_eq!(rig.tool_count(), 0);
    assert!(rig.state.selected_tools.is_empty());

    assert!(rig.state.undo_tools());
    assert!(rig.state.tool_manager.get_tool(&id).is_some());
}

#[test]
fn backspace_deletes_too() {
    let (mut rig, _) = rig_with_trend();
    rig.key("Backspace");
    assert_eq!(rig.tool_count(), 0);
}

#[test]
fn the_revision_counts_every_change_but_not_selection() {
    let mut rig = Rig::new();
    let mut last = rig.state.tool_input.revision;
    let moved = |rig: &Rig, last: &mut u32| {
        let now = rig.state.tool_input.revision;
        let changed = now != *last;
        *last = now;
        changed
    };

    rig.state.arm_tool(Some(ToolKind::HLine));
    assert!(!moved(&rig, &mut last), "Bereitlegen ändert nichts");
    rig.click(300.0, 250.0);
    assert!(moved(&rig, &mut last), "Setzen");
    rig.key("Delete");
    assert!(moved(&rig, &mut last), "Löschen");
    rig.state.undo_tools();
    assert!(moved(&rig, &mut last), "Rückgängig");
    rig.state.redo_tools();
    assert!(moved(&rig, &mut last), "Wiederholen");
}

// ---------------------------------------------------------------------------
// Panes
// ---------------------------------------------------------------------------

/// Höhe der Trennlinien bei zwei Panes zu je 0,28: 600 · 0,44 und danach 168 weiter.
const SEP_0: f64 = HEIGHT * 0.44;
const SEP_1: f64 = SEP_0 + HEIGHT * 0.28;

#[test]
fn the_cursor_is_row_resize_over_a_separator() {
    let rig = Rig::with_panes();
    for y in [SEP_0, SEP_0 + 3.0, SEP_1 - 3.0] {
        assert_eq!(
            rig.handler.cursor_at(300.0, y, &rig.state, &rig.panes),
            Some("row-resize"),
            "y = {y}"
        );
    }
    assert_eq!(
        rig.handler
            .cursor_at(300.0, SEP_0 + 40.0, &rig.state, &rig.panes),
        None
    );
    assert_eq!(
        rig.handler.cursor_at(300.0, 100.0, &rig.state, &rig.panes),
        None
    );
}

#[test]
fn dragging_the_first_separator_trades_height_with_the_price_chart() {
    let mut rig = Rig::with_panes();
    let before = rig.fractions();

    rig.drag((300.0, SEP_0), (300.0, SEP_0 + 30.0));

    let after = rig.fractions();
    assert!(
        (after[0] - (before[0] - 0.05)).abs() < 1e-9,
        "nach unten verkleinert"
    );
    assert_eq!(after[1], before[1], "das andere Pane bleibt");
}

#[test]
fn dragging_up_is_capped_so_the_price_chart_keeps_its_share() {
    let mut rig = Rig::with_panes();
    rig.drag((300.0, SEP_0), (300.0, 0.0));

    let total: f64 = rig.fractions().iter().sum();
    assert!(total <= MAX_PANES_SHARE + 1e-9, "Summe {total}");
    assert!((rig.fractions()[0] - (MAX_PANES_SHARE - 0.28)).abs() < 1e-9);
}

#[test]
fn dragging_between_panes_keeps_their_sum() {
    let mut rig = Rig::with_panes();
    let sum: f64 = rig.fractions().iter().sum();

    rig.drag((300.0, SEP_1), (300.0, SEP_1 + 24.0));

    let after = rig.fractions();
    assert!((after[0] - 0.28 - 0.04).abs() < 1e-9);
    assert!((after[1] - 0.28 + 0.04).abs() < 1e-9);
    assert!((after.iter().sum::<f64>() - sum).abs() < 1e-9);
}

#[test]
fn a_pane_never_gets_smaller_than_the_minimum() {
    let mut rig = Rig::with_panes();
    rig.drag((300.0, SEP_1), (300.0, HEIGHT));
    rig.drag((300.0, SEP_0), (300.0, HEIGHT));

    let min = PANE_MIN_HEIGHT_PX / HEIGHT;
    for fraction in rig.fractions() {
        assert!(fraction >= min - 1e-9, "{fraction} < {min}");
    }
}

#[test]
fn dragging_a_separator_does_not_pan() {
    let mut rig = Rig::with_panes();
    let before = rig.state.viewport.bars();
    rig.drag((300.0, SEP_0), (100.0, SEP_0 + 30.0));
    assert_eq!(rig.state.viewport.bars(), before);
    assert!(!rig.state.viewport.price_locked);
}

#[test]
fn the_drag_ends_on_release() {
    let mut rig = Rig::with_panes();
    rig.drag((300.0, SEP_0), (300.0, SEP_0 + 30.0));
    let after = rig.fractions();

    rig.mv(300.0, SEP_0 + 100.0);

    assert_eq!(rig.fractions(), after);
}

#[test]
fn a_double_click_on_a_separator_restores_the_default_heights() {
    let mut rig = Rig::with_panes();
    rig.drag((300.0, SEP_1), (300.0, SEP_1 + 24.0));
    rig.state.viewport.price_locked = true;
    assert_ne!(rig.fractions(), vec![0.28, 0.28]);

    rig.send(MouseEvent::DoubleClick { x: 300.0, y: SEP_0 });

    assert_eq!(rig.fractions(), vec![0.28, 0.28]);
    assert!(rig.state.viewport.price_locked, "die Ansicht bleibt");
}

#[test]
fn a_double_click_elsewhere_still_resets_the_view() {
    let mut rig = Rig::with_panes();
    rig.state.viewport.price_locked = true;
    rig.send(MouseEvent::DoubleClick { x: 300.0, y: 100.0 });
    assert!(!rig.state.viewport.price_locked);
}

#[test]
fn separators_exist_between_panes_only_while_they_have_own_height() {
    // Ohne Panes gibt es keine Trennlinie, und ein Klick wird zum Pan.
    let mut rig = Rig::new();
    assert_eq!(
        rig.handler.cursor_at(300.0, SEP_0, &rig.state, &rig.panes),
        None
    );
    rig.drag((300.0, SEP_0), (200.0, SEP_0));
    assert!(rig.panes.is_empty());
}

// ---------------------------------------------------------------------------
// Preislinien ziehen
// ---------------------------------------------------------------------------

fn line(id: &str, price: f64, draggable: bool) -> PriceLine {
    PriceLine {
        id: id.to_string(),
        price,
        color: kestrel_loom::primitives::Color::rgb(255, 0, 0),
        style: PriceLineStyle::Solid,
        width: 1.0,
        label: None,
        axis_label: true,
        draggable,
    }
}

impl Rig {
    fn line_y(&self, id: &str) -> f64 {
        let price = self
            .state
            .price_lines
            .iter()
            .find(|l| l.id == id)
            .unwrap()
            .price;
        self.state.viewport.price_to_y(price)
    }

    fn price_of(&self, id: &str) -> f64 {
        self.state
            .price_lines
            .iter()
            .find(|l| l.id == id)
            .unwrap()
            .price
    }
}

#[test]
fn dragging_a_draggable_price_line_moves_it_and_reports_move_and_end() {
    let mut rig = Rig::new();
    rig.state
        .set_price_lines(vec![line("stop", 99.0, true)])
        .unwrap();
    let y = rig.line_y("stop");
    let bars = rig.state.viewport.bars();

    rig.drag((300.0, y), (300.0, y - 60.0));

    assert!(
        rig.price_of("stop") > 99.0,
        "nach oben gezogen, also teurer"
    );
    assert_eq!(
        rig.state.viewport.bars(),
        bars,
        "der Chart wird nicht verschoben"
    );
    let events = rig.state.take_price_line_events();
    assert_eq!(events.first().map(|e| e.phase), Some(PriceLinePhase::Move));
    let last = events.last().unwrap();
    assert_eq!(last.phase, PriceLinePhase::End);
    assert_eq!(last.id, "stop");
    assert_eq!(last.price, rig.price_of("stop"));
    assert!(
        rig.state.take_price_line_events().is_empty(),
        "abgeholt ist abgeholt"
    );
}

#[test]
fn the_line_keeps_its_distance_to_the_grab_point() {
    let mut rig = Rig::new();
    rig.state
        .set_price_lines(vec![line("stop", 99.0, true)])
        .unwrap();
    let y = rig.line_y("stop");
    rig.drag((300.0, y + 4.0), (300.0, y + 54.0));
    assert!((rig.line_y("stop") - (y + 50.0)).abs() < 1.0);
}

#[test]
fn a_line_that_is_not_draggable_leaves_the_click_to_the_chart() {
    let mut rig = Rig::new();
    rig.state
        .set_price_lines(vec![line("target", 99.0, false)])
        .unwrap();
    let y = rig.line_y("target");
    let before = rig.state.viewport.bars();

    rig.drag((300.0, y), (200.0, y));

    assert_eq!(rig.price_of("target"), 99.0);
    assert_ne!(rig.state.viewport.bars(), before, "der Chart wurde gepant");
    assert!(rig.state.take_price_line_events().is_empty());
}

#[test]
fn a_click_without_movement_reports_nothing() {
    let mut rig = Rig::new();
    rig.state
        .set_price_lines(vec![line("stop", 99.0, true)])
        .unwrap();
    let y = rig.line_y("stop");
    rig.click(300.0, y);
    assert!(rig.state.take_price_line_events().is_empty());
    assert_eq!(rig.price_of("stop"), 99.0);
}

#[test]
fn the_cursor_is_ns_resize_over_a_draggable_line_only() {
    let mut rig = Rig::new();
    rig.state
        .set_price_lines(vec![line("stop", 99.0, true), line("target", 103.0, false)])
        .unwrap();
    let (stop, target) = (rig.line_y("stop"), rig.line_y("target"));
    let cursor = |rig: &Rig, y: f64| rig.handler.cursor_at(300.0, y, &rig.state, &rig.panes);
    assert_eq!(cursor(&rig, stop + 3.0), Some("ns-resize"));
    assert_eq!(cursor(&rig, target), None);
    assert_eq!(cursor(&rig, stop + 30.0), None);
    // Auf der Preisachse gilt die Achse, nicht die Linie.
    assert_eq!(
        rig.handler.cursor_at(780.0, stop, &rig.state, &rig.panes),
        Some("ns-resize")
    );
}

#[test]
fn a_line_wins_over_a_drawing_under_it_but_an_armed_tool_wins_over_the_line() {
    let mut rig = Rig::new();
    rig.state
        .set_price_lines(vec![line("stop", 99.0, true)])
        .unwrap();
    let y = rig.line_y("stop");

    rig.state.arm_tool(Some(ToolKind::HLine));
    rig.click(300.0, y);
    assert_eq!(rig.tool_count(), 1, "das bereitliegende Werkzeug setzt");
    assert!(!rig.state.price_line_dragging());

    // Danach liegt eine Zeichnung auf derselben Höhe: die Linie wird trotzdem gegriffen.
    rig.mv(300.0, y);
    rig.down(300.0, y);
    assert!(rig.state.price_line_dragging());
    rig.up(300.0, y);
}

#[test]
fn the_magnet_snaps_a_dragged_line_to_an_ohlc_level() {
    let mut rig = Rig::new();
    rig.state.magnet_mode = MagnetMode::Strong;
    rig.state
        .set_price_lines(vec![line("entry", 99.0, true)])
        .unwrap();
    let y = rig.line_y("entry");
    let close_y = rig.state.viewport.price_to_y(102.0);
    // Ein paar Pixel neben dem Schlusskurs loslassen.
    rig.drag((300.0, y), (300.0, close_y + 6.0));
    assert_eq!(rig.price_of("entry"), 102.0);
}

#[test]
fn leaving_the_chart_ends_the_drag() {
    let mut rig = Rig::new();
    rig.state
        .set_price_lines(vec![line("stop", 99.0, true)])
        .unwrap();
    let y = rig.line_y("stop");
    rig.mv(300.0, y);
    rig.down(300.0, y);
    rig.mv(300.0, y - 30.0);
    rig.send(MouseEvent::Leave);
    assert!(!rig.state.price_line_dragging());
    let events = rig.state.take_price_line_events();
    assert_eq!(events.last().map(|e| e.phase), Some(PriceLinePhase::End));
}
