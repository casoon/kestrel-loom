//! Event System - Handle mouse/touch interactions (pan, zoom, click)

use super::chart_renderer::scrollbar_geometry;
use super::chart_renderer::{axis_zone_at, strip_reserve_px, AxisZone, IndicatorPane};
use super::chart_state::{ChartState, InteractionState};
use super::pane_resize::{reset_pane_heights, separator_at, PaneDrag};
use super::scrollbar::ScrollbarHit;
use super::wheel::{zoom_factor, WheelGesture, WheelInput, WheelInterpreter};

/// Wem das Rad über dem Plot gehört.
///
/// Auf den Achsen verbraucht der Chart das Rad immer; der Modus betrifft nur
/// die Zeichenfläche.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WheelMode {
    /// Der Chart verbraucht jedes Rad-Ereignis: senkrechtes Wischen und Pinch
    /// zoomen die Zeit, waagrechtes Wischen verschiebt.
    #[default]
    Chart,
    /// Für Seiten, die scrollen: über dem Plot gehört dem Chart nur Zoom
    /// (⌘/Strg oder Pinch) und waagrechtes Wischen, senkrechtes Wischen
    /// scrollt die Seite.
    Page,
}

/// Mouse button enumeration
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Middle,
    Right,
}

/// Mouse event types
#[derive(Debug, Clone)]
pub enum MouseEvent {
    Down { x: f64, y: f64, button: MouseButton },
    Up { x: f64, y: f64, button: MouseButton },
    Move { x: f64, y: f64 },
    Wheel(WheelInput),
    Leave,
    DoubleClick { x: f64, y: f64 },
}

/// Touch event types (for mobile)
///
/// Trägt seinen Zeitstempel selbst (`event.timeStamp` des Browsers) — die
/// Trägheit nach dem Loslassen braucht eine Geschwindigkeit, und die Uhr wird
/// nach A4 hereingereicht, nicht im Kern geholt.
#[derive(Debug, Clone)]
pub enum TouchEvent {
    Start {
        x: f64,
        y: f64,
        timestamp_ms: f64,
    },
    Move {
        x: f64,
        y: f64,
        timestamp_ms: f64,
    },
    End {
        x: f64,
        y: f64,
        timestamp_ms: f64,
    },
    /// Zwei-Finger-Pinch. `scale` ist das Verhältnis der Fingerdistanz zur
    /// vorigen — `> 1` heißt auseinanderziehen, also hineinzoomen.
    Pinch {
        center_x: f64,
        center_y: f64,
        scale: f64,
        timestamp_ms: f64,
    },
    Cancel,
}

/// Keyboard event types
#[derive(Debug, Clone)]
pub enum KeyboardEvent {
    KeyDown { key: String },
    KeyUp { key: String },
}

/// Wie lange im Seitenmodus ein Ereignis noch zur begonnenen Geste gehört.
const WHEEL_LATCH_MS: f64 = 200.0;

/// Nachlauf einer Touch-Wischgeste: Geschwindigkeit in Pixel je Millisekunde.
///
/// Ein Finger auf dem Touchscreen hat keinen System-Nachlauf. Auf dem Rad gibt es
/// keinen eigenen: macOS liefert das Ausrollen als weitere Rad-Ereignisse selbst.
#[derive(Debug, Clone, Copy)]
struct Momentum {
    vx: f64,
    vy: f64,
    /// Zeitstempel des letzten Fortschritts.
    last_ts: f64,
}

/// Ab dieser Geschwindigkeit (px/ms) beginnt ein Nachlauf. Darunter war es ein
/// langsames Schieben, kein Wurf.
const MOMENTUM_MIN_SPEED: f64 = 0.03;
/// Zeitkonstante des Abklingens — nach dieser Zeitspanne ist die Geschwindigkeit
/// auf 1/e gefallen.
const MOMENTUM_DECAY_MS: f64 = 220.0;
/// Ein einzelner Frame rechnet höchstens so weit — sonst springt der Chart,
/// wenn der Tab im Hintergrund war und `tick` lange nicht lief.
const MOMENTUM_MAX_FRAME_MS: f64 = 64.0;

/// Event handler for chart interactions
pub struct EventHandler {
    /// Track if we're currently dragging
    is_dragging: bool,
    /// Last mouse position during drag
    last_drag_x: f64,
    last_drag_y: f64,
    /// Track double-click timing
    last_click_time: f64,
    double_click_threshold: f64, // milliseconds
    /// Deutet Rad-/Trackpad-Ereignisse und hält die laufende Geste fest
    wheel: WheelInterpreter,
    /// Laufender Nachlauf nach dem Loslassen.
    momentum: Option<Momentum>,
    /// Bruchteile von Pixeln, die ein Verschieben noch schuldet. Trackpads und
    /// Nachlauf melden Bruchteile; ohne Übertrag gingen sie bei jedem Ereignis
    /// verloren und die Bewegung würde stufig.
    pan_rest_x: f64,
    pan_rest_y: f64,
    /// Letzter Zeitstempel eines Ein-Finger-Zugs (Touch).
    last_touch_ts: f64,
    touch_vx: f64,
    touch_vy: f64,
    /// Laufendes Ziehen einer Trennlinie zwischen zwei Panes.
    pane_drag: Option<PaneDrag>,
    /// Der Klick hat ein Werkzeug gesetzt oder gegriffen: den Doppelklick, der
    /// ihm folgt, nicht als „Ansicht zurücksetzen“ deuten.
    swallow_double_click: bool,
    /// Wem das Rad über dem Plot gehört.
    wheel_mode: WheelMode,
    /// Im Modus [`WheelMode::Page`]: bis dahin gehört ein Ereignis noch zur
    /// begonnenen Geste, auch wenn es schräg ist — sonst fiele ein leicht
    /// schräger Wisch mittendrin an die Seite.
    page_gesture_until: f64,
}

impl EventHandler {
    pub fn new() -> Self {
        Self {
            is_dragging: false,
            last_drag_x: 0.0,
            last_drag_y: 0.0,
            last_click_time: 0.0,
            double_click_threshold: 300.0,
            wheel: WheelInterpreter::new(),
            momentum: None,
            pan_rest_x: 0.0,
            pan_rest_y: 0.0,
            last_touch_ts: 0.0,
            touch_vx: 0.0,
            touch_vy: 0.0,
            pane_drag: None,
            swallow_double_click: false,
            wheel_mode: WheelMode::default(),
            page_gesture_until: 0.0,
        }
    }

    /// Trägheit fortschreiben.
    ///
    /// Muss je Frame mit einem hereingereichten Zeitstempel aufgerufen werden
    /// (`performance.now()`). Gibt `true`, solange sich der Ausschnitt noch
    /// bewegt — die Zeichenschleife zeichnet dann weiter. Ohne Aufruf gibt es
    /// keinen Nachlauf, statt dass der Kern selbst eine Uhr befragt (A4).
    pub fn tick(&mut self, now_ms: f64, state: &mut ChartState) -> bool {
        let Some(momentum) = self.momentum.as_mut() else {
            return false;
        };

        let dt = now_ms - momentum.last_ts;
        if !(0.0..=MOMENTUM_MAX_FRAME_MS).contains(&dt) || dt <= 0.0 {
            return false;
        }
        momentum.last_ts = now_ms;

        let dx = momentum.vx * dt;
        let dy = momentum.vy * dt;
        let decay = (-dt / MOMENTUM_DECAY_MS).exp();
        momentum.vx *= decay;
        momentum.vy *= decay;

        if momentum.vx.hypot(momentum.vy) < MOMENTUM_MIN_SPEED {
            self.momentum = None;
        }

        if !self.pan_by(dx, dy, state) {
            return self.momentum.is_some();
        }
        true
    }

    /// Verschiebt um Bruchteile von Pixeln; was unter einem Pixel bleibt, wird
    /// beim nächsten Aufruf mitgerechnet. Gibt `true`, wenn sich etwas bewegt hat.
    fn pan_by(&mut self, dx: f64, dy: f64, state: &mut ChartState) -> bool {
        self.pan_rest_x += dx;
        self.pan_rest_y += dy;
        let (whole_x, whole_y) = (self.pan_rest_x.trunc(), self.pan_rest_y.trunc());
        self.pan_rest_x -= whole_x;
        self.pan_rest_y -= whole_y;
        if whole_x == 0.0 && whole_y == 0.0 {
            return false;
        }
        state.pan(whole_x as i32, whole_y as i32);
        true
    }

    fn stop_momentum(&mut self) {
        self.momentum = None;
        self.touch_vx = 0.0;
        self.touch_vy = 0.0;
    }

    /// Wem das Rad über dem Plot gehört.
    pub fn wheel_mode(&self) -> WheelMode {
        self.wheel_mode
    }

    /// Stellt ein, wem das Rad über dem Plot gehört.
    pub fn set_wheel_mode(&mut self, mode: WheelMode) {
        self.wheel_mode = mode;
        self.page_gesture_until = 0.0;
    }

    /// Handle mouse event and update chart state
    pub fn handle_mouse_event(&mut self, event: MouseEvent, state: &mut ChartState) {
        self.handle_mouse_event_with_panes(event, state, &mut []);
    }

    /// Wie [`Self::handle_mouse_event`], mit den Indikator-Panes des Charts: ihre
    /// Trennlinien lassen sich ziehen (Höhe) und per Doppelklick zurücksetzen.
    pub fn handle_mouse_event_with_panes(
        &mut self,
        event: MouseEvent,
        state: &mut ChartState,
        panes: &mut [IndicatorPane],
    ) {
        match event {
            MouseEvent::Down { x, y, button } => {
                self.handle_mouse_down(x, y, button, state, panes);
            }
            MouseEvent::Up { x, y, button } => {
                self.handle_mouse_up(x, y, button, state);
            }
            MouseEvent::Move { x, y } => {
                self.handle_mouse_move(x, y, state, panes);
            }
            MouseEvent::Wheel(input) => {
                self.handle_wheel(input, state, panes);
            }
            MouseEvent::Leave => {
                self.handle_mouse_leave(state);
            }
            MouseEvent::DoubleClick { x, y } => {
                self.handle_double_click(x, y, state, panes);
            }
        }
    }

    /// Die Trennlinie unter `y`, solange die Panes überhaupt gezeichnet werden.
    fn separator_under(state: &ChartState, panes: &[IndicatorPane], y: f64) -> Option<usize> {
        if state.candles().len() < 3 {
            return None;
        }
        separator_at(panes, f64::from(state.viewport.dimensions.height), y)
    }

    /// Die Achse unter `(x, y)`.
    fn axis_under(state: &ChartState, panes: &[IndicatorPane], x: f64, y: f64) -> Option<AxisZone> {
        let dims = &state.viewport.dimensions;
        axis_zone_at(
            f64::from(dims.width),
            f64::from(dims.height),
            panes,
            strip_reserve_px(state, panes),
            x,
            y,
        )
    }

    /// Cursor-Form an dieser Stelle: Größenänderung über einer Trennlinie, Greifhand
    /// an Zeitleiste und Ankern, Fadenkreuz bei bereitliegendem Werkzeug. `None`
    /// heißt: Standard.
    pub fn cursor_at(
        &self,
        x: f64,
        y: f64,
        state: &ChartState,
        panes: &[IndicatorPane],
    ) -> Option<&'static str> {
        if self.pane_drag.is_some() {
            return Some("row-resize");
        }
        if let Some(cursor) = state.scrollbar_cursor(x, y) {
            return Some(cursor);
        }
        if Self::separator_under(state, panes, y).is_some() {
            return Some("row-resize");
        }
        // Über den Achsen ändert Ziehen die Skala — auch während des Ziehens, wenn
        // der Zeiger die Achse verlässt.
        match state.interaction {
            InteractionState::ScalingPrice { .. } => return Some("ns-resize"),
            InteractionState::ScalingTime { .. } => return Some("ew-resize"),
            _ => {}
        }
        match Self::axis_under(state, panes, x, y) {
            Some(AxisZone::Price) => return Some("ns-resize"),
            Some(AxisZone::Time) => return Some("ew-resize"),
            None => {}
        }
        state
            .price_line_cursor(x, y)
            .or_else(|| state.tool_cursor(x, y))
    }

    fn handle_mouse_down(
        &mut self,
        x: f64,
        y: f64,
        button: MouseButton,
        state: &mut ChartState,
        panes: &mut [IndicatorPane],
    ) {
        if button != MouseButton::Left {
            return;
        }

        self.stop_momentum();
        self.swallow_double_click = false;

        // Die Zeitleiste hat Vorrang: sie liegt über dem Chart, und ein Klick
        // dort darf nicht als Pan des Kursbilds ankommen.
        if state.options.show_scrollbar && self.grab_scrollbar(x, y, state) {
            return;
        }

        // Die Trennlinie zwischen Panes: ziehen ändert die Höhen.
        if let Some(separator) = Self::separator_under(state, panes, y) {
            self.pane_drag = Some(PaneDrag::begin(panes, separator, y));
            return;
        }

        // Die Achsen: Ziehen skaliert Preis (Höhe) oder Zeit (Breite).
        match Self::axis_under(state, panes, x, y) {
            Some(AxisZone::Price) => {
                state.interaction = InteractionState::ScalingPrice {
                    start_y: state.viewport.start_price_scale(y),
                    initial_price_range: state.viewport.price,
                };
                return;
            }
            Some(AxisZone::Time) => {
                state.interaction = InteractionState::ScalingTime {
                    start_x: x,
                    initial_bars: state.viewport.bars(),
                };
                return;
            }
            None => {}
        }

        // Eine ziehbare Preislinie liegt vor den Werkzeugen — nur wenn keins bereitliegt.
        if state.price_line_press(x, y) {
            self.swallow_double_click = true;
            return;
        }

        // Ein bereitliegendes Werkzeug setzt, sonst greift ein Anker oder eine
        // Zeichnung — in beiden Fällen verschiebt der Klick nicht den Chart.
        if state.tool_press(x, y) {
            self.swallow_double_click = true;
            return;
        }

        self.is_dragging = true;
        self.last_drag_x = x;
        self.last_drag_y = y;
        state.start_pan(x, y);
    }

    /// Prüft, ob der Klick die Zeitleiste trifft, und beginnt die passende
    /// Interaktion. Gibt `true`, wenn der Klick verbraucht ist.
    fn grab_scrollbar(&mut self, x: f64, y: f64, state: &mut ChartState) -> bool {
        let vp = &state.viewport;
        if vp.bar_count() == 0 {
            return false;
        }

        let geometry = scrollbar_geometry(vp.dimensions.width as f64, vp.dimensions.height as f64);
        let bars = vp.bars();
        let count = vp.bar_count();
        let Some(hit) = geometry.hit(bars, count, x, y) else {
            return false;
        };

        match hit {
            ScrollbarHit::Body => {
                let grab_offset_bars = geometry.bar_at(x, bars, count) - bars.first;
                state.interaction = InteractionState::DraggingScrollbar { grab_offset_bars };
            }
            ScrollbarHit::Start => {
                state.interaction = InteractionState::ResizingScrollbar { start_edge: true };
            }
            ScrollbarHit::End => {
                state.interaction = InteractionState::ResizingScrollbar { start_edge: false };
            }
            // Blättern um eine Bildbreite — ein einzelner Sprung, kein Ziehen.
            ScrollbarHit::TrackBefore => {
                let span = bars.span();
                state.set_bars(bars.first - span, bars.last - span);
            }
            ScrollbarHit::TrackAfter => {
                let span = bars.span();
                state.set_bars(bars.first + span, bars.last + span);
            }
        }
        true
    }

    /// Führt ein laufendes Ziehen an der Zeitleiste fort.
    fn drag_scrollbar(&mut self, x: f64, state: &mut ChartState) -> bool {
        let vp = &state.viewport;
        let geometry = scrollbar_geometry(vp.dimensions.width as f64, vp.dimensions.height as f64);
        let bars = vp.bars();
        let count = vp.bar_count();
        let position = geometry.bar_at(x, bars, count);

        match state.interaction {
            InteractionState::DraggingScrollbar { grab_offset_bars } => {
                let first = position - grab_offset_bars;
                state.set_bars(first, first + bars.span());
                true
            }
            InteractionState::ResizingScrollbar { start_edge } => {
                if start_edge {
                    state.set_bars(position, bars.last);
                } else {
                    state.set_bars(bars.first, position);
                }
                true
            }
            _ => false,
        }
    }

    /// Führt ein laufendes Ziehen an einer Achse fort. Gibt `true`, wenn eines läuft.
    fn drag_axis(&mut self, x: f64, y: f64, state: &mut ChartState) -> bool {
        match state.interaction {
            InteractionState::ScalingPrice {
                start_y,
                initial_price_range,
            } => {
                state
                    .viewport
                    .apply_price_scale(start_y, y, &initial_price_range);
                // Von Hand skaliert: die Auto-Skalierung zöge es sonst zurück.
                state.viewport.price_locked = true;
                state.mark_dirty();
                true
            }
            InteractionState::ScalingTime {
                start_x,
                initial_bars,
            } => {
                state
                    .viewport
                    .apply_time_scale_right_edge(start_x, x, &initial_bars);
                state.mark_dirty();
                true
            }
            _ => false,
        }
    }

    fn handle_mouse_up(&mut self, _x: f64, _y: f64, button: MouseButton, state: &mut ChartState) {
        if button == MouseButton::Left {
            self.is_dragging = false;
            self.pane_drag = None;
            state.price_line_release();
            state.tool_release();
            state.end_interaction();
        }
    }

    fn handle_mouse_move(
        &mut self,
        x: f64,
        y: f64,
        state: &mut ChartState,
        panes: &mut [IndicatorPane],
    ) {
        if let Some(drag) = &self.pane_drag {
            drag.apply(panes, f64::from(state.viewport.dimensions.height), y);
            state.mark_dirty();
            return;
        }

        if self.drag_axis(x, y, state) {
            state.update_crosshair(x, y);
            return;
        }

        if state.is_scrolling() {
            self.drag_scrollbar(x, state);
            // Der Zeiger steuert weiter den Griff — das Fadenkreuz folgt ihm
            // trotzdem, sonst verschwindet die Ablesung während des Ziehens.
            state.update_crosshair(x, y);
            return;
        }

        if state.price_line_move(x, y) {
            state.update_crosshair(x, y);
            return;
        }

        if self.is_dragging {
            // Calculate delta from last position
            let delta_x = x - self.last_drag_x;
            let delta_y = y - self.last_drag_y;

            // Pan the chart
            self.pan_by(delta_x, delta_y, state);

            // Update last position
            self.last_drag_x = x;
            self.last_drag_y = y;
        } else {
            // Eine gezogene Zeichnung, die Vorschau und der Anker unter dem Zeiger
            // laufen im Werkzeug-System; das Fadenkreuz folgt dem Zeiger immer.
            state.tool_move(x, y);
            state.update_crosshair(x, y);
        }
    }

    /// Rad-Ereignis. Antwort: hat der Chart es verbraucht? Nur dann darf die
    /// Einbindung `preventDefault` rufen — sonst scrollt die Seite weiter.
    pub fn handle_wheel(
        &mut self,
        input: WheelInput,
        state: &mut ChartState,
        panes: &[IndicatorPane],
    ) -> bool {
        let zone = Self::axis_under(state, panes, input.x, input.y);

        // Seitenmodus: über dem Plot nur Zoom und waagrechtes Wischen. Der Rest
        // — senkrechtes Wischen, das Rad ohne Taste — bleibt der Seite.
        let page_plot = zone.is_none() && self.wheel_mode == WheelMode::Page;
        if page_plot {
            let horizontal = input.delta_x.abs() > input.delta_y.abs() * 2.0;
            let in_gesture = input.timestamp_ms < self.page_gesture_until;
            if !(input.ctrl_key || horizontal || in_gesture) {
                return false;
            }
            self.page_gesture_until = input.timestamp_ms + WHEEL_LATCH_MS;
        }

        let Some(gesture) = self.wheel.interpret(input) else {
            return true;
        };
        self.stop_momentum();

        match (zone, gesture) {
            (Some(AxisZone::Price), WheelGesture::Zoom { factor, .. }) => state.scale_price(factor),
            (Some(AxisZone::Price), WheelGesture::Pan { delta_y, .. }) => {
                if delta_y != 0.0 {
                    state.scale_price(zoom_factor(delta_y));
                }
            }
            (Some(AxisZone::Time), WheelGesture::Zoom { factor, .. }) => {
                state.zoom_time_right_edge(factor);
            }
            (Some(AxisZone::Time), WheelGesture::Pan { delta_x, delta_y }) => {
                let delta = if delta_x.abs() > delta_y.abs() {
                    delta_x
                } else {
                    delta_y
                };
                if delta != 0.0 {
                    state.zoom_time_right_edge(zoom_factor(delta));
                }
            }
            (None, WheelGesture::Zoom { factor, center_x }) => {
                state.zoom(factor, Some(center_x.max(0.0) as u32));
            }
            (None, WheelGesture::Pan { delta_x, delta_y }) => {
                // Rad-Deltas zeigen in die Gegenrichtung des Ziehens. Einen eigenen
                // Nachlauf gibt es nicht: macOS liefert das Ausrollen als weitere
                // Rad-Ereignisse selbst.
                self.pan_by(-delta_x, 0.0, state);
                // Senkrechtes Wischen zoomt die Zeit um den Zeiger, wie Pinch —
                // der Preisbereich bleibt unberührt (und entsperrt). Preis
                // skaliert man an der Preisachse.
                if delta_y != 0.0 && !page_plot {
                    state.zoom(zoom_factor(delta_y), Some(input.x.max(0.0) as u32));
                }
            }
        }
        true
    }

    fn handle_mouse_leave(&mut self, state: &mut ChartState) {
        self.is_dragging = false;
        self.pane_drag = None;
        state.price_line_release();
        state.tool_pointer_left();
        state.hide_crosshair();
        state.end_interaction();
    }

    fn handle_double_click(
        &mut self,
        x: f64,
        y: f64,
        state: &mut ChartState,
        panes: &mut [IndicatorPane],
    ) {
        // Der Doppelklick zweier Klicks, die ein Werkzeug gesetzt haben, gehört
        // dem Werkzeug; bei bereitliegendem Werkzeug gibt es nichts zurückzusetzen.
        if std::mem::take(&mut self.swallow_double_click) || state.tool_input.armed.is_some() {
            return;
        }
        // Auf einer Trennlinie: Höhen der Panes zurück auf den Standard.
        if Self::separator_under(state, panes, y).is_some() {
            reset_pane_heights(panes);
            state.mark_dirty();
            return;
        }
        // Auf der Preisachse: Auto-Skalierung wieder ein.
        if Self::axis_under(state, panes, x, y) == Some(AxisZone::Price) {
            state.reset_price_scale();
            return;
        }
        // Reset view to fit all data — inklusive Preissperre, die ein
        // vertikales Verschieben gesetzt haben kann.
        state.reset_view();
    }

    /// Handle touch event (for mobile support)
    pub fn handle_touch_event(&mut self, event: TouchEvent, state: &mut ChartState) {
        self.handle_touch_event_with_panes(event, state, &[]);
    }

    /// Wie [`Self::handle_touch_event`], mit den Panes für die Achsenzonen: ein Pinch
    /// über der Preisachse skaliert den Preis, über der Zeitachse die Zeit am rechten
    /// Rand, sonst zoomt er die Zeit um die Fingermitte.
    pub fn handle_touch_event_with_panes(
        &mut self,
        event: TouchEvent,
        state: &mut ChartState,
        panes: &[IndicatorPane],
    ) {
        match event {
            TouchEvent::Start { x, y, timestamp_ms } => {
                self.stop_momentum();
                // Ein bereitliegendes Werkzeug setzt mit dem Antippen.
                if state.tool_input.armed.is_some() {
                    state.tool_move(x, y);
                    state.tool_press(x, y);
                    return;
                }
                if state.price_line_press(x, y) {
                    return;
                }
                self.is_dragging = true;
                self.last_drag_x = x;
                self.last_drag_y = y;
                self.last_touch_ts = timestamp_ms;
                state.start_pan(x, y);
            }
            TouchEvent::Move { x, y, timestamp_ms } => {
                if state.price_line_move(x, y) {
                    return;
                }
                if self.is_dragging {
                    let delta_x = x - self.last_drag_x;
                    let delta_y = y - self.last_drag_y;

                    let dt = timestamp_ms - self.last_touch_ts;
                    if dt > 0.0 {
                        self.touch_vx = delta_x / dt;
                        self.touch_vy = delta_y / dt;
                    }

                    self.pan_by(delta_x, delta_y, state);

                    self.last_drag_x = x;
                    self.last_drag_y = y;
                    self.last_touch_ts = timestamp_ms;
                }
            }
            TouchEvent::End {
                x: _,
                y: _,
                timestamp_ms,
            } => {
                self.is_dragging = false;
                state.price_line_release();
                state.end_interaction();
                if self.touch_vx.hypot(self.touch_vy) >= MOMENTUM_MIN_SPEED {
                    self.momentum = Some(Momentum {
                        vx: self.touch_vx,
                        vy: self.touch_vy,
                        last_ts: timestamp_ms,
                    });
                }
            }
            TouchEvent::Pinch {
                center_x,
                center_y,
                scale,
                ..
            } => {
                if scale.is_finite() && scale > 0.0 {
                    self.stop_momentum();
                    // Finger auseinanderziehen (scale > 1) zoomt hinein.
                    match Self::axis_under(state, panes, center_x, center_y) {
                        Some(AxisZone::Price) => state.scale_price(1.0 / scale),
                        Some(AxisZone::Time) => state.zoom_time_right_edge(1.0 / scale),
                        None => state.zoom(1.0 / scale, Some(center_x.max(0.0) as u32)),
                    }
                }
            }
            TouchEvent::Cancel => {
                self.is_dragging = false;
                state.price_line_release();
                state.end_interaction();
            }
        }
    }

    /// Handle keyboard event
    pub fn handle_keyboard_event(&mut self, event: KeyboardEvent, state: &mut ChartState) {
        match event {
            KeyboardEvent::KeyDown { key } => match key.as_str() {
                "ArrowLeft" => state.pan(50, 0),
                "ArrowRight" => state.pan(-50, 0),
                "ArrowUp" => state.pan(0, 50),
                "ArrowDown" => state.pan(0, -50),
                "+" | "=" => state.zoom(0.9, None),
                "-" | "_" => state.zoom(1.1, None),
                "Home" | "h" => state.reset_view(),
                "Escape" => {
                    state.cancel_tool_input();
                }
                "Delete" | "Backspace" => {
                    state.delete_selection();
                }
                _ => {}
            },
            KeyboardEvent::KeyUp { key: _ } => {
                // No action on key up for now
            }
        }
    }

    /// Check if we're detecting a double-click (based on timing)
    pub fn is_double_click(&mut self, current_time: f64) -> bool {
        let is_double = current_time - self.last_click_time < self.double_click_threshold;
        self.last_click_time = current_time;
        is_double
    }
}

impl Default for EventHandler {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::Timeframe;

    #[test]
    fn test_event_handler_creation() {
        let handler = EventHandler::new();
        assert!(!handler.is_dragging);
    }

    #[test]
    fn test_mouse_drag() {
        let mut handler = EventHandler::new();
        let mut state = ChartState::new(800, 600, Timeframe::M5);

        // Start drag
        handler.handle_mouse_event(
            MouseEvent::Down {
                x: 100.0,
                y: 100.0,
                button: MouseButton::Left,
            },
            &mut state,
        );
        assert!(handler.is_dragging);

        // Move during drag
        handler.handle_mouse_event(MouseEvent::Move { x: 150.0, y: 100.0 }, &mut state);

        // End drag
        handler.handle_mouse_event(
            MouseEvent::Up {
                x: 150.0,
                y: 100.0,
                button: MouseButton::Left,
            },
            &mut state,
        );
        assert!(!handler.is_dragging);
    }

    #[test]
    fn test_crosshair_update() {
        let mut handler = EventHandler::new();
        let mut state = ChartState::new(800, 600, Timeframe::M5);

        handler.handle_mouse_event(MouseEvent::Move { x: 400.0, y: 300.0 }, &mut state);

        assert!(state.crosshair.visible);
        assert_eq!(state.crosshair.x, 400.0);
        assert_eq!(state.crosshair.y, 300.0);
    }

    #[test]
    fn test_mouse_leave() {
        let mut handler = EventHandler::new();
        let mut state = ChartState::new(800, 600, Timeframe::M5);

        // First show crosshair
        handler.handle_mouse_event(MouseEvent::Move { x: 400.0, y: 300.0 }, &mut state);
        assert!(state.crosshair.visible);

        // Then leave
        handler.handle_mouse_event(MouseEvent::Leave, &mut state);
        assert!(!state.crosshair.visible);
    }

    fn wheel(delta_x: f64, delta_y: f64, ts: f64) -> MouseEvent {
        MouseEvent::Wheel(WheelInput {
            x: 400.0,
            y: 300.0,
            delta_x,
            delta_y,
            ctrl_key: false,
            delta_mode: 0,
            timestamp_ms: ts,
        })
    }

    fn fitted_state() -> ChartState {
        let mut state = ChartState::new(800, 600, Timeframe::H1);
        let candles: Vec<_> = (0..200)
            .map(|i| {
                let t = 1_600_000_000 + i * 3600;
                crate::core::Candle::new(
                    crate::core::Seconds::new(t),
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

    /// Der Befund: eine Magic Mouse schickt pro Wischer dutzende kleine
    /// Ereignisse. Vorher zoomte jedes davon um 10 % — nach einem Wischer war
    /// der Chart unbrauchbar. Jetzt verschiebt er.
    #[test]
    fn a_trackpad_swipe_pans_instead_of_zooming() {
        let mut handler = EventHandler::new();
        let mut state = fitted_state();

        let range_before = state.viewport.time_end() - state.viewport.time_start();
        let start_before = state.viewport.time_start();

        for step in 0..30 {
            handler.handle_mouse_event(wheel(6.0, 0.0, step as f64 * 16.0), &mut state);
        }

        let range_after = state.viewport.time_end() - state.viewport.time_start();
        assert_eq!(
            range_before, range_after,
            "ein Wischer darf den Zoom nicht anfassen"
        );
        assert!(
            state.viewport.time_start() > start_before,
            "nach rechts wischen muss den Ausschnitt nach vorn schieben"
        );
    }

    #[test]
    fn a_classic_wheel_notch_still_zooms() {
        let mut handler = EventHandler::new();
        let mut state = fitted_state();

        let before = state.viewport.time_end() - state.viewport.time_start();
        handler.handle_mouse_event(wheel(0.0, -100.0, 0.0), &mut state);
        let after = state.viewport.time_end() - state.viewport.time_start();

        assert!(after < before, "hochscrollen muss hineinzoomen");
    }

    /// Ein Wisch nach oben oder unten hat auf dem Trackpad nie die Absicht, den
    /// Preisbereich zu verschieben — und sperrte ihn dabei. Preis verschiebt man
    /// durch Ziehen oder an der Preisachse.
    #[test]
    fn a_vertical_swipe_leaves_the_price_range_alone() {
        let mut handler = EventHandler::new();
        let mut state = fitted_state();

        let price_before = state.viewport.price;
        handler.handle_mouse_event(wheel(0.0, 8.0, 0.0), &mut state);

        assert_eq!(state.viewport.price, price_before);
        assert!(!state.viewport.price_locked);
    }

    #[test]
    fn a_double_click_releases_the_price_lock() {
        let mut handler = EventHandler::new();
        let mut state = fitted_state();

        // Ziehen nach unten verschiebt auch den Preis und sperrt ihn.
        handler.handle_mouse_event(
            MouseEvent::Down {
                x: 100.0,
                y: 100.0,
                button: MouseButton::Left,
            },
            &mut state,
        );
        handler.handle_mouse_event(MouseEvent::Move { x: 100.0, y: 140.0 }, &mut state);
        assert!(state.viewport.price_locked);

        handler.handle_mouse_event(MouseEvent::DoubleClick { x: 1.0, y: 1.0 }, &mut state);
        assert!(!state.viewport.price_locked);
    }

    /// Trackpads melden Bruchteile von Pixeln. Wären sie abgeschnitten, bewegte
    /// sich ein langsamer Wisch gar nicht.
    #[test]
    fn sub_pixel_swipe_deltas_are_not_lost() {
        let mut handler = EventHandler::new();
        let mut state = fitted_state();
        let start_before = state.viewport.time_start();

        for step in 0..50 {
            handler.handle_mouse_event(wheel(0.4, 0.0, step as f64 * 16.0), &mut state);
        }

        assert!(
            state.viewport.time_start() > start_before,
            "20 px in Summe müssen ankommen"
        );
    }

    // --- Trägheit ---

    #[test]
    fn without_momentum_a_tick_does_nothing() {
        let mut handler = EventHandler::new();
        let mut state = fitted_state();
        assert!(!handler.tick(1_000.0, &mut state));
    }

    /// macOS liefert das Ausrollen eines Wischers selbst als weitere Rad-Ereignisse.
    /// Ein zweiter, eigener Nachlauf obendrauf ließ den Chart doppelt gleiten.
    #[test]
    fn a_wheel_swipe_has_no_glide_of_its_own() {
        let mut handler = EventHandler::new();
        let mut state = fitted_state();

        for step in 0..3 {
            handler.handle_mouse_event(wheel(8.0, 0.0, step as f64 * 16.0), &mut state);
        }
        let at_rest = state.viewport.bars();

        assert!(!handler.tick(300.0, &mut state));
        assert!(!handler.tick(316.0, &mut state));
        assert_eq!(state.viewport.bars(), at_rest);
    }

    /// Ein Finger auf dem Touchscreen hat keinen System-Nachlauf; den liefert der Kern.
    #[test]
    fn a_released_touch_swipe_glides_on_and_decays() {
        let mut handler = EventHandler::new();
        let mut state = fitted_state();

        handler.handle_touch_event(
            TouchEvent::Start {
                x: 400.0,
                y: 300.0,
                timestamp_ms: 0.0,
            },
            &mut state,
        );
        for step in 1..=3 {
            handler.handle_touch_event(
                TouchEvent::Move {
                    x: 400.0 - step as f64 * 20.0,
                    y: 300.0,
                    timestamp_ms: step as f64 * 16.0,
                },
                &mut state,
            );
        }
        handler.handle_touch_event(
            TouchEvent::End {
                x: 340.0,
                y: 300.0,
                timestamp_ms: 48.0,
            },
            &mut state,
        );
        let at_rest = state.viewport.bars();

        assert!(handler.tick(64.0, &mut state), "der Nachlauf zieht weiter");
        assert!(state.viewport.bars() != at_rest);

        let mut stopped = false;
        for step in 1..400 {
            if !handler.tick(64.0 + step as f64 * 16.0, &mut state) {
                stopped = true;
                break;
            }
        }
        assert!(stopped, "der Nachlauf muss abklingen");
    }

    #[test]
    fn a_pinch_does_not_start_a_momentum() {
        let mut handler = EventHandler::new();
        let mut state = fitted_state();
        handler.handle_mouse_event(wheel(8.0, 0.0, 0.0), &mut state);
        // Klassisches Rad statt Wischer: kein Nachlauf.
        handler.handle_mouse_event(wheel(0.0, -100.0, 10.0), &mut state);

        assert!(!handler.tick(1_000.0, &mut state));
    }

    #[test]
    fn a_pressed_mouse_stops_the_momentum() {
        let mut handler = EventHandler::new();
        let mut state = fitted_state();
        handler.handle_touch_event(
            TouchEvent::Start {
                x: 400.0,
                y: 300.0,
                timestamp_ms: 0.0,
            },
            &mut state,
        );
        for step in 1..=3 {
            handler.handle_touch_event(
                TouchEvent::Move {
                    x: 400.0 - step as f64 * 20.0,
                    y: 300.0,
                    timestamp_ms: step as f64 * 16.0,
                },
                &mut state,
            );
        }
        handler.handle_touch_event(
            TouchEvent::End {
                x: 340.0,
                y: 300.0,
                timestamp_ms: 48.0,
            },
            &mut state,
        );
        assert!(handler.tick(64.0, &mut state), "der Nachlauf läuft");

        handler.handle_mouse_event(
            MouseEvent::Down {
                x: 10.0,
                y: 10.0,
                button: MouseButton::Left,
            },
            &mut state,
        );
        assert!(
            !handler.tick(80.0, &mut state),
            "der Nachlauf ist abgebrochen"
        );
    }

    // --- Pinch ---

    #[test]
    fn two_fingers_spreading_zoom_in() {
        let mut handler = EventHandler::new();
        let mut state = fitted_state();
        let before = state.viewport.bars().span();

        handler.handle_touch_event(
            TouchEvent::Pinch {
                center_x: 400.0,
                center_y: 300.0,
                scale: 1.5,
                timestamp_ms: 0.0,
            },
            &mut state,
        );

        assert!(
            state.viewport.bars().span() < before,
            "auseinanderziehen muss hineinzoomen"
        );
    }

    #[test]
    fn a_released_touch_swipe_glides_on() {
        let mut handler = EventHandler::new();
        let mut state = fitted_state();

        handler.handle_touch_event(
            TouchEvent::Start {
                x: 400.0,
                y: 300.0,
                timestamp_ms: 0.0,
            },
            &mut state,
        );
        handler.handle_touch_event(
            TouchEvent::Move {
                x: 420.0,
                y: 300.0,
                timestamp_ms: 16.0,
            },
            &mut state,
        );
        handler.handle_touch_event(
            TouchEvent::Move {
                x: 440.0,
                y: 300.0,
                timestamp_ms: 32.0,
            },
            &mut state,
        );
        handler.handle_touch_event(
            TouchEvent::End {
                x: 440.0,
                y: 300.0,
                timestamp_ms: 32.0,
            },
            &mut state,
        );

        let at_rest = state.viewport.bars();
        handler.tick(48.0, &mut state);
        assert!(handler.tick(64.0, &mut state));
        assert!(state.viewport.bars() != at_rest);
    }

    // --- Zeitleiste ---

    fn scrollbar_y(state: &ChartState) -> f64 {
        let geometry = crate::core::chart_renderer::scrollbar_geometry(
            state.viewport.dimensions.width as f64,
            state.viewport.dimensions.height as f64,
        );
        geometry.y + geometry.height / 2.0
    }

    fn press(handler: &mut EventHandler, state: &mut ChartState, x: f64, y: f64) {
        handler.handle_mouse_event(
            MouseEvent::Down {
                x,
                y,
                button: MouseButton::Left,
            },
            state,
        );
    }

    #[test]
    fn dragging_the_scrollbar_thumb_moves_the_view() {
        let mut handler = EventHandler::new();
        let mut state = fitted_state();
        state.set_bars(20.0, 60.0);

        let y = scrollbar_y(&state);
        let geometry = crate::core::chart_renderer::scrollbar_geometry(800.0, 600.0);
        let thumb = geometry.thumb(state.viewport.bars(), state.viewport.bar_count());
        let grab = thumb.x + thumb.width / 2.0;

        press(&mut handler, &mut state, grab, y);
        handler.handle_mouse_event(MouseEvent::Move { x: grab + 100.0, y }, &mut state);

        let bars = state.viewport.bars();
        assert!(
            bars.first > 20.0,
            "der Ausschnitt muss nach rechts gewandert sein"
        );
        assert!(
            (bars.span() - 40.0).abs() < 1e-6,
            "Ziehen verschiebt, es zoomt nicht"
        );
    }

    #[test]
    fn dragging_a_thumb_edge_zooms() {
        let mut handler = EventHandler::new();
        let mut state = fitted_state();
        state.set_bars(20.0, 60.0);

        let y = scrollbar_y(&state);
        let geometry = crate::core::chart_renderer::scrollbar_geometry(800.0, 600.0);
        let thumb = geometry.thumb(state.viewport.bars(), state.viewport.bar_count());

        press(&mut handler, &mut state, thumb.x + thumb.width - 1.0, y);
        handler.handle_mouse_event(
            MouseEvent::Move {
                x: thumb.x + thumb.width + 60.0,
                y,
            },
            &mut state,
        );

        assert!(
            state.viewport.bars().span() > 40.0,
            "den rechten Rand nach außen ziehen zeigt mehr Bars"
        );
    }

    #[test]
    fn clicking_the_track_pages_by_one_screen() {
        let mut handler = EventHandler::new();
        let mut state = fitted_state();
        state.set_bars(60.0, 100.0);
        let before = state.viewport.bars();

        let y = scrollbar_y(&state);
        press(&mut handler, &mut state, 5.0, y);

        let after = state.viewport.bars();
        assert!((after.first - (before.first - before.span())).abs() < 1e-6);
        assert!((after.span() - before.span()).abs() < 1e-6);
    }

    /// Ein Klick auf die Leiste darf nicht als Pan des Kursbilds durchschlagen.
    #[test]
    fn a_click_on_the_scrollbar_does_not_pan_the_chart() {
        let mut handler = EventHandler::new();
        let mut state = fitted_state();
        state.set_bars(20.0, 60.0);

        let y = scrollbar_y(&state);
        let geometry = crate::core::chart_renderer::scrollbar_geometry(800.0, 600.0);
        let thumb = geometry.thumb(state.viewport.bars(), state.viewport.bar_count());

        press(&mut handler, &mut state, thumb.x + thumb.width / 2.0, y);

        assert!(
            !handler.is_dragging,
            "sonst würde der Chart zusätzlich mitgezogen"
        );
        assert!(state.is_scrolling());
    }

    #[test]
    fn a_click_on_the_chart_still_pans() {
        let mut handler = EventHandler::new();
        let mut state = fitted_state();

        press(&mut handler, &mut state, 400.0, 200.0);

        assert!(handler.is_dragging);
        assert!(!state.is_scrolling());
    }

    #[test]
    fn releasing_the_mouse_ends_the_scrollbar_drag() {
        let mut handler = EventHandler::new();
        let mut state = fitted_state();
        state.set_bars(20.0, 60.0);

        let y = scrollbar_y(&state);
        let geometry = crate::core::chart_renderer::scrollbar_geometry(800.0, 600.0);
        let thumb = geometry.thumb(state.viewport.bars(), state.viewport.bar_count());
        press(&mut handler, &mut state, thumb.x + thumb.width / 2.0, y);

        handler.handle_mouse_event(
            MouseEvent::Up {
                x: 400.0,
                y,
                button: MouseButton::Left,
            },
            &mut state,
        );

        assert!(!state.is_scrolling());
    }

    #[test]
    fn test_keyboard_navigation() {
        let mut handler = EventHandler::new();
        let mut state = ChartState::new(800, 600, Timeframe::M5);

        // Test arrow key panning
        handler.handle_keyboard_event(
            KeyboardEvent::KeyDown {
                key: "ArrowLeft".to_string(),
            },
            &mut state,
        );
        assert!(state.is_dirty());
    }

    // --- Achsen: Rad, Ziehen, Doppelklick, Cursor ---

    /// Plot: weit weg von beiden Achsen. Preisachse: x >= 736. Zeitachse: y >= 580.
    const PLOT: (f64, f64) = (400.0, 300.0);
    const PRICE_AXIS: (f64, f64) = (780.0, 300.0);
    const TIME_AXIS: (f64, f64) = (400.0, 590.0);

    fn swipe(at: (f64, f64), delta_x: f64, delta_y: f64, ts: f64) -> WheelInput {
        WheelInput {
            x: at.0,
            y: at.1,
            delta_x,
            delta_y,
            ctrl_key: false,
            delta_mode: 0,
            timestamp_ms: ts,
        }
    }

    fn pinch(at: (f64, f64), delta_y: f64, ts: f64) -> WheelInput {
        WheelInput {
            ctrl_key: true,
            ..swipe(at, 0.0, delta_y, ts)
        }
    }

    fn span(state: &ChartState) -> f64 {
        state.viewport.bars().span()
    }

    fn price_span(state: &ChartState) -> f64 {
        state.viewport.price.max - state.viewport.price.min
    }

    fn down(handler: &mut EventHandler, state: &mut ChartState, at: (f64, f64)) {
        handler.handle_mouse_event(
            MouseEvent::Down {
                x: at.0,
                y: at.1,
                button: MouseButton::Left,
            },
            state,
        );
    }

    fn up(handler: &mut EventHandler, state: &mut ChartState, at: (f64, f64)) {
        handler.handle_mouse_event(
            MouseEvent::Up {
                x: at.0,
                y: at.1,
                button: MouseButton::Left,
            },
            state,
        );
    }

    #[test]
    fn a_vertical_swipe_over_the_plot_zooms_time_and_spares_the_price() {
        let mut handler = EventHandler::new();
        let mut state = fitted_state();
        let (span_before, price_before) = (span(&state), state.viewport.price);

        // Nach oben wischen (negatives Delta) zoomt hinein, wie das Rad.
        for step in 0..10 {
            assert!(handler.handle_wheel(
                swipe(PLOT, 0.0, -8.0, f64::from(step) * 16.0),
                &mut state,
                &[]
            ));
        }
        assert!(span(&state) < span_before);
        assert_eq!(state.viewport.price, price_before);
        assert!(!state.viewport.price_locked);
    }

    #[test]
    fn the_plot_zoom_keeps_the_bar_under_the_pointer() {
        let mut handler = EventHandler::new();
        let mut state = fitted_state();
        let bar = state.viewport.x_to_bar(PLOT.0);
        handler.handle_wheel(swipe(PLOT, 0.0, -40.0, 0.0), &mut state, &[]);
        assert!((state.viewport.x_to_bar(PLOT.0) - bar).abs() < 1e-9);
    }

    #[test]
    fn a_swipe_over_the_price_axis_scales_the_price_and_locks_it() {
        let mut handler = EventHandler::new();
        let mut state = fitted_state();
        let (span_before, price_before) = (span(&state), price_span(&state));

        // Nach unten wischen streckt den Bereich: die Kerzen werden flacher.
        assert!(handler.handle_wheel(swipe(PRICE_AXIS, 0.0, 30.0, 0.0), &mut state, &[]));
        assert!(price_span(&state) > price_before);
        assert!(state.viewport.price_locked);
        assert_eq!(span(&state), span_before, "die Zeit bleibt");

        // Nach oben wischen zieht ihn wieder zusammen.
        let widened = price_span(&state);
        handler.handle_wheel(swipe(PRICE_AXIS, 0.0, -60.0, 400.0), &mut state, &[]);
        assert!(price_span(&state) < widened);
    }

    #[test]
    fn a_pinch_and_a_wheel_notch_over_the_price_axis_scale_the_price() {
        let mut handler = EventHandler::new();
        let mut state = fitted_state();
        let before = price_span(&state);
        assert!(handler.handle_wheel(pinch(PRICE_AXIS, -10.0, 0.0), &mut state, &[]));
        let after_pinch = price_span(&state);
        assert!(after_pinch < before);

        handler.handle_wheel(
            WheelInput::wheel(PRICE_AXIS.0, PRICE_AXIS.1, 100.0, 1000.0),
            &mut state,
            &[],
        );
        assert!(price_span(&state) > after_pinch);
    }

    #[test]
    fn a_horizontal_swipe_over_the_price_axis_is_consumed_but_changes_nothing() {
        let mut handler = EventHandler::new();
        let mut state = fitted_state();
        let (bars, price) = (state.viewport.bars(), state.viewport.price);
        assert!(handler.handle_wheel(swipe(PRICE_AXIS, 12.0, 0.0, 0.0), &mut state, &[]));
        assert_eq!(state.viewport.bars(), bars);
        assert_eq!(state.viewport.price, price);
        assert!(!state.viewport.price_locked);
    }

    #[test]
    fn a_swipe_over_the_time_axis_zooms_around_the_right_edge() {
        let mut handler = EventHandler::new();
        let mut state = fitted_state();
        let last = state.viewport.bars().last;
        let price = state.viewport.price;
        let before = span(&state);

        // Senkrecht und waagrecht skalieren beide die Breite.
        assert!(handler.handle_wheel(swipe(TIME_AXIS, 0.0, -30.0, 0.0), &mut state, &[]));
        let zoomed_in = span(&state);
        assert!(zoomed_in < before);
        assert!(handler.handle_wheel(swipe(TIME_AXIS, 40.0, 0.0, 500.0), &mut state, &[]));
        assert!(span(&state) > zoomed_in);
        assert_eq!(state.viewport.bars().last, last);
        assert_eq!(state.viewport.price, price);
    }

    #[test]
    fn page_mode_leaves_a_vertical_swipe_over_the_plot_to_the_page() {
        let mut handler = EventHandler::new();
        handler.set_wheel_mode(WheelMode::Page);
        let mut state = fitted_state();
        let bars = state.viewport.bars();

        assert!(!handler.handle_wheel(swipe(PLOT, 0.0, -8.0, 0.0), &mut state, &[]));
        assert!(!handler.handle_wheel(
            WheelInput::wheel(PLOT.0, PLOT.1, 100.0, 50.0),
            &mut state,
            &[]
        ));
        assert_eq!(state.viewport.bars(), bars);
    }

    #[test]
    fn page_mode_still_takes_pinch_and_horizontal_swipes_over_the_plot() {
        let mut handler = EventHandler::new();
        handler.set_wheel_mode(WheelMode::Page);
        let mut state = fitted_state();

        let before = span(&state);
        assert!(handler.handle_wheel(pinch(PLOT, -20.0, 0.0), &mut state, &[]));
        assert!(span(&state) < before);

        let start = state.viewport.bars().first;
        assert!(handler.handle_wheel(swipe(PLOT, 10.0, 1.0, 1000.0), &mut state, &[]));
        assert!(state.viewport.bars().first > start);

        // Eine begonnene Geste bleibt beim Chart, auch wenn sie schräg wird —
        // und zoomt dabei nicht, sie verschiebt nur.
        let spanned = span(&state);
        assert!(handler.handle_wheel(swipe(PLOT, 6.0, 5.0, 1016.0), &mut state, &[]));
        assert!((span(&state) - spanned).abs() < 1e-9);
    }

    #[test]
    fn page_mode_axes_consume_the_wheel() {
        let mut handler = EventHandler::new();
        handler.set_wheel_mode(WheelMode::Page);
        let mut state = fitted_state();
        let before = price_span(&state);

        assert!(handler.handle_wheel(swipe(PRICE_AXIS, 0.0, 20.0, 0.0), &mut state, &[]));
        assert!(price_span(&state) > before);
        let time_before = span(&state);
        assert!(handler.handle_wheel(swipe(TIME_AXIS, 0.0, 20.0, 400.0), &mut state, &[]));
        assert!(span(&state) > time_before);
    }

    #[test]
    fn dragging_the_price_axis_scales_the_price_and_locks_it() {
        let mut handler = EventHandler::new();
        let mut state = fitted_state();
        let (bars, before) = (state.viewport.bars(), price_span(&state));

        down(&mut handler, &mut state, PRICE_AXIS);
        assert!(matches!(
            state.interaction,
            InteractionState::ScalingPrice { .. }
        ));
        // Ohne Bewegung bleibt alles, wie es war (der Doppelklick beginnt so).
        assert!(!state.viewport.price_locked);

        handler.handle_mouse_event(
            MouseEvent::Move {
                x: PRICE_AXIS.0,
                y: PRICE_AXIS.1 + 80.0,
            },
            &mut state,
        );
        assert_ne!(price_span(&state), before);
        assert!(state.viewport.price_locked);
        assert_eq!(state.viewport.bars(), bars, "die Zeit bleibt");

        up(&mut handler, &mut state, PRICE_AXIS);
        assert_eq!(state.interaction, InteractionState::Idle);
    }

    #[test]
    fn dragging_the_time_axis_scales_the_width_at_the_right_edge() {
        let mut handler = EventHandler::new();
        let mut state = fitted_state();
        let (last, price, before) = (
            state.viewport.bars().last,
            state.viewport.price,
            span(&state),
        );

        down(&mut handler, &mut state, TIME_AXIS);
        assert!(matches!(
            state.interaction,
            InteractionState::ScalingTime { .. }
        ));
        handler.handle_mouse_event(
            MouseEvent::Move {
                x: TIME_AXIS.0 + 100.0,
                y: TIME_AXIS.1,
            },
            &mut state,
        );
        assert!(span(&state) < before, "nach rechts ziehen zoomt hinein");
        assert_eq!(state.viewport.bars().last, last);
        assert_eq!(state.viewport.price, price);

        up(&mut handler, &mut state, TIME_AXIS);
        assert_eq!(state.interaction, InteractionState::Idle);
        // Der Zug hat nichts verschoben: kein Pan, keine Preissperre.
        assert!(!state.viewport.price_locked);
    }

    #[test]
    fn a_double_click_on_the_price_axis_turns_auto_scale_back_on() {
        let mut handler = EventHandler::new();
        let mut state = fitted_state();
        let fitted = state.viewport.price;

        down(&mut handler, &mut state, PRICE_AXIS);
        handler.handle_mouse_event(
            MouseEvent::Move {
                x: PRICE_AXIS.0,
                y: PRICE_AXIS.1 - 90.0,
            },
            &mut state,
        );
        up(&mut handler, &mut state, PRICE_AXIS);
        assert!(state.viewport.price_locked);
        assert_ne!(state.viewport.price, fitted);

        let bars = state.viewport.bars();
        handler.handle_mouse_event(
            MouseEvent::DoubleClick {
                x: PRICE_AXIS.0,
                y: PRICE_AXIS.1,
            },
            &mut state,
        );
        assert!(!state.viewport.price_locked);
        assert_eq!(
            state.viewport.price, fitted,
            "auf den Ausschnitt eingepasst"
        );
        assert_eq!(state.viewport.bars(), bars, "die Zeit bleibt");
    }

    #[test]
    fn a_double_click_on_the_time_axis_fits_the_view() {
        let mut handler = EventHandler::new();
        let mut state = fitted_state();
        state.set_bars(10.0, 50.0);
        handler.handle_mouse_event(
            MouseEvent::DoubleClick {
                x: TIME_AXIS.0,
                y: TIME_AXIS.1,
            },
            &mut state,
        );
        assert!(span(&state) > 150.0);
    }

    #[test]
    fn the_cursor_names_the_axis_under_the_pointer() {
        let handler = EventHandler::new();
        let state = fitted_state();
        let cursor = |at: (f64, f64)| handler.cursor_at(at.0, at.1, &state, &[]);
        assert_eq!(cursor(PRICE_AXIS), Some("ns-resize"));
        assert_eq!(cursor(TIME_AXIS), Some("ew-resize"));
        assert_eq!(cursor(PLOT), None);
    }

    #[test]
    fn the_cursor_keeps_its_shape_while_an_axis_is_dragged() {
        let mut handler = EventHandler::new();
        let mut state = fitted_state();
        down(&mut handler, &mut state, PRICE_AXIS);
        assert_eq!(
            handler.cursor_at(PLOT.0, PLOT.1, &state, &[]),
            Some("ns-resize")
        );
    }

    #[test]
    fn a_click_on_an_axis_does_not_pan() {
        let mut handler = EventHandler::new();
        let mut state = fitted_state();
        let bars = state.viewport.bars();
        down(&mut handler, &mut state, PRICE_AXIS);
        assert!(!handler.is_dragging);
        up(&mut handler, &mut state, PRICE_AXIS);
        assert_eq!(state.viewport.bars(), bars);
    }

    #[test]
    fn a_pinch_over_the_axes_scales_them_and_elsewhere_zooms_time() {
        let mut handler = EventHandler::new();
        let mut state = fitted_state();
        let pinch_at = |at: (f64, f64), scale: f64| TouchEvent::Pinch {
            center_x: at.0,
            center_y: at.1,
            scale,
            timestamp_ms: 0.0,
        };

        let price = price_span(&state);
        handler.handle_touch_event(pinch_at(PRICE_AXIS, 2.0), &mut state);
        assert!((price_span(&state) - price / 2.0).abs() < 1e-9);
        assert!(state.viewport.price_locked);

        let (before, last) = (span(&state), state.viewport.bars().last);
        handler.handle_touch_event(pinch_at(TIME_AXIS, 2.0), &mut state);
        assert!((span(&state) - before / 2.0).abs() < 1e-9);
        assert_eq!(state.viewport.bars().last, last);

        let before = span(&state);
        let price = price_span(&state);
        handler.handle_touch_event(pinch_at(PLOT, 2.0), &mut state);
        assert!(span(&state) < before);
        assert_eq!(price_span(&state), price);
    }

    #[test]
    fn indicator_pane_columns_are_not_price_axes() {
        use std::collections::HashMap;
        let panes = vec![IndicatorPane::new("p", "rsi", HashMap::new(), 0.3).unwrap()];
        let state = fitted_state();
        let handler = EventHandler::new();
        // Main-Pane endet bei 70 % der Höhe (420 px); darunter gehört die Spalte
        // der Indikator-Pane.
        assert_eq!(
            handler.cursor_at(780.0, 300.0, &state, &panes),
            Some("ns-resize")
        );
        assert_eq!(handler.cursor_at(780.0, 500.0, &state, &panes), None);
    }
}
