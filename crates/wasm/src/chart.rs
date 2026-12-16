//! WASM Entry Point - JavaScript API for the chart engine

use std::collections::HashMap;

use wasm_bindgen::prelude::*;

use web_sys::HtmlCanvasElement;

use kestrel_loom::core::wheel_zoom_factor;
use kestrel_loom::core::{
    Candle, ChartState, EventHandler, FootprintCandle, KeyboardEvent, MouseButton, MouseEvent,
    Seconds, Timeframe, TouchEvent, WheelInput, WheelMode,
};

use crate::canvas2d::Canvas2DRenderer;
use kestrel_loom::core::{
    assign_color_slot, next_pane_id, normalize_pane_heights, pane_height_total, render_chart,
    update_indicator_panes, CompareSymbol, IndicatorPane, RenderExtras, DEFAULT_PANE_FRACTION,
};

/// Main WASM Chart instance that can be controlled from JavaScript
#[wasm_bindgen]
pub struct WasmChart {
    state: ChartState,
    event_handler: EventHandler,
    renderer: Option<Canvas2DRenderer>,
    compare_symbols: Vec<CompareSymbol>,
    footprint_candles: Vec<FootprintCandle>,
    footprint_enabled: bool,
    drawing_drag_anchor: Option<(Seconds, f64)>,
    indicator_panes: Vec<IndicatorPane>,
    draw_indicator_artifacts: bool,
    scene: Option<kestrel_loom::core::Scene>,
}

#[wasm_bindgen]
impl WasmChart {
    /// Create a new chart instance
    #[wasm_bindgen(constructor)]
    pub fn new(width: u32, height: u32, timeframe: &str) -> Result<WasmChart, JsValue> {
        // Set panic hook for better error messages
        #[cfg(feature = "console_error_panic_hook")]
        console_error_panic_hook::set_once();

        let tf =
            Timeframe::from_str(timeframe).ok_or_else(|| JsValue::from_str("Invalid timeframe"))?;

        Ok(WasmChart {
            state: ChartState::new(width, height, tf),
            event_handler: EventHandler::new(),
            renderer: None,
            compare_symbols: Vec::new(),
            footprint_candles: Vec::new(),
            footprint_enabled: false,
            drawing_drag_anchor: None,
            indicator_panes: Vec::new(),
            draw_indicator_artifacts: false,
            scene: None,
        })
    }

    /// Attach a canvas element for rendering
    #[wasm_bindgen(js_name = attachCanvas)]
    pub fn attach_canvas(&mut self, canvas: HtmlCanvasElement) -> Result<(), JsValue> {
        let mut renderer = Canvas2DRenderer::new(canvas)?;

        // Get pixel ratio from renderer
        let pixel_ratio = renderer.pixel_ratio();

        // Resize canvas to match chart dimensions
        let width = self.state.viewport.dimensions.width;
        let height = self.state.viewport.dimensions.height;
        renderer.resize(width, height)?;

        // Update viewport with pixel ratio
        self.state
            .viewport
            .set_dimensions(width, height, pixel_ratio);

        self.renderer = Some(renderer);
        Ok(())
    }

    /// Set candle data from JavaScript array
    #[wasm_bindgen(js_name = setCandles)]
    pub fn set_candles(&mut self, candles_json: &str) -> Result<(), JsValue> {
        let candles: Vec<Candle> = serde_json::from_str(candles_json)
            .map_err(|e| JsValue::from_str(&format!("Failed to parse candles: {}", e)))?;

        self.state.set_candles(candles);
        Ok(())
    }

    /// Replace all candles (delegates to CandleBuffer::snapshot).
    ///
    /// Backward-compatible alias for `setCandles`; both methods accept the
    /// same JSON format.
    #[wasm_bindgen(js_name = setCandlesBatch)]
    pub fn set_candles_batch(&mut self, candles_json: &str) -> Result<(), JsValue> {
        use kestrel_loom::core::CandleBuffer;

        let incoming: Vec<Candle> = serde_json::from_str(candles_json)
            .map_err(|e| JsValue::from_str(&format!("Failed to parse candles: {}", e)))?;

        let mut buf = CandleBuffer::new();
        buf.snapshot(incoming);
        self.state.set_candles(buf.candles().to_vec());
        Ok(())
    }

    /// Merge new candles into the existing dataset (delegates to CandleBuffer::append).
    ///
    /// Existing candles are kept; incoming candles are sorted and deduped.
    /// Duplicate timestamps are overwritten by the incoming value.
    #[wasm_bindgen(js_name = appendCandles)]
    pub fn append_candles(&mut self, candles_json: &str) -> Result<(), JsValue> {
        use kestrel_loom::core::CandleBuffer;

        let incoming: Vec<Candle> = serde_json::from_str(candles_json)
            .map_err(|e| JsValue::from_str(&format!("Failed to parse candles: {}", e)))?;

        // Neue Daten beenden ein Replay; die Basis ist die ganze Serie, nicht der Ausschnitt.
        self.state.replay_stop();
        let mut buf = CandleBuffer::new();
        buf.snapshot(self.state.candles().to_vec());
        buf.append(&incoming);
        self.state.replace_candles_keep_view(buf.candles().to_vec());
        Ok(())
    }

    /// Upsert a single candle by timestamp (delegates to CandleBuffer::update_running).
    ///
    /// Accepts a JSON object representing one candle.  If a candle with the
    /// same `time` already exists it is replaced in-place; otherwise it is
    /// inserted at the correct sorted position.
    #[wasm_bindgen(js_name = updateRunningCandle)]
    pub fn update_running_candle(&mut self, candle_json: &str) -> Result<(), JsValue> {
        use kestrel_loom::core::CandleBuffer;

        let candle: Candle = serde_json::from_str(candle_json)
            .map_err(|e| JsValue::from_str(&format!("Failed to parse candle: {}", e)))?;

        self.state.replay_stop();
        let mut buf = CandleBuffer::new();
        buf.snapshot(self.state.candles().to_vec());
        buf.update_running(candle);
        self.state.replace_candles_keep_view(buf.candles().to_vec());
        Ok(())
    }

    /// Add a single candle
    #[wasm_bindgen(js_name = addCandle)]
    pub fn add_candle(&mut self, time: i64, o: f64, h: f64, l: f64, c: f64, v: f64) {
        let candle = Candle::new(Seconds::new(time), o, h, l, c, v);
        self.state.add_candle(candle);
    }

    /// Get all candles as JSON (for indicator calculations)
    #[wasm_bindgen(js_name = getCandles)]
    pub fn get_candles(&self) -> String {
        serde_json::to_string(self.state.candles()).unwrap_or_else(|_| "[]".to_string())
    }

    /// Add or replace a comparison symbol rendered as normalized percent performance.
    #[wasm_bindgen(js_name = addCompareSymbol)]
    pub fn add_compare_symbol(
        &mut self,
        symbol: &str,
        candles_json: &str,
        color: &str,
    ) -> Result<(), JsValue> {
        let symbol = symbol.trim();
        if symbol.is_empty() {
            return Err(JsValue::from_str("Compare symbol must not be empty"));
        }

        let candles: Vec<Candle> = serde_json::from_str(candles_json)
            .map_err(|e| JsValue::from_str(&format!("Failed to parse compare candles: {}", e)))?;
        if candles.is_empty() {
            return Err(JsValue::from_str("Compare candles must not be empty"));
        }

        let color = kestrel_loom::primitives::Color::from_hex(color)
            .map_err(|e| JsValue::from_str(&format!("Invalid compare color: {}", e)))?;

        if let Some(existing) = self
            .compare_symbols
            .iter_mut()
            .find(|entry| entry.symbol == symbol)
        {
            existing.candles = candles;
            existing.color = color;
        } else {
            if self.compare_symbols.len() >= 3 {
                return Err(JsValue::from_str(
                    "A maximum of 3 compare symbols is supported",
                ));
            }
            self.compare_symbols.push(CompareSymbol {
                symbol: symbol.to_string(),
                candles,
                color,
            });
        }

        self.state.mark_dirty();
        Ok(())
    }

    /// Remove a comparison symbol.
    #[wasm_bindgen(js_name = removeCompareSymbol)]
    pub fn remove_compare_symbol(&mut self, symbol: &str) {
        self.compare_symbols
            .retain(|entry| entry.symbol != symbol.trim());
        self.state.mark_dirty();
    }

    /// Return active comparison symbols as JSON.
    #[wasm_bindgen(js_name = getCompareSymbols)]
    pub fn get_compare_symbols(&self) -> String {
        let symbols: Vec<&str> = self
            .compare_symbols
            .iter()
            .map(|entry| entry.symbol.as_str())
            .collect();
        serde_json::to_string(&symbols).unwrap_or_else(|_| "[]".to_string())
    }

    /// Replace footprint candle data.
    #[wasm_bindgen(js_name = setFootprintData)]
    pub fn set_footprint_data(&mut self, candles_json: &str) -> Result<(), JsValue> {
        let candles: Vec<FootprintCandle> = serde_json::from_str(candles_json)
            .map_err(|e| JsValue::from_str(&format!("Failed to parse footprint data: {}", e)))?;
        self.footprint_candles = candles;
        self.state.mark_dirty();
        Ok(())
    }

    /// Append or replace one footprint candle by timestamp.
    #[wasm_bindgen(js_name = addFootprintCandle)]
    pub fn add_footprint_candle(&mut self, candle_json: &str) -> Result<(), JsValue> {
        let candle: FootprintCandle = serde_json::from_str(candle_json)
            .map_err(|e| JsValue::from_str(&format!("Failed to parse footprint candle: {}", e)))?;
        if let Some(existing) = self
            .footprint_candles
            .iter_mut()
            .find(|entry| entry.time == candle.time)
        {
            *existing = candle;
        } else {
            self.footprint_candles.push(candle);
            self.footprint_candles.sort_by_key(|entry| entry.time);
        }
        self.state.mark_dirty();
        Ok(())
    }

    /// Enable or disable footprint rendering.
    #[wasm_bindgen(js_name = setFootprintEnabled)]
    pub fn set_footprint_enabled(&mut self, enabled: bool) {
        self.footprint_enabled = enabled;
        if enabled {
            self.state.options.candle_style = kestrel_loom::primitives::CandleStyle::Footprint;
        } else if self.state.options.candle_style
            == kestrel_loom::primitives::CandleStyle::Footprint
        {
            self.state.options.candle_style = kestrel_loom::primitives::CandleStyle::Candlestick;
        }
        self.state.mark_dirty();
    }

    /// Resize the chart
    #[wasm_bindgen(js_name = resize)]
    pub fn resize(&mut self, width: u32, height: u32) -> Result<(), JsValue> {
        let pixel_ratio = match &mut self.renderer {
            Some(renderer) => {
                renderer.resize(width, height)?;
                renderer.pixel_ratio()
            }
            None => self.state.viewport.dimensions.pixel_ratio,
        };
        // Beide Zweige über denselben Weg — er markiert den Zustand als verändert.
        self.state.apply_dimensions(width, height, pixel_ratio);

        Ok(())
    }

    /// Handle mouse down event
    #[wasm_bindgen(js_name = onMouseDown)]
    pub fn on_mouse_down(&mut self, x: f64, y: f64, button: u8) {
        let mouse_button = match button {
            0 => MouseButton::Left,
            1 => MouseButton::Middle,
            2 => MouseButton::Right,
            _ => MouseButton::Left,
        };

        let event = MouseEvent::Down {
            x,
            y,
            button: mouse_button,
        };

        self.event_handler.handle_mouse_event_with_panes(
            event,
            &mut self.state,
            &mut self.indicator_panes,
        );
    }

    /// Handle mouse up event
    #[wasm_bindgen(js_name = onMouseUp)]
    pub fn on_mouse_up(&mut self, x: f64, y: f64, button: u8) {
        let mouse_button = match button {
            0 => MouseButton::Left,
            1 => MouseButton::Middle,
            2 => MouseButton::Right,
            _ => MouseButton::Left,
        };

        let event = MouseEvent::Up {
            x,
            y,
            button: mouse_button,
        };

        self.event_handler.handle_mouse_event_with_panes(
            event,
            &mut self.state,
            &mut self.indicator_panes,
        );
    }

    /// Handle mouse move event
    #[wasm_bindgen(js_name = onMouseMove)]
    pub fn on_mouse_move(&mut self, x: f64, y: f64) {
        let event = MouseEvent::Move { x, y };
        self.event_handler.handle_mouse_event_with_panes(
            event,
            &mut self.state,
            &mut self.indicator_panes,
        );
    }

    /// Rad-, Trackpad- oder Pinch-Eingabe.
    ///
    /// Alle Felder kommen direkt aus dem `WheelEvent` des Browsers. Erst aus
    /// ihrem Zusammenspiel lässt sich sagen, ob gezoomt oder verschoben werden
    /// soll — ein Trackpad und ein klassisches Rad senden dasselbe Ereignis.
    /// `delta_mode`: 0 = Pixel, 1 = Zeilen, 2 = Seiten. `timestamp_ms` ist
    /// `event.timeStamp` und hält zusammen, was zu einer Wischgeste gehört.
    ///
    /// Über dem Plot zoomt senkrechtes Wischen (wie Pinch) die Zeit, waagrechtes
    /// verschiebt; über der Preisachse skaliert es den Preis, über der Zeitachse die
    /// Zeit am rechten Rand. Gibt `true`, wenn der Chart das Ereignis verbraucht hat —
    /// nur dann `preventDefault` rufen. Im Modus `"page"` (`setWheelMode`) gibt der
    /// Plot senkrechtes Wischen an die Seite zurück.
    #[wasm_bindgen(js_name = onWheel)]
    #[allow(clippy::too_many_arguments)]
    pub fn on_wheel(
        &mut self,
        x: f64,
        y: f64,
        delta_x: f64,
        delta_y: f64,
        ctrl_key: bool,
        delta_mode: u32,
        timestamp_ms: f64,
    ) -> bool {
        self.event_handler.handle_wheel(
            WheelInput {
                x,
                y,
                delta_x,
                delta_y,
                ctrl_key,
                delta_mode,
                timestamp_ms,
            },
            &mut self.state,
            &self.indicator_panes,
        )
    }

    /// Wem das Rad über dem Plot gehört: `"chart"` (Standard, jedes Ereignis) oder
    /// `"page"` (nur Zoom und waagrechtes Wischen, sonst scrollt die Seite). Auf den
    /// Achsen verbraucht der Chart das Rad in beiden Modi.
    #[wasm_bindgen(js_name = setWheelMode)]
    pub fn set_wheel_mode(&mut self, mode: &str) -> Result<(), JsValue> {
        let mode = match mode {
            "chart" => WheelMode::Chart,
            "page" => WheelMode::Page,
            other => {
                return Err(JsValue::from_str(&format!(
                    "unbekannter Rad-Modus: {other} (chart oder page)"
                )))
            }
        };
        self.event_handler.set_wheel_mode(mode);
        Ok(())
    }

    /// Veraltet — nur noch für Einbindungen, die `onWheel` nicht kennen.
    ///
    /// Ohne `deltaX`, `ctrlKey` und Zeitstempel bleibt nur, jedes Ereignis als
    /// klassisches Rad zu behandeln, also zu zoomen. Wer ein Trackpad oder eine
    /// Magic Mouse bedienbar haben will, ruft `onWheel` auf.
    #[wasm_bindgen(js_name = onMouseWheel)]
    pub fn on_mouse_wheel(&mut self, x: f64, _y: f64, delta_y: f64) {
        // Am Gestendeuter vorbei: ohne Zeitstempel ließe sich keine Geste
        // zusammenhalten, und ein festgehaltener falscher Zustand wäre
        // schlimmer als gar keiner.
        self.state
            .zoom(wheel_zoom_factor(delta_y), Some(x.max(0.0) as u32));
    }

    /// Handle mouse leave event
    #[wasm_bindgen(js_name = onMouseLeave)]
    pub fn on_mouse_leave(&mut self) {
        let event = MouseEvent::Leave;
        self.event_handler.handle_mouse_event_with_panes(
            event,
            &mut self.state,
            &mut self.indicator_panes,
        );
    }

    /// Handle double click event
    #[wasm_bindgen(js_name = onDoubleClick)]
    pub fn on_double_click(&mut self, x: f64, y: f64) {
        let event = MouseEvent::DoubleClick { x, y };
        self.event_handler.handle_mouse_event_with_panes(
            event,
            &mut self.state,
            &mut self.indicator_panes,
        );
    }

    /// Handle touch start
    #[wasm_bindgen(js_name = onTouchStart)]
    pub fn on_touch_start(&mut self, x: f64, y: f64, timestamp_ms: f64) {
        let event = TouchEvent::Start { x, y, timestamp_ms };
        self.event_handler
            .handle_touch_event(event, &mut self.state);
    }

    /// Handle touch move
    #[wasm_bindgen(js_name = onTouchMove)]
    pub fn on_touch_move(&mut self, x: f64, y: f64, timestamp_ms: f64) {
        let event = TouchEvent::Move { x, y, timestamp_ms };
        self.event_handler
            .handle_touch_event(event, &mut self.state);
    }

    /// Handle touch end
    #[wasm_bindgen(js_name = onTouchEnd)]
    pub fn on_touch_end(&mut self, x: f64, y: f64, timestamp_ms: f64) {
        let event = TouchEvent::End { x, y, timestamp_ms };
        self.event_handler
            .handle_touch_event(event, &mut self.state);
    }

    /// Zwei-Finger-Pinch. `scale` ist die Änderung der Fingerdistanz seit dem
    /// vorigen Ereignis — der Browser liefert keinen Zoomfaktor für Touch.
    #[wasm_bindgen(js_name = onTouchPinch)]
    pub fn on_touch_pinch(&mut self, center_x: f64, center_y: f64, scale: f64, timestamp_ms: f64) {
        let event = TouchEvent::Pinch {
            center_x,
            center_y,
            scale,
            timestamp_ms,
        };
        self.event_handler.handle_touch_event_with_panes(
            event,
            &mut self.state,
            &self.indicator_panes,
        );
    }

    /// Trägheit fortschreiben — je Frame mit `performance.now()` aufrufen.
    ///
    /// Gibt `true`, solange sich der Ausschnitt noch bewegt. Ohne diesen Aufruf
    /// gibt es keinen Nachlauf; der Kern befragt selbst keine Uhr (A4).
    #[wasm_bindgen(js_name = tick)]
    pub fn tick(&mut self, now_ms: f64) -> bool {
        self.event_handler.tick(now_ms, &mut self.state)
    }

    /// Cursor-Form über der Zeitleiste: `"grab"`, `"ew-resize"`, `"pointer"`,
    /// `"grabbing"` oder leer außerhalb.
    #[wasm_bindgen(js_name = scrollbarCursorAt)]
    pub fn scrollbar_cursor_at(&self, x: f64, y: f64) -> String {
        self.state
            .scrollbar_cursor(x, y)
            .unwrap_or_default()
            .to_string()
    }

    /// Cursor-Form an dieser Stelle, als CSS-Name: `"row-resize"` über einer Trennlinie
    /// zwischen Panes, `"crosshair"` bei bereitliegendem Werkzeug, `"grab"` über einem
    /// Anker, `"move"` über einer Zeichnung, dazu die Formen der Zeitleiste. Leer heißt:
    /// Standard.
    #[wasm_bindgen(js_name = cursorAt)]
    pub fn cursor_at(&self, x: f64, y: f64) -> String {
        self.event_handler
            .cursor_at(x, y, &self.state, &self.indicator_panes)
            .unwrap_or_default()
            .to_string()
    }

    /// Handle keyboard event
    #[wasm_bindgen(js_name = onKeyDown)]
    pub fn on_key_down(&mut self, key: String) {
        let event = KeyboardEvent::KeyDown { key };
        self.event_handler
            .handle_keyboard_event(event, &mut self.state);
    }

    /// Fit viewport to data
    #[wasm_bindgen(js_name = fitToData)]
    pub fn fit_to_data(&mut self) {
        self.state.fit_to_data();
    }

    /// Set candle rendering style
    #[wasm_bindgen(js_name = setCandleStyle)]
    pub fn set_candle_style(&mut self, style: &str) -> Result<(), JsValue> {
        let candle_style = kestrel_loom::primitives::CandleStyle::parse(style).ok_or_else(|| {
            JsValue::from_str(
                "Invalid candle style. Use: candlestick, ohlc, hollow, line, area, heikinashi, footprint, or renko[:brick_size]",
            )
        })?;

        self.state.options.candle_style = candle_style;
        self.footprint_enabled = candle_style == kestrel_loom::primitives::CandleStyle::Footprint;
        self.state.mark_dirty();
        Ok(())
    }

    /// Toggle logarithmic price scale
    #[wasm_bindgen(js_name = setLogScale)]
    pub fn set_log_scale(&mut self, enabled: bool) {
        self.state.viewport.log_scale = enabled;
        self.state.mark_dirty();
    }

    /// Setzt das Preisformat des Instruments: JSON `{ decimals?, tickSize? }` oder `null`
    /// für automatisch. Bei einem ungültigen Format bleibt das bisherige.
    #[wasm_bindgen(js_name = setPriceFormat)]
    pub fn set_price_format(&mut self, format_json: &str) -> Result<(), JsValue> {
        let format: Option<kestrel_loom::core::PriceFormat> = serde_json::from_str(format_json)
            .map_err(|e| JsValue::from_str(&format!("Ungültiges Preisformat: {e}")))?;
        self.state
            .set_price_format(format.unwrap_or_default())
            .map_err(|e| JsValue::from_str(&format!("Ungültiges Preisformat: {e}")))
    }

    /// Das gesetzte Preisformat als JSON; `null`, solange es automatisch ist.
    #[wasm_bindgen(js_name = getPriceFormat)]
    pub fn get_price_format(&self) -> String {
        let format = self.state.price_format;
        if format == kestrel_loom::core::PriceFormat::default() {
            "null".to_string()
        } else {
            serde_json::to_string(&format).unwrap_or_else(|_| "null".to_string())
        }
    }

    /// Wechselt den Zeitrahmen (`"1m"`, `"5m"`, `"1h"`, …); danach die Kerzen dieses
    /// Zeitrahmens mit `setCandles` setzen.
    #[wasm_bindgen(js_name = setTimeframe)]
    pub fn set_timeframe(&mut self, timeframe: &str) -> Result<(), JsValue> {
        let tf =
            Timeframe::from_str(timeframe).ok_or_else(|| JsValue::from_str("Invalid timeframe"))?;
        self.state.set_timeframe(tf);
        Ok(())
    }

    /// Der aktuelle Zeitrahmen, z. B. `"5m"`.
    #[wasm_bindgen(js_name = getTimeframe)]
    pub fn get_timeframe(&self) -> String {
        self.state.timeframe.as_str().to_string()
    }

    /// Query current log scale mode
    #[wasm_bindgen(js_name = isLogScale)]
    pub fn is_log_scale(&self) -> bool {
        self.state.viewport.log_scale
    }

    /// Lock or unlock the price axis. When locked, fit_to_data() and reloading
    /// candles will leave the price range unchanged.
    #[wasm_bindgen(js_name = setPriceLocked)]
    pub fn set_price_locked(&mut self, locked: bool) {
        self.state.viewport.price_locked = locked;
        self.state.mark_dirty();
    }

    /// Query current price axis lock state
    #[wasm_bindgen(js_name = isPriceLocked)]
    pub fn is_price_locked(&self) -> bool {
        self.state.viewport.price_locked
    }

    /// Switch between dark and light theme
    #[wasm_bindgen(js_name = setTheme)]
    pub fn set_theme(&mut self, dark: bool) {
        self.state.options.apply_theme(dark);
        self.state.mark_dirty();
    }

    /// Eigene Farben setzen, ohne Neuaufbau. `json` ist ein Objekt mit beliebigen
    /// der Felder `bg`, `grid`, `text`, `up`, `down`, `line`, `line2` … `line8`,
    /// `crosshair`, `unchanged`; Werte sind Hex-Farben (`#rrggbb` oder `#rrggbbaa`). Nicht
    /// genannte Felder bleiben, wie sie sind; `setTheme` stellt die Standardfarben
    /// des Themes wieder her.
    #[wasm_bindgen(js_name = setPalette)]
    pub fn set_palette(&mut self, json: &str) -> Result<(), JsValue> {
        let palette = parse_palette(json).map_err(|e| JsValue::from_str(&e))?;
        self.state.options.apply_palette(&palette);
        self.state.mark_dirty();
        Ok(())
    }

    /// Schriftfamilie aller Beschriftungen in CSS-Schreibweise (etwa
    /// `"Newsreader, Georgia, serif"`); leer oder `undefined` stellt die Standardschrift
    /// wieder her. Gilt für Canvas und `snapshotSvg`.
    #[wasm_bindgen(js_name = setFontFamily)]
    pub fn set_font_family(&mut self, family: Option<String>) {
        self.state.options.font_family = family
            .map(|f| f.trim().to_string())
            .filter(|f| !f.is_empty());
        self.state.mark_dirty();
    }

    /// Beschriftung der Zeitachse: `"iso"` (Standard, `01-06`) oder `"de"` (`6. Jan.`).
    #[wasm_bindgen(js_name = setTimeLabels)]
    pub fn set_time_labels(&mut self, name: &str) -> Result<(), JsValue> {
        self.state.options.time_labels = kestrel_loom::core::TimeLabels::parse(name)
            .ok_or_else(|| JsValue::from_str("Zeitbeschriftung: iso oder de"))?;
        self.state.mark_dirty();
        Ok(())
    }

    /// Aufbau: nur Bars von `from` bis `to` (Bar-Indizes der ganzen Reihe, auch
    /// gebrochen) zeichnen; Achsen und Skalen bleiben stehen. `NaN` für eine offene
    /// Seite, beide `NaN` beenden den Aufbau.
    #[wasm_bindgen(js_name = setReveal)]
    pub fn set_reveal(&mut self, from: f64, to: f64) {
        let side = |v: f64| v.is_finite().then_some(v);
        self.state.options.reveal = match (side(from), side(to)) {
            (None, None) => None,
            (from, to) => Some(kestrel_loom::core::Reveal { from, to }),
        };
        self.state.mark_dirty();
    }

    /// Erklärbild: Wertzonen, Fokus, Wertmarken und Quellenzeile als JSON
    /// `{ zones?, focus?, callouts?, source? }` (Formate wie in der Snapshot-Beschreibung);
    /// `"{}"` entfernt alles.
    #[wasm_bindgen(js_name = setPresentationLayer)]
    pub fn set_presentation_layer(&mut self, json: &str) -> Result<(), JsValue> {
        let layer: kestrel_loom::core::PresentationLayer = serde_json::from_str(json)
            .map_err(|e| JsValue::from_str(&format!("Erklärbild: {e}")))?;
        layer.validate().map_err(|e| JsValue::from_str(&e))?;
        self.state.presentation = layer;
        self.state.mark_dirty();
        Ok(())
    }

    /// Dezimalkomma statt Punkt an Achsen und Marken.
    #[wasm_bindgen(js_name = setDecimalComma)]
    pub fn set_decimal_comma(&mut self, on: bool) {
        self.state.options.decimal_comma = on;
        self.state.mark_dirty();
    }

    /// Volumen unten in der Preis-Pane ein- oder ausschalten. Aus ist der Standard:
    /// der Aufrufer weiß, ob die Quelle echtes Börsenvolumen liefert; der Chart nicht.
    #[wasm_bindgen(js_name = setShowVolume)]
    pub fn set_show_volume(&mut self, show: bool) {
        self.state.options.show_volume = show;
        self.state.mark_dirty();
    }

    #[wasm_bindgen(js_name = getShowVolume)]
    pub fn get_show_volume(&self) -> bool {
        self.state.options.show_volume
    }

    /// Get crosshair position as JSON
    #[wasm_bindgen(js_name = getCrosshairInfo)]
    pub fn get_crosshair_info(&self) -> JsValue {
        let crosshair = &self.state.crosshair;

        if !crosshair.visible {
            return JsValue::NULL;
        }

        let ohlcv = self.state.get_ohlcv_at_crosshair();

        let info = serde_json::json!({
            "time": crosshair.time,
            "price": crosshair.price,
            "x": crosshair.x,
            "y": crosshair.y,
            "ohlcv": ohlcv.map(|(o, h, l, c, v)| {
                serde_json::json!({
                    "open": o,
                    "high": h,
                    "low": l,
                    "close": c,
                    "volume": v,
                })
            })
        });

        JsValue::from_str(&info.to_string())
    }

    /// Get viewport info as JSON
    #[wasm_bindgen(js_name = getViewportInfo)]
    pub fn get_viewport_info(&self) -> JsValue {
        use kestrel_loom::core::ViewportScaleMode;
        let vp = &self.state.viewport;

        let scale_mode_str = match vp.scale_mode {
            ViewportScaleMode::Price => "price",
            ViewportScaleMode::Log => "log",
            ViewportScaleMode::Percent => "percent",
            ViewportScaleMode::Indexed => "indexed",
        };

        let info = serde_json::json!({
            "time": {
                "start": vp.time_range().start,
                "end": vp.time_range().end,
            },
            "price": {
                "min": vp.price.min,
                "max": vp.price.max,
            },
            "dimensions": {
                "width": vp.dimensions.width,
                "height": vp.dimensions.height,
                "pixelRatio": vp.dimensions.pixel_ratio,
            },
            "visibleBars": vp.visible_bars(),
            "barWidth": vp.bar_width(),
            "timezoneOffsetMinutes": vp.timezone_offset_minutes,
            "scaleMode": scale_mode_str,
            "scaleBasePrice": vp.scale_base_price,
        });

        JsValue::from_str(&info.to_string())
    }

    /// Get candle at position (with hit-testing)
    #[wasm_bindgen(js_name = getCandleAtPosition)]
    pub fn get_candle_at_position(&self, x: f64, y: f64) -> JsValue {
        match self.state.candle_at_position(x, y) {
            Some(candle) => {
                let info = serde_json::json!({
                    "time": candle.time,
                    "open": candle.o,
                    "high": candle.h,
                    "low": candle.l,
                    "close": candle.c,
                    "volume": candle.v,
                    "ohlc": candle.format_ohlc(),
                });
                JsValue::from_str(&info.to_string())
            }
            None => JsValue::NULL,
        }
    }

    /// Get OHLC formatted string at crosshair
    #[wasm_bindgen(js_name = getOHLCFormatted)]
    pub fn get_ohlc_formatted(&self) -> JsValue {
        match self.state.get_ohlc_formatted() {
            Some(formatted) => JsValue::from_str(&formatted),
            None => JsValue::NULL,
        }
    }

    /// Der teilbare Zustand als JSON (Schema 2): Ansicht, Indikatoren, Zeichnungen, Marker,
    /// Preislinien, Theme und Palette — ohne Kerzen. Während eines Replays ohne
    /// `view.range`.
    #[wasm_bindgen(js_name = exportState)]
    pub fn export_state(&self) -> Result<String, JsValue> {
        kestrel_loom::state::shared::export(&self.state, &self.indicator_panes, self.embedder())
            .map_err(|e| JsValue::from_str(&format!("Export error: {}", e)))
    }

    /// Liest einen Zustand (Schema 2, oder den früheren Export mit Kerzen). Ganz oder gar
    /// nicht; während eines Replays ein Fehler.
    #[wasm_bindgen(js_name = importState)]
    pub fn import_state(&mut self, json: &str) -> Result<(), JsValue> {
        let mut embedder = self.embedder();
        kestrel_loom::state::shared::import(
            &mut self.state,
            &mut self.indicator_panes,
            &mut embedder,
            json,
        )
        .map_err(|e| JsValue::from_str(&format!("Import error: {}", e)))?;
        self.event_handler.set_wheel_mode(embedder.wheel);
        self.draw_indicator_artifacts = embedder.artifacts;
        self.footprint_enabled =
            self.state.options.candle_style == kestrel_loom::primitives::CandleStyle::Footprint;
        self.state.mark_dirty();
        Ok(())
    }

    /// Der Zustand als kurzer Link-Text (Base64url, ohne `#`), für `location.hash`.
    #[wasm_bindgen(js_name = exportStateUrl)]
    pub fn export_state_url(&self) -> Result<String, JsValue> {
        let json = self.export_state()?;
        kestrel_loom::state::shared::to_url(&json)
            .map_err(|e| JsValue::from_str(&format!("Export error: {}", e)))
    }

    /// Liest einen Link-Text von `exportStateUrl`.
    #[wasm_bindgen(js_name = importStateUrl)]
    pub fn import_state_url(&mut self, text: &str) -> Result<(), JsValue> {
        let json = kestrel_loom::state::shared::from_url(text)
            .map_err(|e| JsValue::from_str(&format!("Import error: {}", e)))?;
        self.import_state(&json)
    }

    /// Text zum sichtbaren Ausschnitt für Screenreader. `lang`: `"en"` oder `"de"`;
    /// `instrument` der Name des Instruments, falls bekannt; `short` für eine Zeile.
    #[wasm_bindgen(js_name = getDescription)]
    pub fn get_description(
        &mut self,
        lang: &str,
        instrument: Option<String>,
        short: bool,
    ) -> Result<String, JsValue> {
        let lang = parse_lang(lang)?;
        update_indicator_panes(&mut self.indicator_panes, self.state.candles());
        let detail = if short {
            kestrel_loom::core::Detail::Short
        } else {
            kestrel_loom::core::Detail::Full
        };
        Ok(kestrel_loom::core::describe_chart(
            &self.state,
            &self.indicator_panes,
            instrument.as_deref(),
            lang,
            detail,
        ))
    }

    /// Die sichtbaren Bars als Tabelle: `{ columns, rows, total, truncated }`, höchstens
    /// `max_rows` Zeilen (die jüngsten).
    #[wasm_bindgen(js_name = getDataTable)]
    pub fn get_data_table(&mut self, max_rows: u32, lang: &str) -> Result<String, JsValue> {
        let lang = parse_lang(lang)?;
        update_indicator_panes(&mut self.indicator_panes, self.state.candles());
        let table = kestrel_loom::core::data_table(
            &self.state,
            &self.indicator_panes,
            max_rows as usize,
            lang,
        );
        serde_json::to_string(&table).map_err(|e| JsValue::from_str(&e.to_string()))
    }

    /// Zeichnet einen Frame auf den angehängten Canvas.
    ///
    /// Der Ablauf selbst liegt in `kestrel_loom::core::render_chart`; hier wird nur
    /// der Canvas-Renderer beschafft und der Zustand hineingereicht.
    #[wasm_bindgen(js_name = render)]
    pub fn render(&mut self) -> Result<(), JsValue> {
        let renderer = self
            .renderer
            .as_mut()
            .ok_or_else(|| JsValue::from_str("No renderer attached"))?;

        // Indikatorwerte fortschreiben, bevor gezeichnet wird — der Loop rechnet nicht.
        update_indicator_panes(&mut self.indicator_panes, self.state.candles());

        let extras = RenderExtras {
            indicator_panes: &self.indicator_panes,
            compare_symbols: &self.compare_symbols,
            footprint_candles: &self.footprint_candles,
            scene: self.scene.as_ref(),
            draw_indicator_artifacts: self.draw_indicator_artifacts,
        };

        render_chart(&mut self.state, &extras, renderer);
        Ok(())
    }

    /// Der aktuelle Chart als SVG-Dokument — dieselbe Zeichnung wie auf dem Canvas,
    /// ohne dass einer angehängt sein muss. Größe und Ausschnitt stammen aus dem Chart.
    #[wasm_bindgen(js_name = snapshotSvg)]
    pub fn snapshot_svg(&mut self) -> String {
        update_indicator_panes(&mut self.indicator_panes, self.state.candles());

        let extras = RenderExtras {
            indicator_panes: &self.indicator_panes,
            compare_symbols: &self.compare_symbols,
            footprint_candles: &self.footprint_candles,
            scene: self.scene.as_ref(),
            draw_indicator_artifacts: self.draw_indicator_artifacts,
        };

        kestrel_loom::snapshot::render_state_svg(&mut self.state, &extras)
    }

    /// Check if chart needs redraw
    #[wasm_bindgen(js_name = isDirty)]
    pub fn is_dirty(&self) -> bool {
        self.state.is_dirty()
    }

    // ========== Undo/Redo API ==========

    fn _push_undo(&mut self) {
        self.state.push_tool_undo();
    }

    /// Undo the last drawing action. Returns true if there was something to undo.
    #[wasm_bindgen(js_name = undo)]
    pub fn undo(&mut self) -> bool {
        self.state.undo_tools()
    }

    /// Redo the last undone drawing action. Returns true if there was something to redo.
    #[wasm_bindgen(js_name = redo)]
    pub fn redo(&mut self) -> bool {
        self.state.redo_tools()
    }

    // ========== Drawing Tools API ==========

    /// Create a new trend line tool
    #[wasm_bindgen(js_name = createTrendLine)]
    pub fn create_trend_line(
        &mut self,
        id: &str,
        start_time: i64,
        start_price: f64,
        end_time: i64,
        end_price: f64,
    ) -> Result<(), JsValue> {
        use kestrel_loom::tools::{ToolNode, TrendLine};

        self._push_undo();

        let start_node = ToolNode {
            time: Seconds::new(start_time),
            price: start_price,
        };

        let end_node = ToolNode {
            time: Seconds::new(end_time),
            price: end_price,
        };

        let tool = TrendLine::with_nodes(id.to_string(), start_node, end_node);
        self.state.tool_manager.add_tool(Box::new(tool));
        self.state.mark_dirty();

        Ok(())
    }

    /// Create a new horizontal line tool
    #[wasm_bindgen(js_name = createHorizontalLine)]
    pub fn create_horizontal_line(&mut self, id: &str, price: f64) -> Result<(), JsValue> {
        use kestrel_loom::tools::HorizontalLine;

        self._push_undo();
        let tool = HorizontalLine::with_price(id.to_string(), Seconds::new(0), price);
        self.state.tool_manager.add_tool(Box::new(tool));
        self.state.mark_dirty();

        Ok(())
    }

    /// Create a new vertical line tool
    #[wasm_bindgen(js_name = createVerticalLine)]
    pub fn create_vertical_line(&mut self, id: &str, time: i64) -> Result<(), JsValue> {
        use kestrel_loom::tools::VerticalLine;

        self._push_undo();
        let tool = VerticalLine::with_time(id.to_string(), Seconds::new(time), 0.0);
        self.state.tool_manager.add_tool(Box::new(tool));
        self.state.mark_dirty();

        Ok(())
    }

    /// Remove a tool by ID
    #[wasm_bindgen(js_name = removeTool)]
    pub fn remove_tool(&mut self, id: &str) -> Result<(), JsValue> {
        self._push_undo();
        self.state.tool_manager.remove_tool(id);
        self.state.mark_dirty();
        Ok(())
    }

    /// Clear all tools
    #[wasm_bindgen(js_name = clearTools)]
    pub fn clear_tools(&mut self) -> Result<(), JsValue> {
        self._push_undo();
        self.state.tool_manager.clear();
        self.state.selected_tools.clear();
        self.state.mark_dirty();
        Ok(())
    }

    /// Create a rectangle drawing tool
    #[wasm_bindgen(js_name = createRectangle)]
    pub fn create_rectangle(
        &mut self,
        id: &str,
        t1: i64,
        p1: f64,
        t2: i64,
        p2: f64,
    ) -> Result<(), JsValue> {
        use kestrel_loom::tools::{Rectangle, ToolNode};
        self._push_undo();
        let tool = Rectangle::with_corners(
            id.to_string(),
            ToolNode {
                time: Seconds::new(t1),
                price: p1,
            },
            ToolNode {
                time: Seconds::new(t2),
                price: p2,
            },
        );
        self.state.tool_manager.add_tool(Box::new(tool));
        self.state.mark_dirty();
        Ok(())
    }

    /// Create a Fibonacci retracement drawing tool
    #[wasm_bindgen(js_name = createFibonacci)]
    pub fn create_fibonacci(
        &mut self,
        id: &str,
        t1: i64,
        p1: f64,
        t2: i64,
        p2: f64,
    ) -> Result<(), JsValue> {
        use kestrel_loom::tools::{FibonacciRetracement, ToolNode};
        self._push_undo();
        let tool = FibonacciRetracement::with_points(
            id.to_string(),
            ToolNode {
                time: Seconds::new(t1),
                price: p1,
            },
            ToolNode {
                time: Seconds::new(t2),
                price: p2,
            },
        );
        self.state.tool_manager.add_tool(Box::new(tool));
        self.state.mark_dirty();
        Ok(())
    }

    /// Create a text label drawing tool
    #[wasm_bindgen(js_name = createTextLabel)]
    pub fn create_text_label(
        &mut self,
        id: &str,
        time: i64,
        price: f64,
        text: &str,
    ) -> Result<(), JsValue> {
        use kestrel_loom::tools::{TextLabel, ToolNode};
        self._push_undo();
        let tool = TextLabel::new(
            id.to_string(),
            ToolNode {
                time: Seconds::new(time),
                price,
            },
            text,
        );
        self.state.tool_manager.add_tool(Box::new(tool));
        self.state.mark_dirty();
        Ok(())
    }

    // ========== Werkzeuge mit der Maus setzen ==========

    /// Legt ein Werkzeug bereit: die nächsten Klicks setzen es, eine Vorschau folgt dem
    /// Zeiger. `kind`: `trend`, `hline`, `vline`, `rect`, `fib`, `ellipse`, `text`;
    /// `null` oder `undefined` nimmt es weg. Nach dem Setzen ist das Werkzeug wieder weg.
    #[wasm_bindgen(js_name = armTool)]
    pub fn arm_tool(&mut self, kind: Option<String>) -> Result<(), JsValue> {
        let kind = match kind.as_deref() {
            None | Some("") => None,
            Some(name) => Some(kestrel_loom::tools::ToolKind::parse(name).ok_or_else(|| {
                JsValue::from_str(
                    "Unknown tool. Use: trend, hline, vline, rect, fib, ellipse, text",
                )
            })?),
        };
        self.state.arm_tool(kind);
        Ok(())
    }

    /// Das bereitliegende Werkzeug oder leer.
    #[wasm_bindgen(js_name = getArmedTool)]
    pub fn get_armed_tool(&self) -> String {
        self.state
            .tool_input
            .armed
            .map(|kind| kind.as_str().to_string())
            .unwrap_or_default()
    }

    /// Wie viele Klicks des bereitliegenden Werkzeugs schon gesetzt sind.
    #[wasm_bindgen(js_name = getArmedProgress)]
    pub fn get_armed_progress(&self) -> u32 {
        self.state.tool_input.anchors.len() as u32
    }

    /// Wartet ein gesetzter Textanker auf seine Beschriftung?
    #[wasm_bindgen(js_name = hasPendingText)]
    pub fn has_pending_text(&self) -> bool {
        self.state.tool_input.pending_text.is_some()
    }

    /// Der wartende Textanker als JSON `{ time, price }`, sonst leer.
    #[wasm_bindgen(js_name = getPendingText)]
    pub fn get_pending_text(&self) -> String {
        self.state
            .tool_input
            .pending_text
            .as_ref()
            .map(|node| {
                serde_json::json!({ "time": node.time.get(), "price": node.price }).to_string()
            })
            .unwrap_or_default()
    }

    /// Setzt den wartenden Textanker mit dieser Beschriftung und gibt die ID der neuen
    /// Zeichnung. Bei leerem Text oder ohne wartenden Anker leer, und das Werkzeug ist weg.
    #[wasm_bindgen(js_name = commitText)]
    pub fn commit_text(&mut self, text: &str) -> String {
        self.state.commit_pending_text(text).unwrap_or_default()
    }

    /// Verwirft den wartenden Textanker und nimmt das Werkzeug weg.
    #[wasm_bindgen(js_name = cancelText)]
    pub fn cancel_text(&mut self) {
        self.state.commit_pending_text("");
    }

    /// Zähler, der bei jeder Änderung der Zeichnungen wächst — Setzen, Ändern, Löschen,
    /// Rückgängig, Wiederholen, Leeren. Wer speichern will, vergleicht ihn mit dem letzten Wert.
    #[wasm_bindgen(js_name = getToolsRevision)]
    pub fn get_tools_revision(&self) -> u32 {
        self.state.tool_input.revision
    }

    // ========== Bar Spacing API ==========

    /// Set additional bar spacing in CSS pixels (positive = wider bars, negative = narrower)
    #[wasm_bindgen(js_name = setBarSpacing)]
    pub fn set_bar_spacing(&mut self, extra_px: f64) {
        self.state.viewport.bar_spacing_extra = extra_px.clamp(-40.0, 200.0);
        self.state.mark_dirty();
    }

    /// Set bar width ratio (0.0 = auto, 0.1–0.95 = explicit fraction of slot)
    #[wasm_bindgen(js_name = setBarWidthRatio)]
    pub fn set_bar_width_ratio(&mut self, ratio: f64) {
        self.state.viewport.bar_width_ratio = ratio.clamp(0.0, 0.95);
        self.state.mark_dirty();
    }

    /// Get current bar spacing extra value
    #[wasm_bindgen(js_name = getBarSpacing)]
    pub fn get_bar_spacing(&self) -> f64 {
        self.state.viewport.bar_spacing_extra
    }

    /// Get all tools as JSON
    #[wasm_bindgen(js_name = getTools)]
    pub fn get_tools(&self) -> String {
        // Return array of tool JSON strings
        let tools: Vec<String> = self
            .state
            .tool_manager
            .tools()
            .iter()
            .filter_map(|tool| tool.to_json().ok())
            .collect();

        format!("[{}]", tools.join(","))
    }

    /// Select drawing at canvas position. If additive is true, toggles membership.
    #[wasm_bindgen(js_name = selectDrawingAt)]
    pub fn select_drawing_at(&mut self, x: f64, y: f64, additive: bool) -> bool {
        let hit_id = self
            .state
            .tool_manager
            .hit_test(x, y, &self.state.viewport)
            .map(|id| id.to_string());

        let Some(id) = hit_id else {
            if !additive {
                self.state.selected_tools.clear();
                self.state.mark_dirty();
            }
            return false;
        };

        if additive {
            if let Some(pos) = self
                .state
                .selected_tools
                .iter()
                .position(|selected| selected == &id)
            {
                self.state.selected_tools.remove(pos);
            } else {
                self.state.selected_tools.push(id);
            }
        } else {
            self.state.selected_tools = vec![id];
        }
        self.state.mark_dirty();
        true
    }

    /// Select all drawings whose nodes are fully inside a screen-space rectangle.
    #[wasm_bindgen(js_name = selectDrawingsInRect)]
    pub fn select_drawings_in_rect(
        &mut self,
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
        additive: bool,
    ) -> String {
        let left = x1.min(x2);
        let right = x1.max(x2);
        let top = y1.min(y2);
        let bottom = y1.max(y2);

        let mut selected = if additive {
            self.state.selected_tools.clone()
        } else {
            Vec::new()
        };

        for tool in self.state.tool_manager.tools() {
            if !tool.is_complete() || tool.nodes().is_empty() {
                continue;
            }
            let inside = tool.nodes().iter().all(|node| {
                let x = self.state.viewport.time_to_x(node.time);
                let y = self.state.viewport.price_to_y(node.price);
                x >= left && x <= right && y >= top && y <= bottom
            });
            if inside && !selected.iter().any(|id| id == tool.id()) {
                selected.push(tool.id().to_string());
            }
        }

        self.state.selected_tools = selected;
        self.state.mark_dirty();
        self.get_selected_tools()
    }

    /// Start bulk-dragging selected drawings from a canvas position.
    #[wasm_bindgen(js_name = startSelectedDrawingsDrag)]
    pub fn start_selected_tools_drag(&mut self, x: f64, y: f64) -> bool {
        if self.state.selected_tools.is_empty() {
            return false;
        }
        self._push_undo();
        self.drawing_drag_anchor = Some((
            self.state.viewport.x_to_time(x),
            self.state.viewport.y_to_price(y),
        ));
        true
    }

    /// Move all selected drawings to follow the current canvas position.
    #[wasm_bindgen(js_name = dragSelectedDrawingsTo)]
    pub fn drag_selected_tools_to(&mut self, x: f64, y: f64) {
        let Some((last_time, last_price)) = self.drawing_drag_anchor else {
            return;
        };
        let next_time = self.state.viewport.x_to_time(x);
        let next_price = self.state.viewport.y_to_price(y);
        let dt = next_time - last_time;
        let dp = next_price - last_price;
        self.state
            .tool_manager
            .move_many(&self.state.selected_tools, dt, dp);
        self.drawing_drag_anchor = Some((next_time, next_price));
        self.state.mark_dirty();
    }

    /// End a bulk drawing drag.
    #[wasm_bindgen(js_name = endSelectedDrawingsDrag)]
    pub fn end_selected_tools_drag(&mut self) {
        if self.drawing_drag_anchor.take().is_some() {
            self.state.tool_input.bump();
        }
    }

    /// Delete all selected drawings as one undoable operation.
    #[wasm_bindgen(js_name = deleteSelectedDrawings)]
    pub fn delete_selected_tools(&mut self) -> usize {
        if self.state.selected_tools.is_empty() {
            return 0;
        }
        self._push_undo();
        let deleted = self
            .state
            .tool_manager
            .remove_many(&self.state.selected_tools);
        self.state.selected_tools.clear();
        self.state.mark_dirty();
        deleted
    }

    /// Return selected drawing IDs as JSON.
    #[wasm_bindgen(js_name = getSelectedDrawings)]
    pub fn get_selected_tools(&self) -> String {
        serde_json::to_string(&self.state.selected_tools).unwrap_or_else(|_| "[]".to_string())
    }

    /// Legt eine Indikator-Instanz an und gibt ihre ID zurück — auch für ein Overlay auf dem
    /// Preischart, das kein eigenes Pane hat (`indicatorHasOwnPane` unterscheidet).
    ///
    /// Jeder Aufruf ist eine neue Instanz: die erste heißt `pane-{name}`, weitere
    /// `pane-{name}-2`, `pane-{name}-3`, …
    #[wasm_bindgen(js_name = addIndicatorPane)]
    pub fn add_indicator_pane(
        &mut self,
        indicator_id: &str,
        params_json: &str,
    ) -> Result<String, JsValue> {
        self.add_indicator_instance(indicator_id, params_json, "")
    }

    /// Wie `addIndicatorPane`, mit eigener ID. Gibt es die ID schon, wird diese Instanz
    /// ersetzt (Höhe bleibt); eine leere ID vergibt automatisch.
    #[wasm_bindgen(js_name = addIndicatorInstance)]
    pub fn add_indicator_instance(
        &mut self,
        indicator_id: &str,
        params_json: &str,
        id: &str,
    ) -> Result<String, JsValue> {
        let params = parse_params(params_json)?;
        let id = id.trim();

        if let Some(pane) = self
            .indicator_panes
            .iter_mut()
            .find(|pane| !id.is_empty() && pane.pane_id == id)
        {
            // Geänderte Parameter heißen: neue Instanz. Ein inkrementeller Zustand
            // darf nicht mit halb alten Parametern weiterlaufen.
            let mut fresh = IndicatorPane::new(id, indicator_id, params, pane.height_fraction)
                .map_err(|e| JsValue::from_str(&e))?;
            // Sichtbarkeit und Farbplatz gehören zur Instanz, nicht zu den Parametern.
            fresh.hidden = pane.hidden;
            fresh.color_slot = pane.color_slot;
            *pane = fresh;
            self.state.mark_dirty();
            return Ok(id.to_string());
        }

        let pane_id = if id.is_empty() {
            next_pane_id(&self.indicator_panes, indicator_id)
        } else {
            id.to_string()
        };
        let mut pane =
            IndicatorPane::new(pane_id.clone(), indicator_id, params, DEFAULT_PANE_FRACTION)
                .map_err(|e| JsValue::from_str(&e))?;
        assign_color_slot(&self.indicator_panes, &mut pane);
        self.indicator_panes.push(pane);
        self.normalize_indicator_panes();
        self.state.mark_dirty();
        Ok(pane_id)
    }

    /// Zeichnet die Artefakte der aktiven Indikatoren mit — Zonen, Pivots, Profile.
    ///
    /// Sie fallen bei der Berechnung ohnehin an; ohne dieses Flag werden sie verworfen.
    #[wasm_bindgen(js_name = setIndicatorArtifactsEnabled)]
    pub fn set_indicator_artifacts_enabled(&mut self, enabled: bool) {
        self.draw_indicator_artifacts = enabled;
        self.state.mark_dirty();
    }

    /// Legt eine von außen gebaute Chartkit-Szene über den Chart.
    ///
    /// Erwartet das JSON einer `kestrel_chartkit::viz::scene::Scene`. Ein leerer
    /// String entfernt sie wieder.
    #[wasm_bindgen(js_name = setScene)]
    pub fn set_scene(&mut self, scene_json: &str) -> Result<(), JsValue> {
        let trimmed = scene_json.trim();
        self.scene = if trimmed.is_empty() {
            None
        } else {
            Some(
                serde_json::from_str(trimmed)
                    .map_err(|e| JsValue::from_str(&format!("Ungültige Szene: {e}")))?,
            )
        };
        self.state.mark_dirty();
        Ok(())
    }

    // ========== Replay ==========

    /// Beginnt ein Replay bei der Bar, die `from_time` (Sekunden) enthält: der Chart kennt
    /// danach nur die Kerzen bis dorthin, die Serie liegt beiseite. Wirft, wenn es bis
    /// `from_time` keine Kerze gibt. Neue Daten (`setCandles`, `appendCandles`, `addCandle`,
    /// `updateRunningCandle`) beenden ein Replay.
    #[wasm_bindgen(js_name = replayStart)]
    pub fn replay_start(&mut self, from_time: i64) -> Result<(), JsValue> {
        self.state
            .replay_start(Seconds::new(from_time))
            .map_err(|e| JsValue::from_str(&e))
    }

    /// Zeigt `n` Bars mehr; `true`, wenn sich etwas bewegt hat (am Ende nicht).
    #[wasm_bindgen(js_name = replayStep)]
    pub fn replay_step(&mut self, n: u32) -> Result<bool, JsValue> {
        self.state
            .replay_step(n as usize)
            .map_err(|e| JsValue::from_str(&e))
    }

    /// Nimmt `n` Bars zurück (mindestens eine bleibt); die Indikatoren bauen sich neu auf.
    #[wasm_bindgen(js_name = replayBack)]
    pub fn replay_back(&mut self, n: u32) -> Result<bool, JsValue> {
        self.state
            .replay_back(n as usize)
            .map_err(|e| JsValue::from_str(&e))
    }

    /// Beendet das Replay: ganze Serie und frühere Ansicht kommen zurück.
    #[wasm_bindgen(js_name = replayStop)]
    pub fn replay_stop(&mut self) {
        self.state.replay_stop();
    }

    /// `{ active, index, time, total }` als JSON.
    #[wasm_bindgen(js_name = getReplayState)]
    pub fn get_replay_state(&self) -> String {
        serde_json::to_string(&self.state.replay_info()).unwrap_or_else(|_| "{}".to_string())
    }

    /// Zähler der Replay-Änderungen — die Hülle vergleicht ihn für `onReplay`.
    #[wasm_bindgen(js_name = getReplayRevision)]
    pub fn get_replay_revision(&self) -> u32 {
        self.state.replay_revision()
    }

    // ========== Marker und Preislinien ==========

    /// Ersetzt alle Marker. JSON-Array aus `{ time, position, shape, color, text?, id? }`:
    /// `position` ist `above`, `below` oder `at`, `shape` `arrowUp`, `arrowDown`, `circle`
    /// oder `square`, `color` ein Hexwert (`#rrggbb[aa]`), `time` in Sekunden — der Marker
    /// sitzt an der Bar, die diese Zeit enthält. Bei Fehlern bleibt alles, wie es war.
    #[wasm_bindgen(js_name = setMarkers)]
    pub fn set_markers(&mut self, markers_json: &str) -> Result<(), JsValue> {
        let markers: Vec<kestrel_loom::core::Marker> = serde_json::from_str(markers_json)
            .map_err(|e| JsValue::from_str(&format!("Ungültige Marker: {e}")))?;
        self.state.set_markers(markers);
        Ok(())
    }

    /// Entfernt alle Marker.
    #[wasm_bindgen(js_name = clearMarkers)]
    pub fn clear_markers(&mut self) {
        self.state.clear_markers();
    }

    /// Alle Marker als JSON-Array.
    #[wasm_bindgen(js_name = getMarkers)]
    pub fn get_markers(&self) -> String {
        serde_json::to_string(&self.state.markers).unwrap_or_else(|_| "[]".to_string())
    }

    /// Die Marker unter dem Punkt `(x, y)` als JSON-Array — für Hinweise unter dem Zeiger.
    #[wasm_bindgen(js_name = markersAt)]
    pub fn markers_at(&self, x: f64, y: f64) -> String {
        serde_json::to_string(&self.state.markers_at(x, y)).unwrap_or_else(|_| "[]".to_string())
    }

    // ========== Erklärungsebene: Regime und Score-Streifen ==========

    /// Ersetzt alle Regime-Bänder. JSON-Array aus `{ from, to, kind, color?, label? }`:
    /// `from`/`to` in Sekunden (`to` ausschließlich; Teilbars rasten auf die Bars ein, die
    /// sie enthalten), `kind` `trend-up`, `trend-down`, `range`, `volatile` oder ein eigener
    /// Name, `color` ein Hexwert — ohne Alphawert mit 14 % Deckkraft. Bei Fehlern bleibt
    /// alles, wie es war.
    #[wasm_bindgen(js_name = setRegime)]
    pub fn set_regime(&mut self, bands_json: &str) -> Result<(), JsValue> {
        let bands: Vec<kestrel_loom::core::RegimeBand> = serde_json::from_str(bands_json)
            .map_err(|e| JsValue::from_str(&format!("Ungültiges Regime: {e}")))?;
        self.state
            .set_regime(bands)
            .map_err(|e| JsValue::from_str(&e))
    }

    /// Entfernt alle Regime-Bänder.
    #[wasm_bindgen(js_name = clearRegime)]
    pub fn clear_regime(&mut self) {
        self.state.clear_regime();
    }

    /// Alle Regime-Bänder als JSON-Array.
    #[wasm_bindgen(js_name = getRegime)]
    pub fn get_regime(&self) -> String {
        serde_json::to_string(&self.state.regime).unwrap_or_else(|_| "[]".to_string())
    }

    /// Leitet die Bänder aus dem Zustand (`state`) eines Chartkit-Indikators ab und setzt
    /// sie. `params_json`: `{ "name": zahl }`; `mapping_json`: `{ "zustand": "art" }` oder
    /// `{ "zustand": { kind, color?, label? } }` — leer gilt für `market_state_chain` die
    /// Standardzuordnung. Gibt die gesetzten Bänder als JSON zurück. Eine Momentaufnahme der
    /// jetzigen Kerzen.
    #[wasm_bindgen(js_name = setRegimeFromIndicator)]
    pub fn set_regime_from_indicator(
        &mut self,
        name: &str,
        params_json: &str,
        mapping_json: &str,
    ) -> Result<String, JsValue> {
        let params = parse_params(params_json)?;
        let trimmed = mapping_json.trim();
        let mapping: HashMap<String, kestrel_loom::core::RegimeTarget> = if trimmed.is_empty() {
            HashMap::new()
        } else {
            serde_json::from_str(trimmed)
                .map_err(|e| JsValue::from_str(&format!("Ungültige Zuordnung: {e}")))?
        };
        let bands = kestrel_loom::core::regime_bands_from_indicator(
            name,
            &params,
            self.state.candles(),
            self.state.timeframe.duration_secs(),
            &mapping,
        )
        .map_err(|e| JsValue::from_str(&e))?;
        self.state
            .set_regime(bands)
            .map_err(|e| JsValue::from_str(&e))?;
        Ok(self.get_regime())
    }

    /// Setzt den Score-Streifen. JSON `{ values: [{ time, value }], min, max, colors?,
    /// height? }`: ein Wert je Bar (die Bar, die `time` enthält; bei mehreren gilt der
    /// letzte), `colors` `[niedrig, Mitte, hoch]` als Hex (sonst Bär-/Bull-Farbe der
    /// Palette), `height` in Pixeln (4–40, Standard 12). Bei Fehlern bleibt alles, wie es war.
    #[wasm_bindgen(js_name = setScoreStrip)]
    pub fn set_score_strip(&mut self, strip_json: &str) -> Result<(), JsValue> {
        let strip: kestrel_loom::core::ScoreStrip = serde_json::from_str(strip_json)
            .map_err(|e| JsValue::from_str(&format!("Ungültiger Score-Streifen: {e}")))?;
        self.state
            .set_score_strip(Some(strip))
            .map_err(|e| JsValue::from_str(&e))
    }

    /// Entfernt den Score-Streifen.
    #[wasm_bindgen(js_name = clearScoreStrip)]
    pub fn clear_score_strip(&mut self) {
        // Ohne Streifen gibt es nichts zu prüfen, `None` ist nie ein Fehler.
        let _ = self.state.set_score_strip(None);
    }

    /// Der Score-Streifen als JSON oder `null`.
    #[wasm_bindgen(js_name = getScoreStrip)]
    pub fn get_score_strip(&self) -> String {
        serde_json::to_string(&self.state.score_strip).unwrap_or_else(|_| "null".to_string())
    }

    /// Wert des Streifens an der Bar, die `time` enthält:
    /// `{ time, value, color, min, max }` oder `null`.
    #[wasm_bindgen(js_name = scoreAt)]
    pub fn score_at(&self, time: i64) -> String {
        score_json(&self.state, Seconds(time))
            .map_or_else(|| "null".to_string(), |value| value.to_string())
    }

    // ========== Höherer Zeitrahmen ==========

    /// Setzt die Überlagerung eines höheren Zeitrahmens. JSON `{ timeframe, style?,
    /// levels?, color? }`: `timeframe` (`"1h"`, `"4h"`, `"1d"`, `"1w"`, `"1M"` …) muss höher
    /// sein als der des Charts; `style` `boxes` (Standard) oder `outline`; `levels` eine
    /// Auswahl aus `prevHigh`, `prevLow`, `prevClose`, `open` (waagrechte Marken ab dem
    /// laufenden Abschnitt); `color` ein Hexwert für alles. Die Abschnitte entstehen aus den
    /// Kerzen des Charts, nach der Zeitzone des Charts; der laufende ist unvollständig und
    /// wächst mit neuen Bars mit. Bei Fehlern bleibt alles, wie es war.
    #[wasm_bindgen(js_name = setHtf)]
    pub fn set_htf(&mut self, htf_json: &str) -> Result<(), JsValue> {
        let overlay: kestrel_loom::core::HtfOverlay = serde_json::from_str(htf_json)
            .map_err(|e| JsValue::from_str(&format!("Ungültiger höherer Zeitrahmen: {e}")))?;
        self.state
            .set_htf(Some(overlay))
            .map_err(|e| JsValue::from_str(&e))
    }

    /// Entfernt die Überlagerung des höheren Zeitrahmens.
    #[wasm_bindgen(js_name = clearHtf)]
    pub fn clear_htf(&mut self) {
        let _ = self.state.set_htf(None);
    }

    /// Die Überlagerung als JSON oder `null`.
    #[wasm_bindgen(js_name = getHtf)]
    pub fn get_htf(&self) -> String {
        serde_json::to_string(&self.state.htf()).unwrap_or_else(|_| "null".to_string())
    }

    // ========== Verknüpfte Charts ==========

    /// Zeigt das Fadenkreuz eines verknüpften Charts: eine senkrechte Linie auf der Bar, die
    /// `time` (Sekunden) enthält, ohne Preis- und Zeitmarke. Ohne Zeit (`undefined`) ist
    /// sie weg. Ein eigenes, sichtbares Fadenkreuz hat Vorrang.
    #[wasm_bindgen(js_name = setCrosshairTime)]
    pub fn set_crosshair_time(&mut self, time: Option<i64>) {
        self.state.set_crosshair_time(time.map(Seconds));
    }

    /// Das sichtbare Zeitfenster als `[Beginn, Ende]` in Sekunden — billig genug für jeden
    /// Frame, anders als `getViewportInfo`.
    #[wasm_bindgen(js_name = getVisibleTimeRange)]
    pub fn get_visible_time_range(&self) -> Vec<i64> {
        let range = self.state.viewport.time_range();
        vec![range.start.0, range.end.0]
    }

    /// Setzt das sichtbare Zeitfenster (Sekunden); die Preisachse folgt beim Zeichnen.
    #[wasm_bindgen(js_name = setVisibleTimeRange)]
    pub fn set_visible_time_range(&mut self, start: i64, end: i64) {
        self.state
            .viewport
            .set_time_range(kestrel_loom::core::TimeRange {
                start: Seconds(start),
                end: Seconds(end),
            });
        self.state.mark_dirty();
    }

    /// Ersetzt alle Preislinien. JSON-Array aus `{ id, price, color, style?, width?, label?,
    /// axisLabel?, draggable? }`: `style` ist `solid` (Standard), `dashed` oder `dotted`,
    /// `axisLabel` (Standard `true`) die Marke an der Preisachse, `draggable` erlaubt das
    /// senkrechte Ziehen mit der Maus. Preislinien gehen nicht in die Auto-Skalierung ein.
    /// Bei Fehlern (doppelte oder fehlende `id`, Preis keine Zahl) bleibt alles, wie es war.
    #[wasm_bindgen(js_name = setPriceLines)]
    pub fn set_price_lines(&mut self, lines_json: &str) -> Result<(), JsValue> {
        let lines: Vec<kestrel_loom::core::PriceLine> = serde_json::from_str(lines_json)
            .map_err(|e| JsValue::from_str(&format!("Ungültige Preislinien: {e}")))?;
        self.state
            .set_price_lines(lines)
            .map_err(|e| JsValue::from_str(&e))
    }

    /// Ändert einzelne Felder einer Preislinie (`patch_json` ist ein Objekt mit den
    /// Feldern, `null` nimmt `label` weg). Gibt `false`, wenn es die `id` nicht gibt.
    #[wasm_bindgen(js_name = updatePriceLine)]
    pub fn update_price_line(&mut self, id: &str, patch_json: &str) -> Result<bool, JsValue> {
        let patch: serde_json::Value = serde_json::from_str(patch_json)
            .map_err(|e| JsValue::from_str(&format!("Ungültige Änderung: {e}")))?;
        self.state
            .update_price_line(id, &patch)
            .map_err(|e| JsValue::from_str(&e))
    }

    /// Entfernt eine Preislinie. Gibt `false`, wenn es die `id` nicht gibt.
    #[wasm_bindgen(js_name = removePriceLine)]
    pub fn remove_price_line(&mut self, id: &str) -> bool {
        self.state.remove_price_line(id)
    }

    /// Entfernt alle Preislinien.
    #[wasm_bindgen(js_name = clearPriceLines)]
    pub fn clear_price_lines(&mut self) {
        self.state.clear_price_lines();
    }

    /// Alle Preislinien als JSON-Array, mit den Preisen, auf die sie gezogen wurden.
    #[wasm_bindgen(js_name = getPriceLines)]
    pub fn get_price_lines(&self) -> String {
        serde_json::to_string(&self.state.price_lines).unwrap_or_else(|_| "[]".to_string())
    }

    /// Holt die Meldungen über gezogene Preislinien ab (`[{ id, price, phase }]`, `phase` ist
    /// `move` oder `end`) und leert die Liste. Zwei unabgeholte Bewegungen derselben Linie
    /// sind eine.
    #[wasm_bindgen(js_name = takePriceLineEvents)]
    pub fn take_price_line_events(&mut self) -> String {
        serde_json::to_string(&self.state.take_price_line_events())
            .unwrap_or_else(|_| "[]".to_string())
    }

    /// Namen aller Indikatoren, die `kestrel-chartkit` kennt, als JSON-Array.
    #[wasm_bindgen(js_name = availableIndicators)]
    pub fn available_indicators() -> String {
        serde_json::to_string(&kestrel_loom::core::IndicatorSeries::available())
            .unwrap_or_else(|_| "[]".to_string())
    }

    /// Der Indikatorkatalog als JSON: `[{ name, family, description, placement,
    /// params: [{ name, meaning, default, min, max, integer }] }]` — für Auswahllisten
    /// mit Gruppen, Beschreibung und Parametern.
    #[wasm_bindgen(js_name = indicatorCatalog)]
    pub fn indicator_catalog() -> String {
        serde_json::to_string(&kestrel_loom::core::indicator_catalog())
            .unwrap_or_else(|_| "[]".to_string())
    }

    /// Bekommt der Indikator ein eigenes Pane (`true`) oder liegt er auf dem
    /// Preischart (`false`)? Damit lässt sich die Chart-Höhe vor dem Anlegen festlegen.
    #[wasm_bindgen(js_name = indicatorHasOwnPane)]
    pub fn indicator_has_own_pane(name: &str) -> bool {
        kestrel_loom::core::placement_for(name) == kestrel_loom::core::IndicatorPlacement::Pane
    }

    /// Entfernt eine Indikator-Instanz über ihre ID. Passt keine ID, gilt der Name als
    /// Fallback und entfernt alle Instanzen dieses Indikators.
    #[wasm_bindgen(js_name = removePane)]
    pub fn remove_pane(&mut self, pane_id: &str) -> bool {
        let before = self.indicator_panes.len();
        let by_id = self.indicator_panes.iter().any(|p| p.pane_id == pane_id);
        self.indicator_panes.retain(|pane| {
            if by_id {
                pane.pane_id != pane_id
            } else {
                pane.indicator_id != pane_id
            }
        });
        let changed = before != self.indicator_panes.len();
        if changed {
            self.normalize_indicator_panes();
            self.state.mark_dirty();
        }
        changed
    }

    /// Blendet eine Indikator-Instanz aus oder ein. Ausgeblendet wird sie nicht gezeichnet,
    /// belegt keine Höhe, zählt nicht für die Autoskalierung und fehlt in den Werten und der
    /// Beschreibung; ihre Werte rechnen weiter. Gibt `false` zurück, wenn es die ID nicht gibt.
    #[wasm_bindgen(js_name = setIndicatorVisible)]
    pub fn set_indicator_visible(&mut self, pane_id: &str, visible: bool) -> bool {
        let Some(pane) = self
            .indicator_panes
            .iter_mut()
            .find(|pane| pane.pane_id == pane_id)
        else {
            return false;
        };
        pane.hidden = !visible;
        self.normalize_indicator_panes();
        self.state.mark_dirty();
        true
    }

    /// Deckkraft der Linien einer Instanz (0–1) zum Ein- und Ausblenden; Titel, Achse und
    /// Skala bleiben. `true`, wenn es die ID gibt.
    #[wasm_bindgen(js_name = setIndicatorOpacity)]
    pub fn set_indicator_opacity(&mut self, pane_id: &str, opacity: f32) -> bool {
        let Some(pane) = self
            .indicator_panes
            .iter_mut()
            .find(|pane| pane.pane_id == pane_id)
        else {
            return false;
        };
        pane.opacity = if opacity.is_finite() {
            opacity.clamp(0.0, 1.0)
        } else {
            1.0
        };
        self.state.mark_dirty();
        true
    }

    /// Verschiebt eine Instanz an die Stelle `to_index` der Liste aus `getIndicatorLines`
    /// (0 = erste; zu große Werte meinen das Ende). Bei Overlays ist die Reihenfolge die
    /// Zeichenreihenfolge (später = oben), bei eigenen Panes die senkrechte. Farben bleiben.
    /// Gibt `false` zurück, wenn es die ID nicht gibt.
    #[wasm_bindgen(js_name = moveIndicator)]
    pub fn move_indicator(&mut self, pane_id: &str, to_index: usize) -> bool {
        let Some(from) = self
            .indicator_panes
            .iter()
            .position(|pane| pane.pane_id == pane_id)
        else {
            return false;
        };
        let pane = self.indicator_panes.remove(from);
        let to = to_index.min(self.indicator_panes.len());
        self.indicator_panes.insert(to, pane);
        self.state.mark_dirty();
        true
    }

    /// Set one pane height fraction, then normalize all panes.
    #[wasm_bindgen(js_name = setPaneHeightFraction)]
    pub fn set_pane_height_fraction(&mut self, pane_id: &str, fraction: f64) {
        let by_id = self.indicator_panes.iter().any(|p| p.pane_id == pane_id);
        if let Some(pane) = self.indicator_panes.iter_mut().find(|pane| {
            if by_id {
                pane.pane_id == pane_id
            } else {
                pane.indicator_id == pane_id
            }
        }) {
            pane.height_fraction = fraction.clamp(0.14, 0.5);
            self.normalize_indicator_panes();
            self.state.mark_dirty();
        }
    }

    /// Return pane layout as JSON with main + indicator fractions.
    #[wasm_bindgen(js_name = getPaneLayout)]
    pub fn get_pane_layout(&self) -> String {
        serde_json::to_string(&self.pane_layout_json()).unwrap_or_else(|_| "[]".to_string())
    }

    /// Alle Indikatoren mit ihren Linien und deren Farbe im aktuellen Theme, als JSON:
    /// `[{ id, indicatorId, placement: "overlay" | "pane", visible, lines: [{ label, kind, color }] }]`
    /// in der aktuellen Reihenfolge (`moveIndicator`).
    ///
    /// Für Legenden außerhalb des Charts. Rechnet zuvor die Kerzen ein, die noch kein Frame
    /// gesehen hat; eine Linie erscheint, sobald sie einen Wert hat.
    #[wasm_bindgen(js_name = getIndicatorLines)]
    pub fn get_indicator_lines(&mut self) -> String {
        update_indicator_panes(&mut self.indicator_panes, self.state.candles());
        let list: Vec<serde_json::Value> = self
            .indicator_panes
            .iter()
            .map(|pane| {
                let lines: Vec<serde_json::Value> = pane
                    .line_colors(&self.state, &self.indicator_panes)
                    .into_iter()
                    .map(|(label, kind, color)| {
                        serde_json::json!({ "label": label, "kind": kind.as_str(), "color": color.to_css() })
                    })
                    .collect();
                serde_json::json!({
                    "id": pane.pane_id,
                    "indicatorId": pane.indicator_id,
                    "placement": if pane.placement() == kestrel_loom::core::IndicatorPlacement::Pane { "pane" } else { "overlay" },
                    "visible": pane.is_visible(),
                    "lines": lines,
                })
            })
            .collect();
        serde_json::to_string(&list).unwrap_or_else(|_| "[]".to_string())
    }

    /// Die Indikatorwerte an einer Bar als JSON:
    /// `{ time, crosshair, bar: { open, high, low, close, volume } | null,
    ///    indicators: [{ id, indicatorId, params, values: [{ label, value, color, kind }] }],
    ///    scoreStrip: { time, value, color, min, max } | null, regime: RegimeBand | null }`.
    ///
    /// Ohne `time` gilt die Bar unter dem Fadenkreuz, ohne Fadenkreuz auf dem Chart die letzte
    /// (`crosshair` sagt, welcher Fall es war). Mit `time` die nächstliegende Bar. Die Werte
    /// sind die gezeichneten Reihen in den gezeichneten Farben; eine Linie ohne Wert an dieser
    /// Bar hat `null`.
    #[wasm_bindgen(js_name = getValuesAt)]
    pub fn get_values_at(&mut self, time: Option<i64>) -> String {
        update_indicator_panes(&mut self.indicator_panes, self.state.candles());
        let Some((candle, crosshair)) = self.state.bar_for_values(time.map(Seconds)) else {
            return serde_json::json!({
                "time": null, "crosshair": false, "bar": null, "indicators": [],
            })
            .to_string();
        };
        let indicators: Vec<serde_json::Value> = self
            .indicator_panes
            .iter()
            .filter(|pane| pane.is_visible())
            .map(|pane| {
                let values: Vec<serde_json::Value> = pane
                    .values_at(&self.state, &self.indicator_panes, candle.time)
                    .into_iter()
                    .map(|v| {
                        serde_json::json!({
                            "label": v.label,
                            "value": v.value,
                            "color": v.color.to_css(),
                            "kind": v.kind.as_str(),
                        })
                    })
                    .collect();
                serde_json::json!({
                    "id": pane.pane_id,
                    "indicatorId": pane.indicator_id,
                    "params": pane.series.params(),
                    "values": values,
                })
            })
            .collect();
        serde_json::json!({
            "time": candle.time.0,
            "crosshair": crosshair,
            "bar": {
                "open": candle.o, "high": candle.h, "low": candle.l,
                "close": candle.c, "volume": candle.v,
            },
            "indicators": indicators,
            "scoreStrip": score_json(&self.state, candle.time),
            "regime": self.state.regime_at(candle.time),
        })
        .to_string()
    }

    /// Zeit der Bar unter dem Fadenkreuz, `undefined` wenn es nicht auf einer Bar steht.
    /// Billig genug, um bei jeder Mausbewegung zu fragen, ob sich die Bar geändert hat.
    #[wasm_bindgen(js_name = getCrosshairBarTime)]
    pub fn get_crosshair_bar_time(&self) -> Option<i64> {
        match self.state.bar_for_values(None) {
            Some((candle, true)) => Some(candle.time.0),
            _ => None,
        }
    }

    fn normalize_indicator_panes(&mut self) {
        normalize_pane_heights(&mut self.indicator_panes);
    }

    fn pane_layout_json(&self) -> Vec<serde_json::Value> {
        let indicator_total = pane_height_total(&self.indicator_panes);
        // Der Score-Streifen nimmt seine feste Höhe vom Preischart und steht zwischen ihm
        // und den Indikator-Panes; seine Höhe in Pixeln steht als Anteil im Layout.
        let strip_fraction = self.state.score_strip.as_ref().map_or(0.0, |strip| {
            strip.height / f64::from(self.state.viewport.dimensions.height).max(1.0)
        });
        let mut panes = vec![serde_json::json!({
            "id": "main",
            "indicatorId": "price",
            "heightFraction": ((1.0 - indicator_total).max(0.38) - strip_fraction).max(0.0),
        })];
        if let Some(strip) = &self.state.score_strip {
            panes.push(serde_json::json!({
                "id": "score-strip",
                "indicatorId": "score",
                "heightFraction": strip_fraction,
                "heightPx": strip.height,
                "fixed": true,
            }));
        }
        panes.extend(
            self.indicator_panes
                .iter()
                .filter(|pane| pane.has_own_pane())
                .map(|pane| {
                    serde_json::json!({
                        "id": pane.pane_id,
                        "indicatorId": pane.indicator_id,
                        "heightFraction": pane.height_fraction,
                    })
                }),
        );
        panes
    }

    // ========== Price Scale Interaction API ==========

    /// Start price scaling - user pressed mouse on price axis
    #[wasm_bindgen(js_name = startPriceScale)]
    pub fn start_price_scale(&mut self, y: f64) -> Result<(), JsValue> {
        use kestrel_loom::core::InteractionState;

        // Capture inverted Y and snapshot price range
        let start_y = self.state.viewport.start_price_scale(y);
        let initial_price_range = self.state.viewport.price;

        self.state.interaction = InteractionState::ScalingPrice {
            start_y,
            initial_price_range,
        };

        Ok(())
    }

    /// Apply price scaling - user is dragging on price axis
    #[wasm_bindgen(js_name = scalePriceTo)]
    pub fn scale_price_to(&mut self, y: f64) -> Result<(), JsValue> {
        use kestrel_loom::core::InteractionState;

        // Only apply if we're in scaling mode
        if let InteractionState::ScalingPrice {
            start_y,
            ref initial_price_range,
        } = self.state.interaction
        {
            self.state
                .viewport
                .apply_price_scale(start_y, y, initial_price_range);
            // Von Hand skaliert: die Auto-Skalierung zöge es sonst im nächsten Frame zurück.
            self.state.viewport.price_locked = true;
            self.state.mark_dirty();
        }

        Ok(())
    }

    /// End price scaling - user released mouse
    #[wasm_bindgen(js_name = endPriceScale)]
    pub fn end_price_scale(&mut self) -> Result<(), JsValue> {
        use kestrel_loom::core::InteractionState;

        self.state.interaction = InteractionState::Idle;
        Ok(())
    }

    /// Reset price scale to auto-fit data (double-click): löst die Sperre und
    /// schaltet damit die Auto-Skalierung auf den sichtbaren Ausschnitt wieder ein.
    #[wasm_bindgen(js_name = resetPriceScale)]
    pub fn reset_price_scale(&mut self) -> Result<(), JsValue> {
        self.state.viewport.price_locked = false;
        self.state.fit_price_to_visible();
        self.state.mark_dirty();
        Ok(())
    }

    /// Start time scaling - user clicked on time axis
    #[wasm_bindgen(js_name = startTimeScale)]
    pub fn start_time_scale(&mut self, x: f64) -> Result<(), JsValue> {
        use kestrel_loom::core::InteractionState;

        // Capture X and snapshot the visible bar range
        let start_x = self.state.viewport.start_time_scale(x);
        let initial_bars = self.state.viewport.bars();

        self.state.interaction = InteractionState::ScalingTime {
            start_x,
            initial_bars,
        };

        Ok(())
    }

    /// Apply time scaling - user is dragging on time axis
    #[wasm_bindgen(js_name = scaleTimeTo)]
    pub fn scale_time_to(&mut self, x: f64) -> Result<(), JsValue> {
        use kestrel_loom::core::InteractionState;

        // Only apply if we're in scaling mode
        if let InteractionState::ScalingTime {
            start_x,
            ref initial_bars,
        } = self.state.interaction
        {
            self.state
                .viewport
                .apply_time_scale(start_x, x, initial_bars);
            self.state.mark_dirty();
        }

        Ok(())
    }

    /// End time scaling - user released mouse
    #[wasm_bindgen(js_name = endTimeScale)]
    pub fn end_time_scale(&mut self) -> Result<(), JsValue> {
        use kestrel_loom::core::InteractionState;

        self.state.interaction = InteractionState::Idle;
        Ok(())
    }

    /// Bildschirm-x eines Zeitstempels — nach Bar-Index positioniert.
    ///
    /// Für Einbindungen, die eigene Marker über den Chart legen: sie müssen
    /// dieselbe Achse benutzen, und die lässt sich von außen nicht nachrechnen.
    #[wasm_bindgen(js_name = timeToX)]
    pub fn time_to_x(&self, time: i64) -> f64 {
        self.state.viewport.time_to_x(Seconds::new(time))
    }

    /// Zeitstempel an einer Bildschirmposition.
    #[wasm_bindgen(js_name = xToTime)]
    pub fn x_to_time(&self, x: f64) -> i64 {
        self.state.viewport.x_to_time(x).get()
    }

    /// Leerraum rechts vom letzten Bar, in Bars.
    #[wasm_bindgen(js_name = getRightOffset)]
    pub fn get_right_offset(&self) -> f64 {
        self.state.viewport.right_offset()
    }

    /// Setzt den Leerraum rechts vom letzten Bar, ohne den Zoom zu ändern.
    #[wasm_bindgen(js_name = setRightOffset)]
    pub fn set_right_offset(&mut self, bars: f64) {
        self.state.viewport.set_right_offset(bars);
        self.state.mark_dirty();
    }

    /// Reset time scale to fit all data (double-click)
    #[wasm_bindgen(js_name = resetTimeScale)]
    pub fn reset_time_scale(&mut self) -> Result<(), JsValue> {
        // Re-fit to all candle data — in Bars, nicht in Zeit: über eine
        // Handelspause hinweg zählt eine Zeitspanne Bars mit, die es nicht gibt.
        if !self.state.candles().is_empty() {
            let count = self.state.candles().len() as f64;
            let padding = count * 0.05;
            self.state
                .viewport
                .set_bars(-0.5 - padding, count - 0.5 + padding);
            self.state.mark_dirty();
        }

        Ok(())
    }

    // ========== Ellipse Drawing Tool ==========

    /// Create an ellipse drawing tool (bounding box defined by two corner points)
    #[wasm_bindgen(js_name = createEllipse)]
    pub fn create_ellipse(
        &mut self,
        id: &str,
        t1: i64,
        p1: f64,
        t2: i64,
        p2: f64,
    ) -> Result<(), JsValue> {
        use kestrel_loom::tools::{Ellipse, ToolNode};
        self._push_undo();
        let tool = Ellipse::with_corners(
            id.to_string(),
            ToolNode {
                time: Seconds::new(t1),
                price: p1,
            },
            ToolNode {
                time: Seconds::new(t2),
                price: p2,
            },
        );
        self.state.tool_manager.add_tool(Box::new(tool));
        self.state.mark_dirty();
        Ok(())
    }

    // ========== Magnet / Snap Mode ==========

    /// Set the magnet/snap mode for drawing tool placement.
    /// `mode` must be one of: "off", "weak", "strong"
    #[wasm_bindgen(js_name = setMagnetMode)]
    pub fn set_magnet_mode(&mut self, mode: &str) -> Result<(), JsValue> {
        use kestrel_loom::core::MagnetMode;
        self.state.magnet_mode = match mode {
            "off" => MagnetMode::Off,
            "weak" => MagnetMode::Weak,
            "strong" => MagnetMode::Strong,
            _ => {
                return Err(JsValue::from_str(
                    "Invalid magnet mode. Use: off, weak, strong",
                ))
            }
        };
        Ok(())
    }

    /// Get current magnet mode as string
    #[wasm_bindgen(js_name = getMagnetMode)]
    pub fn get_magnet_mode(&self) -> String {
        use kestrel_loom::core::MagnetMode;
        match self.state.magnet_mode {
            MagnetMode::Off => "off".to_string(),
            MagnetMode::Weak => "weak".to_string(),
            MagnetMode::Strong => "strong".to_string(),
        }
    }

    /// Snap a (time, price) coordinate to the nearest OHLC point when magnet is active.
    /// Returns JSON: `{ time: i64, price: f64, snapped: bool }`
    #[wasm_bindgen(js_name = snapToCandle)]
    pub fn snap_to_candle_wasm(&self, time: i64, price: f64) -> JsValue {
        use kestrel_loom::core::MagnetMode;
        let threshold_px = 20.0;
        let time = Seconds::new(time);
        let (snapped_time, snapped_price) = match self.state.magnet_mode {
            MagnetMode::Off => (time, price),
            MagnetMode::Weak | MagnetMode::Strong => self.state.tool_manager.snap_to_candle(
                time,
                price,
                self.state.candles(),
                threshold_px,
                &self.state.viewport,
            ),
        };
        let snapped = snapped_time != time || snapped_price != price;
        let info = serde_json::json!({
            "time": snapped_time.get(),
            "price": snapped_price,
            "snapped": snapped,
        });
        JsValue::from_str(&info.to_string())
    }

    // ========== Session Markers ==========

    /// Set trading session configurations from JSON array.
    /// Each session: `{ name, open_utc: [h,m], close_utc: [h,m], color: [r,g,b,a], show_open, show_close }`
    /// Pass an empty array `[]` to clear sessions.
    /// Pass `"default"` as the string to load NYSE, London, Tokyo, Sydney presets.
    #[wasm_bindgen(js_name = setSessions)]
    pub fn set_sessions(&mut self, sessions_json: &str) -> Result<(), JsValue> {
        use kestrel_loom::core::SessionConfig;
        if sessions_json == "default" {
            self.state.options.sessions = vec![
                SessionConfig::nyse(),
                SessionConfig::london(),
                SessionConfig::tokyo(),
                SessionConfig::sydney(),
            ];
        } else {
            let sessions: Vec<SessionConfig> = serde_json::from_str(sessions_json)
                .map_err(|e| JsValue::from_str(&format!("Invalid sessions JSON: {}", e)))?;
            self.state.options.sessions = sessions;
        }
        self.state.mark_dirty();
        Ok(())
    }

    /// Show or hide session marker lines
    #[wasm_bindgen(js_name = setShowSessions)]
    pub fn set_show_sessions(&mut self, show: bool) {
        self.state.options.show_sessions = show;
        self.state.mark_dirty();
    }

    /// Zeitleiste am unteren Rand ein- oder ausblenden.
    #[wasm_bindgen(js_name = setShowScrollbar)]
    pub fn set_show_scrollbar(&mut self, show: bool) {
        self.state.options.show_scrollbar = show;
        self.state.mark_dirty();
    }

    #[wasm_bindgen(js_name = getShowScrollbar)]
    pub fn get_show_scrollbar(&self) -> bool {
        self.state.options.show_scrollbar
    }

    /// Letzten Schlusskurs als gestrichelte Linie mit Marke an der Preisachse ein- oder ausblenden.
    #[wasm_bindgen(js_name = setShowLastPrice)]
    pub fn set_show_last_price(&mut self, show: bool) {
        self.state.options.show_last_price = show;
        self.state.mark_dirty();
    }

    #[wasm_bindgen(js_name = getShowLastPrice)]
    pub fn get_show_last_price(&self) -> bool {
        self.state.options.show_last_price
    }

    // ========== Timezone ==========

    /// Set timezone offset in minutes from UTC.
    /// Examples: 60 = UTC+1, -300 = UTC-5, 540 = UTC+9, 0 = UTC
    #[wasm_bindgen(js_name = setTimezone)]
    pub fn set_timezone(&mut self, offset_minutes: i32) {
        self.state.viewport.timezone_offset_minutes = offset_minutes;
        self.state.mark_dirty();
    }

    /// Get current timezone offset in minutes
    #[wasm_bindgen(js_name = getTimezoneOffset)]
    pub fn get_timezone_offset(&self) -> i32 {
        self.state.viewport.timezone_offset_minutes
    }

    // ========== Price Scale Mode ==========

    /// Set price scale display mode.
    /// `mode` must be one of: "price", "log", "percent", "indexed"
    #[wasm_bindgen(js_name = setScaleMode)]
    pub fn set_scale_mode(&mut self, mode: &str) -> Result<(), JsValue> {
        use kestrel_loom::core::ViewportScaleMode;
        self.state.viewport.scale_mode = match mode {
            "price" => {
                self.state.viewport.log_scale = false;
                ViewportScaleMode::Price
            }
            "log" => {
                self.state.viewport.log_scale = true;
                ViewportScaleMode::Log
            }
            "percent" => {
                self.state.viewport.log_scale = false;
                // Set base price from first visible candle
                if let Some(first) = self.state.visible_candles().first() {
                    self.state.viewport.scale_base_price = first.c;
                }
                ViewportScaleMode::Percent
            }
            "indexed" => {
                self.state.viewport.log_scale = false;
                if let Some(first) = self.state.visible_candles().first() {
                    self.state.viewport.scale_base_price = first.c;
                }
                ViewportScaleMode::Indexed
            }
            _ => {
                return Err(JsValue::from_str(
                    "Invalid scale mode. Use: price, log, percent, indexed",
                ))
            }
        };
        self.state.mark_dirty();
        Ok(())
    }

    /// Get current scale mode as string
    #[wasm_bindgen(js_name = getScaleMode)]
    pub fn get_scale_mode(&self) -> String {
        use kestrel_loom::core::ViewportScaleMode;
        match self.state.viewport.scale_mode {
            ViewportScaleMode::Price => "price".to_string(),
            ViewportScaleMode::Log => "log".to_string(),
            ViewportScaleMode::Percent => "percent".to_string(),
            ViewportScaleMode::Indexed => "indexed".to_string(),
        }
    }

    // ========== Renko ==========

    /// Set candle style, including Renko with brick size.
    /// For renko: pass "renko" and provide brick_size > 0.
    #[wasm_bindgen(js_name = setRenkoBrickSize)]
    pub fn set_renko_brick_size(&mut self, brick_size: f64) -> Result<(), JsValue> {
        if brick_size <= 0.0 {
            return Err(JsValue::from_str("brick_size must be > 0"));
        }
        self.state.options.candle_style =
            kestrel_loom::primitives::CandleStyle::Renko { brick_size };
        self.state.mark_dirty();
        Ok(())
    }
}

fn parse_lang(tag: &str) -> Result<kestrel_loom::core::Lang, JsValue> {
    kestrel_loom::core::Lang::parse(tag)
        .ok_or_else(|| JsValue::from_str(&format!("Unbekannte Sprache: {tag} (en oder de)")))
}

/// Parst `{"rsi_len": 14}` in die Parameterform von `kestrel-chartkit`.
///
/// Ein leerer String und `{}` bedeuten „Standardparameter"; alles andere muss ein
/// Objekt aus Zahlen sein — stillschweigend ignorierte Parameter wären schlimmer als
/// eine Fehlermeldung.
/// `{ time, value, color, min, max }` des Score-Streifens an der Bar, die `time` enthält.
fn score_json(state: &ChartState, time: Seconds) -> Option<serde_json::Value> {
    let strip = state.score_strip.as_ref()?;
    let reading = state.score_at(time)?;
    Some(serde_json::json!({
        "time": reading.time.0,
        "value": reading.value,
        "color": reading.color.to_css(),
        "min": strip.min,
        "max": strip.max,
    }))
}

fn parse_params(params_json: &str) -> Result<HashMap<String, f64>, JsValue> {
    let trimmed = params_json.trim();
    if trimmed.is_empty() {
        return Ok(HashMap::new());
    }
    serde_json::from_str::<HashMap<String, f64>>(trimmed)
        .map_err(|e| JsValue::from_str(&format!("Ungültige Indikator-Parameter: {e}")))
}

/// Liest ein Palette-Objekt aus JSON; unbekannte Felder und ungültige Farben sind Fehler.
pub fn parse_palette(json: &str) -> Result<kestrel_loom::core::Palette, String> {
    kestrel_loom::core::Palette::from_json(json)
}

impl WasmChart {
    /// Einstellungen, die der Chart-Zustand nicht trägt, für den Export.
    fn embedder(&self) -> kestrel_loom::state::shared::Embedder {
        kestrel_loom::state::shared::Embedder {
            wheel: self.event_handler.wheel_mode(),
            artifacts: self.draw_indicator_artifacts,
        }
    }
}
