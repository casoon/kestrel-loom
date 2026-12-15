//! Teilbarer Zustand (Schema 2): was ein Nutzer am Chart eingestellt hat, ohne Daten.
//!
//! Der Export von Schema 1 (`ChartState::export`) trägt die Kerzen mit; ein Link oder
//! ein gespeicherter Arbeitsplatz soll aber nur Einstellungen tragen: Ansicht,
//! Indikatoren, Zeichnungen, Marker, Preislinien, Farben. Die Kerzen holt sich die
//! Einbettung selbst.
//!
//! ```json
//! { "v": 2,
//!   "view": { "timeframe": "5m", "range": [from, to], "volume": true, ... },
//!   "indicators": [{ "id": "pane-ema", "name": "ema", "params": {"period": 20}, "height": 0.28 }],
//!   "tools": [...], "markers": [...], "priceLines": [...],
//!   "theme": "dark", "palette": { "up": "#22cc88" } }
//! ```
//!
//! Alle Felder außer `v` sind optional. Beim Import ersetzt ein vorhandenes Feld den
//! Bestand ("indicators" ersetzt alle Indikatoren, "tools" alle Zeichnungen), ein
//! fehlendes lässt ihn unberührt. Unbekannte Felder sind Fehler. Der Import ist
//! ganz oder gar nicht: erst wird alles geprüft, dann geändert.
//!
//! Die kompakte Linkform ([`to_url`]/[`from_url`]) kürzt die Schlüssel der festen
//! Ebenen auf einen Buchstaben und kodiert das JSON als Base64url — ohne Abhängigkeit,
//! ohne Kompression.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::core::{
    normalize_pane_heights, ChartState, IndicatorPane, MagnetMode, Marker, Palette, PriceFormat,
    PriceLine, Seconds, TimeRange, Timeframe, WheelMode, DEFAULT_PANE_FRACTION,
};
use crate::primitives::{CandleStyle, Color};
use crate::tools::ToolManager;

/// Aktuelle Schemaversion.
pub const SCHEMA_VERSION: u32 = 2;

/// Einstellungen, die nicht im `ChartState` liegen, sondern in der Einbettung: das
/// Mausrad-Verhalten und das Zeichnen der Indikator-Artefakte.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Embedder {
    pub wheel: WheelMode,
    pub artifacts: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SharedState {
    v: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    view: Option<ViewState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    indicators: Option<Vec<IndicatorState>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tools: Option<Vec<Value>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    markers: Option<Vec<Marker>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    price_lines: Option<Vec<PriceLine>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    theme: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    palette: Option<BTreeMap<String, String>>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ViewState {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    timeframe: Option<String>,
    /// Sichtbarer Zeitbereich in Sekunden `[von, bis]`; fehlt im Export während eines
    /// Replays.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    range: Option<[i64; 2]>,
    /// Preisbereich `[min, max]`; nur bei gesperrter Preisachse im Export.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    price_range: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    candle_style: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    volume: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    grid: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    scrollbar: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_price: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    log_scale: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    price_locked: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    magnet: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    price_format: Option<PriceFormat>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    wheel: Option<String>,
    /// Versatz der Zeitachse gegenüber UTC in Minuten.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    timezone: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    artifacts: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct IndicatorState {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    name: String,
    #[serde(default)]
    params: BTreeMap<String, f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    height: Option<f64>,
    /// Ausgeblendet; fehlt das Feld, ist der Indikator sichtbar (ältere Zustände).
    #[serde(default, skip_serializing_if = "is_false")]
    hidden: bool,
    /// Fester Farbplatz eines Overlays; fehlt er, wird der niedrigste freie vergeben.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    color_slot: Option<usize>,
}

fn is_false(value: &bool) -> bool {
    !*value
}

fn hex(color: Color) -> String {
    if color.a >= 0.999 {
        color.to_hex()
    } else {
        format!(
            "{}{:02x}",
            color.to_hex(),
            (color.a * 255.0).round().clamp(0.0, 255.0) as u8
        )
    }
}

/// Dunkel oder hell: nach der Helligkeit des Hintergrunds, damit auch ein Chart mit
/// eigener Palette einem Theme zugeordnet wird; die Abweichungen trägt `palette`.
fn is_dark(state: &ChartState) -> bool {
    let bg = state.options.background_color;
    0.299 * f64::from(bg.r) + 0.587 * f64::from(bg.g) + 0.114 * f64::from(bg.b) < 128.0
}

/// Die Farben, die vom Standard des Themes abweichen.
fn palette_diff(state: &ChartState, dark: bool) -> BTreeMap<String, String> {
    let mut base = state.options.clone();
    base.apply_theme(dark);
    let now = &state.options;
    let mut out = BTreeMap::new();
    let mut put = |key: &str, a: Color, b: Color| {
        if a != b {
            out.insert(key.to_string(), hex(a));
        }
    };
    put("bg", now.background_color, base.background_color);
    put("grid", now.grid_color, base.grid_color);
    put("text", now.text_color, base.text_color);
    put("up", now.bullish_color, base.bullish_color);
    put("down", now.bearish_color, base.bearish_color);
    put("crosshair", now.crosshair_color, base.crosshair_color);
    put("unchanged", now.unchanged_color, base.unchanged_color);
    if let Some(line) = now.line_color {
        out.insert("line".to_string(), hex(line));
    }
    out
}

fn magnet_name(mode: MagnetMode) -> &'static str {
    match mode {
        MagnetMode::Off => "off",
        MagnetMode::Weak => "weak",
        MagnetMode::Strong => "strong",
    }
}

fn wheel_name(mode: WheelMode) -> &'static str {
    match mode {
        WheelMode::Chart => "chart",
        WheelMode::Page => "page",
    }
}

/// Der Zustand als JSON (Schema 2), ohne Kerzen.
///
/// Während eines Replays beschreibt er den ganzen Chart: Einstellungen, Indikatoren,
/// Zeichnungen, Marker und Preislinien hängen nicht am Replay-Punkt. Nur der sichtbare
/// Zeitbereich fehlt (`view.range`), weil die Ansicht dort dem Replay folgt und kein
/// Bereich der ganzen Serie ist.
pub fn export(
    state: &ChartState,
    panes: &[IndicatorPane],
    embedder: Embedder,
) -> Result<String, String> {
    let dark = is_dark(state);
    let replaying = state.replay_info().active;
    let range = (!replaying && !state.candles().is_empty()).then(|| {
        let r = state.viewport.time_range();
        [r.start.get(), r.end.get()]
    });
    let price_locked = state.viewport.price_locked;
    let view = ViewState {
        timeframe: Some(state.timeframe.as_str().to_string()),
        range,
        price_range: (price_locked && !replaying)
            .then_some([state.viewport.price.min, state.viewport.price.max]),
        candle_style: Some(state.options.candle_style.name()),
        volume: Some(state.options.show_volume),
        grid: Some(state.options.show_grid),
        scrollbar: Some(state.options.show_scrollbar),
        last_price: Some(state.options.show_last_price),
        log_scale: Some(state.viewport.log_scale),
        price_locked: Some(price_locked),
        magnet: Some(magnet_name(state.magnet_mode).to_string()),
        price_format: (state.price_format != PriceFormat::default()).then_some(state.price_format),
        wheel: Some(wheel_name(embedder.wheel).to_string()),
        timezone: Some(state.viewport.timezone_offset_minutes),
        artifacts: Some(embedder.artifacts),
    };
    let tools: Vec<Value> = serde_json::from_str(&state.tool_manager.to_json()?)
        .map_err(|e| format!("Zeichnungen: {e}"))?;
    let palette = palette_diff(state, dark);
    let shared = SharedState {
        v: SCHEMA_VERSION,
        view: Some(view),
        indicators: Some(
            panes
                .iter()
                .map(|p| IndicatorState {
                    id: Some(p.pane_id.clone()),
                    name: p.indicator_id.clone(),
                    params: p
                        .series
                        .params()
                        .iter()
                        .map(|(k, v)| (k.clone(), *v))
                        .collect(),
                    height: Some(p.height_fraction),
                    hidden: p.hidden,
                    color_slot: (p.placement() == crate::core::IndicatorPlacement::Overlay)
                        .then(|| crate::core::color_slot_of(panes, p)),
                })
                .collect(),
        ),
        tools: Some(tools),
        markers: Some(state.markers.clone()),
        price_lines: Some(state.price_lines.clone()),
        theme: Some(if dark { "dark" } else { "light" }.to_string()),
        palette: (!palette.is_empty()).then_some(palette),
    };
    serde_json::to_string(&shared).map_err(|e| format!("Serialisierung: {e}"))
}

/// Liest einen Zustand: Schema 2 (nur Einstellungen) oder Schema 1 (der frühere Export
/// mit Kerzen). Bei Schema 1 gelten die alten Regeln: Kerzen und Ansicht werden gesetzt,
/// Indikatoren und Einbettung bleiben, wie sie sind.
///
/// Läuft ein Replay, ist der Import ein Fehler: die Ansicht gehört dort dem Replay.
pub fn import(
    state: &mut ChartState,
    panes: &mut Vec<IndicatorPane>,
    embedder: &mut Embedder,
    json: &str,
) -> Result<(), String> {
    let value: Value =
        serde_json::from_str(json).map_err(|e| format!("Zustand ist kein gültiges JSON: {e}"))?;
    let object = value
        .as_object()
        .ok_or("Zustand muss ein JSON-Objekt sein")?;
    if state.replay_info().active {
        return Err("Replay läuft: erst mit replay.stop() beenden, dann importieren".to_string());
    }
    match object.get("v") {
        None if object.contains_key("version") => state.import(json),
        None => Err("Zustand ohne Schema: Feld \"v\" (2) fehlt".to_string()),
        Some(Value::Number(n)) if n.as_u64() == Some(u64::from(SCHEMA_VERSION)) => {
            let shared: SharedState =
                serde_json::from_value(value).map_err(|e| format!("Zustand: {e}"))?;
            apply(state, panes, embedder, shared)
        }
        Some(other) => Err(format!(
            "Unbekanntes Schema {other}: dieser Chart liest 1 und {SCHEMA_VERSION}"
        )),
    }
}

fn apply(
    state: &mut ChartState,
    panes: &mut Vec<IndicatorPane>,
    embedder: &mut Embedder,
    shared: SharedState,
) -> Result<(), String> {
    // 1. Alles prüfen und aufbauen, was fehlschlagen kann.
    let view = shared.view.unwrap_or_default();
    let timeframe = view
        .timeframe
        .as_deref()
        .map(|name| {
            Timeframe::from_str(name).ok_or_else(|| format!("Ungültiger Zeitrahmen: {name}"))
        })
        .transpose()?;
    let style = view
        .candle_style
        .as_deref()
        .map(|name| {
            CandleStyle::parse(name).ok_or_else(|| format!("Ungültiger Kerzenstil: {name}"))
        })
        .transpose()?;
    let magnet = view
        .magnet
        .as_deref()
        .map(|name| match name {
            "off" => Ok(MagnetMode::Off),
            "weak" => Ok(MagnetMode::Weak),
            "strong" => Ok(MagnetMode::Strong),
            other => Err(format!("Ungültiger Magnet: {other} (off, weak, strong)")),
        })
        .transpose()?;
    let wheel = view
        .wheel
        .as_deref()
        .map(|name| match name {
            "chart" => Ok(WheelMode::Chart),
            "page" => Ok(WheelMode::Page),
            other => Err(format!("Ungültiger Rad-Modus: {other} (chart, page)")),
        })
        .transpose()?;
    if let Some(format) = &view.price_format {
        format.validate()?;
    }
    let dark = shared
        .theme
        .as_deref()
        .map(|name| match name {
            "dark" => Ok(true),
            "light" => Ok(false),
            other => Err(format!("Ungültiges Theme: {other} (dark, light)")),
        })
        .transpose()?;
    let palette = shared
        .palette
        .as_ref()
        .map(|map| Palette::from_map(&map.iter().map(|(k, v)| (k.clone(), v.clone())).collect()))
        .transpose()?;
    let new_panes = shared
        .indicators
        .as_ref()
        .map(|list| build_panes(list))
        .transpose()?;
    let tools = shared
        .tools
        .as_ref()
        .map(|list| {
            let json = serde_json::to_string(list).map_err(|e| e.to_string())?;
            ToolManager::from_json(&json)
        })
        .transpose()?;
    // Mehr als 8 Stellen und ähnliches prüft der Setter; er ändert bei Fehler nichts —
    // und Preislinien sind der letzte Schritt, der noch scheitern kann.
    if let Some(lines) = shared.price_lines.clone() {
        state.set_price_lines(lines)?;
    }

    // 2. Ab hier kann nichts mehr fehlschlagen.
    if let Some(tf) = timeframe {
        state.set_timeframe(tf);
    }
    if let Some(style) = style {
        state.options.candle_style = style;
    }
    if let Some(dark) = dark {
        state.options.apply_theme(dark);
    }
    if let Some(palette) = palette {
        state.options.apply_palette(&palette);
    }
    if let Some(v) = view.volume {
        state.options.show_volume = v;
    }
    if let Some(v) = view.grid {
        state.options.show_grid = v;
    }
    if let Some(v) = view.scrollbar {
        state.options.show_scrollbar = v;
    }
    if let Some(v) = view.last_price {
        state.options.show_last_price = v;
    }
    if let Some(v) = view.log_scale {
        state.viewport.log_scale = v;
    }
    if let Some(v) = view.price_locked {
        state.viewport.price_locked = v;
    }
    if let Some(v) = view.timezone {
        state.viewport.timezone_offset_minutes = v;
    }
    if let Some(mode) = magnet {
        state.magnet_mode = mode;
    }
    if let Some(format) = view.price_format {
        // Geprüft oben.
        let _ = state.set_price_format(format);
    }
    if let Some(mode) = wheel {
        embedder.wheel = mode;
    }
    if let Some(v) = view.artifacts {
        embedder.artifacts = v;
    }
    if let Some([start, end]) = view.range {
        state.viewport.set_time_range(TimeRange {
            start: Seconds::new(start),
            end: Seconds::new(end),
        });
    }
    if let Some([min, max]) = view.price_range {
        if min.is_finite() && max.is_finite() && min < max {
            state.viewport.price.min = min;
            state.viewport.price.max = max;
        }
    }
    if let Some(list) = new_panes {
        *panes = list;
    }
    if let Some(manager) = tools {
        state.push_tool_undo();
        state.tool_manager = manager;
        state.selected_tools.clear();
    }
    if let Some(markers) = shared.markers {
        state.set_markers(markers);
    }
    state.mark_dirty();
    Ok(())
}

fn build_panes(list: &[IndicatorState]) -> Result<Vec<IndicatorPane>, String> {
    let mut panes: Vec<IndicatorPane> = Vec::with_capacity(list.len());
    for item in list {
        let id = match &item.id {
            Some(id) if !id.trim().is_empty() => id.trim().to_string(),
            _ => crate::core::next_pane_id(&panes, &item.name),
        };
        if panes.iter().any(|p| p.pane_id == id) {
            return Err(format!("Doppelte Indikator-Kennung: {id}"));
        }
        let params: HashMap<String, f64> =
            item.params.iter().map(|(k, v)| (k.clone(), *v)).collect();
        let mut pane = IndicatorPane::new(
            id,
            &item.name,
            params,
            item.height.unwrap_or(DEFAULT_PANE_FRACTION),
        )?;
        pane.hidden = item.hidden;
        pane.color_slot = item.color_slot;
        // Ohne gespeicherten Platz (ältere Zustände) gilt der niedrigste freie.
        if pane.color_slot.is_none() {
            crate::core::assign_color_slot(&panes, &mut pane);
        }
        panes.push(pane);
    }
    normalize_pane_heights(&mut panes);
    Ok(panes)
}

// ========== Linkform ==========

/// Kurzschlüssel der festen Ebenen. Schlüssel in Zeichnungen, Markern, Preislinien und
/// Parametern bleiben unberührt: dort gehören die Namen den Daten.
const TOP_KEYS: &[(&str, &str)] = &[
    ("view", "w"),
    ("indicators", "i"),
    ("tools", "t"),
    ("markers", "m"),
    ("priceLines", "l"),
    ("theme", "h"),
    ("palette", "p"),
];
const VIEW_KEYS: &[(&str, &str)] = &[
    ("timeframe", "f"),
    ("range", "r"),
    ("priceRange", "y"),
    ("candleStyle", "c"),
    ("volume", "v"),
    ("grid", "g"),
    ("scrollbar", "s"),
    ("lastPrice", "p"),
    ("logScale", "o"),
    ("priceLocked", "k"),
    ("magnet", "m"),
    ("priceFormat", "x"),
    ("wheel", "e"),
    ("timezone", "z"),
    ("artifacts", "a"),
];
const INDICATOR_KEYS: &[(&str, &str)] = &[
    ("id", "i"),
    ("name", "n"),
    ("params", "p"),
    ("height", "h"),
    ("hidden", "x"),
    ("colorSlot", "c"),
];

fn rename(value: &mut Value, table: &[(&str, &str)], shorten: bool) {
    let Some(object) = value.as_object_mut() else {
        return;
    };
    let old = std::mem::take(object);
    for (key, v) in old {
        let new = table
            .iter()
            .find_map(|(long, short)| match shorten {
                true => (*long == key).then_some(*short),
                false => (*short == key).then_some(*long),
            })
            .map_or(key, str::to_string);
        object.insert(new, v);
    }
}

fn transform(value: &mut Value, shorten: bool) {
    // Kürzen: erst die inneren Ebenen unter ihren langen Schlüsseln, dann die obere.
    // Verlängern umgekehrt, sonst fände die innere Ebene ihren Schlüssel nicht.
    if !shorten {
        rename(value, TOP_KEYS, false);
    }
    if let Some(object) = value.as_object_mut() {
        if let Some(view) = object.get_mut("view") {
            rename(view, VIEW_KEYS, shorten);
        }
        if let Some(Value::Array(list)) = object.get_mut("indicators") {
            for item in list {
                rename(item, INDICATOR_KEYS, shorten);
            }
        }
    }
    if shorten {
        rename(value, TOP_KEYS, true);
    }
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

fn base64url_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        out.push(B64[(n >> 18) as usize & 63] as char);
        out.push(B64[(n >> 12) as usize & 63] as char);
        if chunk.len() > 1 {
            out.push(B64[(n >> 6) as usize & 63] as char);
        }
        if chunk.len() > 2 {
            out.push(B64[n as usize & 63] as char);
        }
    }
    out
}

fn base64url_decode(text: &str) -> Result<Vec<u8>, String> {
    let text = text.trim().trim_end_matches('=');
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in text.bytes() {
        let value = B64
            .iter()
            .position(|&b| b == c)
            .ok_or_else(|| format!("Ungültiges Zeichen im Link: {:?}", c as char))?;
        acc = (acc << 6) | value as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    if bits >= 6 {
        return Err("Link ist abgeschnitten".to_string());
    }
    Ok(out)
}

/// Kompakte Linkform eines Zustands (Schema 2 als JSON): Kurzschlüssel, Base64url.
pub fn to_url(json: &str) -> Result<String, String> {
    let mut value: Value =
        serde_json::from_str(json).map_err(|e| format!("Zustand ist kein gültiges JSON: {e}"))?;
    transform(&mut value, true);
    let compact = serde_json::to_string(&value).map_err(|e| e.to_string())?;
    Ok(base64url_encode(compact.as_bytes()))
}

/// Die Umkehrung von [`to_url`]: der Zustand als JSON (Schema 2), bereit für [`import`].
pub fn from_url(text: &str) -> Result<String, String> {
    let bytes = base64url_decode(text)?;
    let json = String::from_utf8(bytes).map_err(|_| "Link enthält kein gültiges UTF-8")?;
    let mut value: Value =
        serde_json::from_str(&json).map_err(|e| format!("Link enthält kein gültiges JSON: {e}"))?;
    if !value.is_object() {
        return Err("Link enthält keinen Zustand".to_string());
    }
    transform(&mut value, false);
    serde_json::to_string(&value).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{Candle, MarkerPosition, MarkerShape, PriceLineStyle};
    use crate::tools::HorizontalLine;

    fn candles(n: usize) -> Vec<Candle> {
        (0..n)
            .map(|i| {
                let c = 100.0 + i as f64;
                Candle::new(
                    Seconds::new(i as i64 * 300),
                    c,
                    c + 1.0,
                    c - 1.0,
                    c + 0.5,
                    10.0,
                )
            })
            .collect()
    }

    fn chart() -> (ChartState, Vec<IndicatorPane>, Embedder) {
        let mut state = ChartState::new(800, 400, Timeframe::M5);
        state.set_candles(candles(100));
        state.fit_to_data();
        (state, Vec::new(), Embedder::default())
    }

    fn configured() -> (ChartState, Vec<IndicatorPane>, Embedder) {
        let (mut state, mut panes, mut embedder) = chart();
        panes.push(
            IndicatorPane::new(
                "ema-fast",
                "ema",
                HashMap::from([("period".into(), 20.0)]),
                0.2,
            )
            .unwrap(),
        );
        panes.push(IndicatorPane::new("pane-rsi", "rsi", HashMap::new(), 0.3).unwrap());
        state.options.show_volume = true;
        state.options.show_scrollbar = false;
        state.options.show_last_price = false;
        state.options.candle_style = CandleStyle::HeikinAshi;
        state.viewport.log_scale = true;
        state.viewport.price_locked = true;
        state.viewport.timezone_offset_minutes = 120;
        state.magnet_mode = MagnetMode::Strong;
        state
            .set_price_format(PriceFormat {
                decimals: Some(3),
                tick_size: None,
            })
            .unwrap();
        state.options.apply_theme(false);
        state.options.bullish_color = Color::from_hex("#22cc88").unwrap();
        state
            .tool_manager
            .add_tool(Box::new(HorizontalLine::with_price(
                "h1".to_string(),
                Seconds::new(0),
                110.0,
            )));
        state.set_markers(vec![Marker {
            time: Seconds::new(600),
            position: MarkerPosition::Above,
            shape: MarkerShape::ArrowUp,
            color: Color::from_hex("#ff0000").unwrap(),
            text: Some("Kauf".into()),
            id: None,
            detail: None,
        }]);
        state
            .set_price_lines(vec![PriceLine {
                id: "stop".into(),
                price: 105.0,
                color: Color::from_hex("#00ff00").unwrap(),
                style: PriceLineStyle::Dashed,
                width: 1.0,
                label: None,
                axis_label: true,
                draggable: false,
            }])
            .unwrap();
        embedder.wheel = WheelMode::Page;
        embedder.artifacts = true;
        (state, panes, embedder)
    }

    #[test]
    fn schema_two_roundtrips_into_a_fresh_chart() {
        let (state, panes, embedder) = configured();
        let json = export(&state, &panes, embedder).unwrap();
        assert!(json.contains("\"v\":2"));
        assert!(!json.contains("candles"), "keine Daten im Zustand");

        let (mut fresh, mut fresh_panes, mut fresh_embedder) = chart();
        import(&mut fresh, &mut fresh_panes, &mut fresh_embedder, &json).unwrap();

        // Gleicher Zustand → gleicher Export.
        assert_eq!(export(&fresh, &fresh_panes, fresh_embedder).unwrap(), json);
        assert_eq!(fresh_panes.len(), 2);
        assert_eq!(fresh_panes[0].pane_id, "ema-fast");
        assert!(fresh.options.show_volume && fresh.viewport.log_scale);
        assert_eq!(fresh.magnet_mode, MagnetMode::Strong);
        assert_eq!(fresh_embedder.wheel, WheelMode::Page);
        assert!(fresh_embedder.artifacts);
        assert_eq!(fresh.markers.len(), 1);
        assert_eq!(fresh.price_lines.len(), 1);
        assert_eq!(fresh.tool_manager.count(), 1);
        assert_eq!(fresh.options.bullish_color, state.options.bullish_color);
    }

    #[test]
    fn hidden_state_colour_slot_and_order_roundtrip() {
        let (state, mut panes, embedder) = configured();
        // Zwei Overlays; das erste (Platz 0) wird entfernt, das zweite behält Platz 1.
        let mut a = IndicatorPane::new("sma-a", "sma", HashMap::new(), 0.2).unwrap();
        crate::core::assign_color_slot(&panes, &mut a);
        panes.push(a);
        let mut b = IndicatorPane::new("sma-b", "sma", HashMap::new(), 0.2).unwrap();
        crate::core::assign_color_slot(&panes, &mut b);
        b.hidden = true;
        panes.push(b);
        panes.swap(2, 3);
        let json = export(&state, &panes, embedder).unwrap();
        assert!(json.contains("\"hidden\":true"));

        let (mut fresh, mut fresh_panes, mut fresh_embedder) = chart();
        import(&mut fresh, &mut fresh_panes, &mut fresh_embedder, &json).unwrap();
        let ids: Vec<&str> = fresh_panes.iter().map(|p| p.pane_id.as_str()).collect();
        assert_eq!(ids, ["ema-fast", "pane-rsi", "sma-b", "sma-a"]);
        assert!(fresh_panes[2].hidden && !fresh_panes[3].hidden);
        assert!(!fresh_panes[2].has_own_pane());
        assert_eq!(
            crate::core::color_slot_of(&fresh_panes, &fresh_panes[2]),
            crate::core::color_slot_of(&panes, &panes[2]),
        );
        assert_eq!(export(&fresh, &fresh_panes, fresh_embedder).unwrap(), json);
    }

    #[test]
    fn states_without_visibility_import_as_visible() {
        let (mut state, mut panes, mut embedder) = chart();
        let json = r#"{"v":2,"indicators":[{"name":"ema"},{"name":"sma"}]}"#;
        import(&mut state, &mut panes, &mut embedder, json).unwrap();
        assert!(panes.iter().all(|p| !p.hidden));
        assert_eq!(crate::core::color_slot_of(&panes, &panes[0]), 0);
        assert_eq!(crate::core::color_slot_of(&panes, &panes[1]), 1);
    }

    #[test]
    fn export_names_theme_and_only_the_changed_colors() {
        let (state, panes, embedder) = configured();
        let v: Value = serde_json::from_str(&export(&state, &panes, embedder).unwrap()).unwrap();
        assert_eq!(v["theme"], "light");
        assert_eq!(v["palette"], serde_json::json!({ "up": "#22cc88" }));
        let (state, panes, embedder) = chart();
        let v: Value = serde_json::from_str(&export(&state, &panes, embedder).unwrap()).unwrap();
        assert_eq!(v["theme"], "dark");
        assert!(v.get("palette").is_none());
    }

    #[test]
    fn partial_import_touches_only_what_it_names() {
        let (mut state, mut panes, mut embedder) = configured();
        let before = state.options.show_volume;
        let json = r#"{"v":2,"indicators":[{"name":"sma","params":{"period":10}}]}"#;
        import(&mut state, &mut panes, &mut embedder, json).unwrap();
        assert_eq!(panes.len(), 1, "ersetzt die vorhandenen Indikatoren");
        assert_eq!(panes[0].pane_id, "pane-sma");
        assert_eq!(state.options.show_volume, before);
        assert_eq!(state.tool_manager.count(), 1, "Zeichnungen bleiben");
        assert_eq!(state.markers.len(), 1);
    }

    #[test]
    fn schema_one_still_imports_with_its_candles() {
        let (state, _, _) = chart();
        let v1 = state.export().unwrap();
        let mut fresh = ChartState::new(800, 400, Timeframe::M5);
        let (mut panes, mut embedder) = (Vec::new(), Embedder::default());
        import(&mut fresh, &mut panes, &mut embedder, &v1).unwrap();
        assert_eq!(fresh.candles().len(), 100);
        assert_eq!(fresh.viewport.time_start(), state.viewport.time_start());
    }

    #[test]
    fn bad_input_is_an_error_and_changes_nothing() {
        let (mut state, mut panes, mut embedder) = configured();
        let before = export(&state, &panes, embedder).unwrap();
        for (json, needle) in [
            ("{", "kein gültiges JSON"),
            ("[]", "JSON-Objekt"),
            (r#"{"indicators":[]}"#, "\"v\""),
            (r#"{"v":3}"#, "Unbekanntes Schema"),
            (r#"{"v":2,"colour":"red"}"#, "unknown field `colour`"),
            (
                r#"{"v":2,"view":{"volumes":true}}"#,
                "unknown field `volumes`",
            ),
            (r#"{"v":2,"view":{"timeframe":"7m"}}"#, "Zeitrahmen"),
            (r#"{"v":2,"theme":"blue"}"#, "Theme"),
            (r#"{"v":2,"indicators":[{"name":"nope"}]}"#, ""),
            (
                // Der Fehler in den Preislinien darf die Ansicht nicht schon geändert haben.
                r##"{"v":2,"view":{"volume":false},"priceLines":[{"id":"a","price":1,"color":"#fff"},{"id":"a","price":2,"color":"#fff"}]}"##,
                "",
            ),
        ] {
            let err = import(&mut state, &mut panes, &mut embedder, json).unwrap_err();
            assert!(err.contains(needle), "{json}: {err}");
            assert_eq!(export(&state, &panes, embedder).unwrap(), before, "{json}");
        }
    }

    #[test]
    fn a_replay_exports_without_range_and_refuses_import() {
        let (mut state, panes, mut embedder) = configured();
        let mut panes = panes;
        state.replay_start(Seconds::new(50 * 300)).unwrap();
        let v: Value = serde_json::from_str(&export(&state, &panes, embedder).unwrap()).unwrap();
        assert!(v["view"].get("range").is_none());
        assert!(v["view"].get("priceRange").is_none());
        assert_eq!(v["indicators"].as_array().unwrap().len(), 2);
        let err = import(&mut state, &mut panes, &mut embedder, r#"{"v":2}"#).unwrap_err();
        assert!(err.contains("Replay"));
    }

    #[test]
    fn the_url_form_roundtrips_and_is_short() {
        let (state, panes, embedder) = configured();
        let json = export(&state, &panes, embedder).unwrap();
        let url = to_url(&json).unwrap();
        assert!(url
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'));
        let back = from_url(&url).unwrap();
        let a: Value = serde_json::from_str(&json).unwrap();
        let b: Value = serde_json::from_str(&back).unwrap();
        assert_eq!(a, b);
        // Kurzschlüssel sparen Platz gegenüber Base64 des Langtexts.
        assert!(url.len() < base64url_encode(json.as_bytes()).len());

        let (mut fresh, mut fresh_panes, mut fresh_embedder) = chart();
        import(&mut fresh, &mut fresh_panes, &mut fresh_embedder, &back).unwrap();
        assert_eq!(export(&fresh, &fresh_panes, fresh_embedder).unwrap(), json);
    }

    #[test]
    fn the_url_keeps_keys_inside_data_untouched() {
        // `params.period` und der Marker-Schlüssel `text` dürfen nicht umbenannt werden.
        let json = r##"{"v":2,"indicators":[{"name":"ema","params":{"period":20}}],"markers":[{"time":0,"position":"above","shape":"circle","color":"#fff","text":"x"}]}"##;
        let back: Value = serde_json::from_str(&from_url(&to_url(json).unwrap()).unwrap()).unwrap();
        assert_eq!(back, serde_json::from_str::<Value>(json).unwrap());
    }

    #[test]
    fn base64url_handles_every_padding_length_and_unicode() {
        for text in ["", "a", "ab", "abc", "abcd", "Kauf über 100 €"] {
            let enc = base64url_encode(text.as_bytes());
            assert_eq!(base64url_decode(&enc).unwrap(), text.as_bytes());
        }
        assert!(base64url_decode("ab+c").is_err());
        assert!(base64url_decode("a").is_err(), "abgeschnitten");
    }

    #[test]
    fn broken_links_are_errors_not_panics() {
        assert!(from_url("***").is_err());
        assert!(from_url("").is_err());
        assert!(from_url(&base64url_encode(b"[1,2]")).is_err());
        assert!(from_url(&base64url_encode(&[0xff, 0xfe])).is_err());
        // Ein unbekannter Schlüssel fällt erst beim Import auf, mit klarer Meldung.
        let url = base64url_encode(br#"{"v":2,"zz":1}"#);
        let (mut s, mut p, mut e) = chart();
        let err = import(&mut s, &mut p, &mut e, &from_url(&url).unwrap()).unwrap_err();
        assert!(err.contains("unknown field `zz`"), "{err}");
    }
}
