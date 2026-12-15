//! kestrel-loom-wasm — `wasm-bindgen`-Fassade über `kestrel-loom`.
//!
//! Führt die `RenderCommand`s des Kerns auf einem HTML-Canvas aus und stellt die
//! JavaScript-API bereit. Alles, was hier steht, kennt den Browser; alles, was im
//! Kern steht, nicht.

mod canvas2d;
mod chart;

pub use canvas2d::Canvas2DRenderer;
pub use chart::WasmChart;

use wasm_bindgen::prelude::*;

/// Rendert eine Chart-Beschreibung (JSON, siehe `SnapshotSpec`) als SVG-Dokument — ohne
/// Canvas, auch in Node und in Workern.
#[wasm_bindgen(js_name = renderSvg)]
pub fn render_svg(spec_json: &str, width: u32, height: u32) -> Result<String, JsValue> {
    kestrel_loom::snapshot::render_svg_json(spec_json, width, height)
        .map_err(|e| JsValue::from_str(&e))
}
