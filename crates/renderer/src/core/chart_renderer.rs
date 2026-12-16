//! Der Renderloop: aus Chart-Zustand werden Zeichenbefehle.
//!
//! Bis 2026-09-08 lag dieser Ablauf in der WASM-Fassade und war damit an
//! `wasm-bindgen` gebunden — nicht ohne Browser ausführbar und nicht testbar.
//! Hier schreibt er in einen `&mut dyn Renderer`: im Browser der Canvas-Renderer,
//! im Test der `BatchRenderer`, der den Befehlsstrom mitschreibt.

use std::collections::HashMap;

use crate::core::indicators::{IndicatorLine, IndicatorPlacement, IndicatorSeries, LineKind};
use crate::core::scrollbar::{ScrollbarGeometry, SCROLLBAR_HEIGHT};
use crate::core::types::Seconds;
use crate::core::viewport::TimeRange;
use crate::core::{Candle, ChartState, FootprintCandle};
use crate::primitives::Color;
use crate::rendering::Renderer;
use crate::utils::ticks::{self, TARGET_INTERVALS};

/// Ein Vergleichsinstrument, das über den Hauptchart gelegt wird.
pub struct CompareSymbol {
    pub symbol: String,
    pub candles: Vec<Candle>,
    pub color: Color,
}

/// Ein Indikator-Pane unterhalb des Hauptcharts.
///
/// Trägt seine eigene, laufende Indikator-Instanz — die Werte werden inkrementell
/// fortgeschrieben (`update_indicator_panes`), nicht bei jedem Frame neu gerechnet.
pub struct IndicatorPane {
    pub pane_id: String,
    pub indicator_id: String,
    pub params_json: String,
    pub height_fraction: f64,
    pub series: IndicatorSeries,
    /// Ausgeblendet: nicht gezeichnet, ohne Höhe, nicht in der Autoskalierung und nicht
    /// in den Werten. Die Werte laufen weiter, damit Einblenden sofort wirkt.
    pub hidden: bool,
    /// Deckkraft der Linien, 0–1: blendet einen Indikator ein oder aus, ohne die Skala
    /// des Panes zu ändern. Titel, Achse und Gitter bleiben voll sichtbar.
    pub opacity: f32,
    /// Fest vergebener erster Paletteneintrag eines Overlays (siehe [`assign_color_slot`]).
    /// `None`: die Farbe folgt der Position unter den Overlays.
    pub color_slot: Option<usize>,
}

impl IndicatorPane {
    /// Wird der Indikator gezeigt?
    pub fn is_visible(&self) -> bool {
        !self.hidden
    }

    /// Wohin dieser Indikator gezeichnet wird.
    pub fn placement(&self) -> IndicatorPlacement {
        self.series.placement()
    }

    /// Belegt dieser Indikator eigene Höhe? Overlays liegen auf dem Preischart, ein
    /// ausgeblendetes Pane ist eingeklappt.
    pub fn has_own_pane(&self) -> bool {
        self.placement() == IndicatorPlacement::Pane && !self.hidden
    }

    /// Die Linien mit Werten, ihre Darstellungsart und die Farbe, in der sie gezeichnet
    /// werden — gezählt wie beim Zeichnen, damit eine Legende außerhalb des Charts dieselben
    /// Farben nennt. `panes` sind alle Indikatoren des Charts: die Farbe eines Overlays hängt
    /// davon ab, das wievielte Overlay es ist.
    pub fn line_colors(
        &self,
        state: &ChartState,
        panes: &[IndicatorPane],
    ) -> Vec<(&'static str, LineKind, Color)> {
        let slot = color_slot(panes, self);
        self.series
            .lines()
            .enumerate()
            .map(|(index, line)| (line.label, line.kind, paint_for(state, slot + index, line)))
            .collect()
    }

    /// Die Werte der Linien an der Bar mit dem Zeitstempel `time`, mit Beschriftung, Darstellungsart
    /// und Farbe wie beim Zeichnen — dieselben Reihen, dieselben Farben. Eine Linie ohne Punkt an
    /// dieser Bar (Supertrend auf der inaktiven Seite, ZigZag zwischen Eckpunkten, Einlaufphase)
    /// hat `None`.
    pub fn values_at(
        &self,
        state: &ChartState,
        panes: &[IndicatorPane],
        time: Seconds,
    ) -> Vec<LineValue> {
        let slot = color_slot(panes, self);
        self.series
            .lines()
            .enumerate()
            .map(|(index, line)| {
                let value = line
                    .points
                    .binary_search_by_key(&time, |(t, _)| *t)
                    .ok()
                    .map(|at| line.points[at].1)
                    .filter(|v| v.is_finite());
                LineValue {
                    label: line.label,
                    kind: line.kind,
                    color: paint_for(state, slot + index, line),
                    value,
                }
            })
            .collect()
    }

    /// Legt ein Pane für einen Indikator aus dem Chartkit-Katalog an.
    pub fn new(
        pane_id: impl Into<String>,
        indicator_id: &str,
        params: HashMap<String, f64>,
        height_fraction: f64,
    ) -> Result<Self, String> {
        let params_json = serde_json::to_string(&params).unwrap_or_else(|_| "{}".to_string());
        Ok(Self {
            pane_id: pane_id.into(),
            indicator_id: indicator_id.to_string(),
            params_json,
            height_fraction,
            series: IndicatorSeries::new(indicator_id, params)?,
            hidden: false,
            opacity: 1.0,
            color_slot: None,
        })
    }
}

/// Der Wert einer Indikatorlinie an einer Bar, samt der Farbe, in der sie gezeichnet wird.
#[derive(Debug, Clone, PartialEq)]
pub struct LineValue {
    pub label: &'static str,
    pub kind: LineKind,
    pub color: Color,
    pub value: Option<f64>,
}

/// Vergibt einem Overlay seine feste Farbposition: die niedrigste, die kein anderes Overlay
/// in `others` trägt. Panes beginnen stets bei 0 und bekommen keine. Bleibt bestehen, wenn
/// andere Indikatoren ausgeblendet, verschoben oder entfernt werden.
pub fn assign_color_slot(others: &[IndicatorPane], pane: &mut IndicatorPane) {
    if pane.placement() != IndicatorPlacement::Overlay {
        pane.color_slot = None;
        return;
    }
    let used: Vec<usize> = others
        .iter()
        .filter(|p| p.placement() == IndicatorPlacement::Overlay && p.pane_id != pane.pane_id)
        .map(|p| color_slot(others, p))
        .collect();
    pane.color_slot = Some((0..).find(|n| !used.contains(n)).expect("unendliche Folge"));
}

/// Der wirksame Farbplatz eines Indikators (fest vergeben oder nach Position).
pub fn color_slot_of(panes: &[IndicatorPane], pane: &IndicatorPane) -> usize {
    color_slot(panes, pane)
}

/// Die nächste freie Instanz-ID für `name`: `pane-{name}` für die erste, danach
/// `pane-{name}-2`, `pane-{name}-3`, …
pub fn next_pane_id(panes: &[IndicatorPane], name: &str) -> String {
    let base = format!("pane-{}", name.trim());
    let taken = |id: &str| panes.iter().any(|p| p.pane_id == id);
    if !taken(&base) {
        return base;
    }
    (2..)
        .map(|n| format!("{base}-{n}"))
        .find(|id| !taken(id))
        .expect("unendliche Folge")
}

/// Schreibt die Indikatorwerte aller Panes fort.
///
/// Vor `render_chart` aufzurufen: der Renderloop selbst rechnet nicht, er liest nur.
pub fn update_indicator_panes(panes: &mut [IndicatorPane], candles: &[Candle]) {
    for pane in panes {
        pane.series.feed(candles);
    }
}

/// Alles, was der Loop außer dem Chart-Zustand braucht.
#[derive(Default)]
pub struct RenderExtras<'a> {
    pub indicator_panes: &'a [IndicatorPane],
    pub compare_symbols: &'a [CompareSymbol],
    pub footprint_candles: &'a [FootprintCandle],
    /// Eine von außen gereichte Chartkit-Szene, die über den Preischart gelegt wird.
    /// Siehe [`crate::core::scene`].
    pub scene: Option<&'a kestrel_chartkit::viz::scene::Scene>,
    /// Wenn gesetzt, werden zusätzlich die Artefakte der Indikatoren gezeichnet —
    /// Zonen, Pivots und Profile, die die Indikatoren ohnehin melden.
    pub draw_indicator_artifacts: bool,
}

/// Sammelt die Artefakte aller Panes zu einer Szene.
///
/// Die Abbildung Artefakt → Szenenobjekt liegt in `kestrel-chartkit`; hier wird nur
/// eingesammelt. `fallback_span` fängt Artefakte auf, die keine eigene Zeitspanne
/// tragen — seit Chartkit 0.2.0 die Ausnahme.
/// Platz, den eine Achsenbeschriftung mindestens braucht. Bestimmt, welche
/// Tick-Stufe die Achse wählt.
const AXIS_LABEL_WIDTH_PX: f64 = 64.0;
/// Breite der Preisachsenspalte rechts.
pub const PRICE_AXIS_WIDTH_PX: f64 = 64.0;
/// Höhe der Zeitachse unten.
pub const TIME_AXIS_HEIGHT_PX: f64 = 20.0;
/// Schriftgröße der Achsenbeschriftung und der Pane-Titel.
const LABEL_FONT_PX: f32 = 11.0;
/// Preismarken, die dichter als so viele Pixel liegen, werden nur jede n-te beschriftet.
const MIN_LABEL_GAP_PX: f64 = 14.0;
/// Anteil der Preis-Pane, den das Volumen unten einnimmt.
const VOLUME_BAND_SHARE: f64 = 0.22;
/// Höhe des Titelstreifens über jedem Indikator-Pane.
const PANE_TITLE_BAND_PX: f64 = 18.0;

/// Lage der Zeitleiste: über der Zeitachse, über die Inhaltsbreite.
pub fn scrollbar_geometry(width: f64, height: f64) -> ScrollbarGeometry {
    ScrollbarGeometry {
        x: 0.0,
        y: height - TIME_AXIS_HEIGHT_PX - SCROLLBAR_HEIGHT,
        width: (width - PRICE_AXIS_WIDTH_PX).max(0.0),
        height: SCROLLBAR_HEIGHT,
    }
}

/// Eine Achsenzone, auf der Rad und Ziehen die Skala statt des Ausschnitts ändern.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AxisZone {
    /// Preisachse rechts neben der Haupt-Pane.
    Price,
    /// Zeitachse unten, ohne die Zeitleiste darüber.
    Time,
}

/// Welche Achse liegt unter `(x, y)`? Dieselbe Geometrie wie `render_axes`.
///
/// Die Zeitachse läuft über die volle Breite und hat im Eck Vorrang. Die
/// Preisachsen der Indikator-Panes zählen nicht: ihre Wertebereiche folgen den
/// Daten und lassen sich nicht von Hand skalieren.
pub fn axis_zone_at(
    width: f64,
    height: f64,
    indicator_panes: &[IndicatorPane],
    strip_reserve: f64,
    x: f64,
    y: f64,
) -> Option<AxisZone> {
    if y >= height - TIME_AXIS_HEIGHT_PX && y <= height {
        return Some(AxisZone::Time);
    }
    let main_height = main_chart_height(indicator_panes, height, strip_reserve);
    if x >= width - PRICE_AXIS_WIDTH_PX && x <= width && y >= 0.0 && y < main_height {
        return Some(AxisZone::Price);
    }
    None
}

/// Zeichnet die Zeitleiste.
///
/// Zurückhaltend, solange der Zeiger woanders ist, und deutlich, sobald er sie
/// berührt — statt eines Timers, den der Kern ohne hereingereichte Zeit gar
/// nicht führen könnte.
fn render_scrollbar(state: &ChartState, renderer: &mut dyn Renderer) {
    let vp = &state.viewport;
    let width = vp.dimensions.width as f64;
    let height = vp.dimensions.height as f64;
    let geometry = scrollbar_geometry(width, height);
    if geometry.width <= 0.0 || vp.bar_count() == 0 {
        return;
    }

    let thumb = geometry.thumb(vp.bars(), vp.bar_count());
    let hovered = state.crosshair.visible
        && geometry
            .hit(
                vp.bars(),
                vp.bar_count(),
                state.crosshair.x,
                state.crosshair.y,
            )
            .is_some();
    let active = hovered || state.is_scrolling();

    let track = state
        .options
        .grid_color
        .with_alpha(if active { 0.55 } else { 0.28 });
    let handle = state
        .options
        .text_color
        .with_alpha(if active { 0.72 } else { 0.34 });

    // Bahn als dünner Strich in der Mitte, Griff als volle Höhe: der Griff
    // bleibt dadurch auch bei geringem Kontrast als Objekt erkennbar.
    let mid = geometry.y + geometry.height / 2.0;
    renderer.draw_line(
        geometry.x,
        mid,
        geometry.x + geometry.width,
        mid,
        track,
        1.0,
    );
    renderer.fill_rect(
        thumb.x,
        geometry.y + 2.0,
        thumb.width,
        geometry.height - 4.0,
        handle,
    );
}

pub fn scene_from_indicator_panes(
    panes: &[IndicatorPane],
    fallback_span: Option<(i64, i64)>,
) -> Option<kestrel_chartkit::viz::scene::Scene> {
    let artifacts: Vec<_> = panes
        .iter()
        .filter(|pane| !pane.hidden)
        .flat_map(|pane| pane.series.artifacts().iter().cloned())
        .collect();
    if artifacts.is_empty() {
        return None;
    }
    Some(kestrel_chartkit::viz::scene_from_artifacts(
        &artifacts,
        fallback_span,
    ))
}

/// Zeichnet einen vollständigen Frame.
///
/// Passt den Preisbereich an den Ausschnitt an, solange er nicht gesperrt ist
/// ([`ChartState::fit_price_to_visible`]), setzt `pane_inset` und markiert den
/// Zustand am Ende als sauber.
pub fn render_chart(state: &mut ChartState, extras: &RenderExtras, renderer: &mut dyn Renderer) {
    let RenderExtras {
        indicator_panes,
        compare_symbols,
        footprint_candles,
        scene,
        draw_indicator_artifacts,
    } = *extras;

    if !state.is_dirty() {
        return;
    }
    renderer.set_font_family(state.options.font_family.as_deref());

    // Auto-Skalierung vor allem, was Preise abbildet; bei gesperrter Skala ein No-op.
    // Overlay-Indikatoren (Bänder, Kanäle) zählen mit, sonst ragen sie aus dem Bild.
    let overlay_extent = overlay_price_extent(indicator_panes, state);
    state.fit_price_to_visible_with(overlay_extent);

    renderer.begin_frame();

    // Clear background
    let bg_color = state.options.background_color;
    renderer.clear(bg_color);

    // ── Compute main chart height once (shared by all rendering passes) ──
    // main_height schließt die Indikator-Panes unten aus. Der Viewport führt sie als
    // `pane_inset`; `price_to_y`/`y_to_price` und alle Abbildungen darüber — Kerzen,
    // Szenen, Werkzeuge, Fadenkreuz — rechnen damit stets auf dem Hauptbereich.
    let full_height = f64::from(state.viewport.dimensions.height);
    let strip_reserve = strip_reserve_px(state, indicator_panes);
    let main_height = main_chart_height(indicator_panes, full_height, strip_reserve);
    state.viewport.pane_inset = full_height - main_height;

    // Draw grid
    if state.options.show_grid {
        let grid_color = state.options.grid_color;
        let vp = &state.viewport;

        // Das Gitter liegt auf denselben glatten Marken wie die Preisbeschriftung.
        // Im Log-Modus bleibt die logarithmische Teilung.
        let plot_w = vp.plot_width();
        let grid_prices: Vec<f64> = if vp.log_scale {
            vp.log_grid_prices(10)
        } else {
            ticks::price_ticks_snapped(
                vp.price.min,
                vp.price.max,
                TARGET_INTERVALS,
                state.price_format.tick_size,
            )
            .values
        };

        for price in &grid_prices {
            let y = vp.price_to_y(*price);
            renderer.draw_line(0.0, y, plot_w, y, grid_color, 1.0);
        }

        // Vertikale Gitterlinien stehen an denselben Kalendersprüngen wie die
        // Achsenbeschriftung — nicht in gleichen Pixelabständen. Sonst liefe das
        // Gitter neben den Beschriftungen her.
        for tick in crate::core::time_axis::axis_ticks(
            vp.bar_index(),
            vp.bars(),
            vp.plot_width(),
            vp.timezone_offset_minutes,
            AXIS_LABEL_WIDTH_PX,
        ) {
            let x = vp.time_to_x(tick.time);
            renderer.draw_line(x, 0.0, x, vp.price_height(), grid_color, 1.0);
        }
    }

    // Kerzen und Volumen bleiben im Hauptbereich: Pane-Hintergründe und Achsen
    // überdecken sonst, was darüber hinausragt. Ein Aufbau schneidet zusätzlich seitlich.
    // Wertzonen eines Erklärbildes liegen ganz hinten und werden nicht aufgebaut.
    super::presentation::render_price_zones(state, renderer, main_height);
    set_reveal_clip(state, renderer, 0.0, main_height);

    // Regime-Bänder liegen ganz hinten: hinter Szenen, Volumen und Kerzen.
    super::explain::render_regime_bands(state, renderer, main_height);
    // Die Kästen des höheren Zeitrahmens darüber, aber noch hinter den Kerzen.
    super::htf::render_htf_boxes(state, renderer);

    // Chartkit-Szenen in zwei Durchgängen: Flächen (`z_order` ≤ 0, etwa Zonen)
    // liegen hinter den Kerzen, Linien, Marker und Beschriftungen davor.
    let artifact_scene = if draw_indicator_artifacts {
        let fallback = match (state.candles().first(), state.candles().last()) {
            (Some(first), Some(last)) => Some((first.time.get(), last.time.get())),
            _ => None,
        };
        scene_from_indicator_panes(indicator_panes, fallback)
    } else {
        None
    };
    for layer_scene in artifact_scene.iter().chain(scene) {
        crate::core::scene::render_scene_layer(
            layer_scene,
            state,
            renderer,
            crate::core::scene::SceneLayer::Behind,
        );
    }

    if state.options.show_volume {
        render_volume(state, renderer, main_height);
    }

    // Draw candles with optimal width calculation
    {
        use crate::utils::bar_width::{optimal_candlestick_width, symmetric_bar_width};

        let vp = &state.viewport;
        let visible_candles = state.visible_candles();
        let bar_spacing = vp.bar_width();
        let pixel_ratio = vp.dimensions.pixel_ratio;
        let bullish_color = state.options.bullish_color;
        let bearish_color = state.options.bearish_color;
        let unchanged_color = state.options.unchanged_color;

        // Calculate optimal candlestick width using the zoom-dependent width rule
        let optimal_width = if vp.bar_width_ratio > 0.0 {
            bar_spacing * pixel_ratio * vp.bar_width_ratio
        } else {
            optimal_candlestick_width(bar_spacing, pixel_ratio)
        };
        let (bar_width, _line_width) = symmetric_bar_width(optimal_width, pixel_ratio, false);

        let candle_style = state.options.candle_style;

        // Abgeleitete Serien (Renko, Heikin Ashi) werden vor dem Zeichnen
        // umgerechnet; der Renderpfad danach ist derselbe.
        let renko_bricks: Vec<Candle>;
        let heikin_ashi: Vec<Candle>;
        let owned_visible: Vec<Candle>;
        let render_candles: &[Candle] =
            if let crate::primitives::CandleStyle::Renko { brick_size } = candle_style {
                renko_bricks = crate::core::renko::compute_renko(state.candles(), brick_size);
                &renko_bricks
            } else if candle_style == crate::primitives::CandleStyle::HeikinAshi {
                heikin_ashi = crate::core::heikin_ashi::compute_heikin_ashi(state.candles());
                &heikin_ashi
            } else {
                owned_visible = visible_candles.iter().map(|c| (*c).clone()).collect();
                &owned_visible
            };

        match candle_style {
            crate::primitives::CandleStyle::Line | crate::primitives::CandleStyle::Area => {
                // Render as polyline / filled area through close prices
                let points: Vec<(f64, f64)> = render_candles
                    .iter()
                    .map(|c| (vp.time_to_x(c.time), vp.price_to_y(c.c)))
                    .collect();

                let line_color = bullish_color;
                if candle_style == crate::primitives::CandleStyle::Area {
                    // Build a semi-transparent fill from the line color
                    let fill = crate::primitives::Color {
                        r: line_color.r,
                        g: line_color.g,
                        b: line_color.b,
                        a: 0.15,
                    };
                    let baseline_y = vp.price_height();
                    renderer.draw_area(&points, baseline_y, fill, line_color, 2.0);
                } else {
                    renderer.draw_polyline(&points, line_color, 2.0);
                }
            }
            crate::primitives::CandleStyle::Renko { brick_size: _ } => {
                // Renko bricks rendered as filled rectangles
                let visible_time = vp.time_range();
                for candle in render_candles {
                    if candle.time < visible_time.start || candle.time > visible_time.end {
                        continue;
                    }
                    let x = vp.time_to_x(candle.time);
                    let top_y = vp.price_to_y(candle.h);
                    let bot_y = vp.price_to_y(candle.l);
                    let height = (bot_y - top_y).abs().max(1.0);
                    let w = bar_width / pixel_ratio;
                    let color = if candle.c >= candle.o {
                        bullish_color
                    } else {
                        bearish_color
                    };
                    renderer.fill_rect(x - w / 2.0, top_y, w, height, color);
                    renderer.stroke_rect(x - w / 2.0, top_y, w, height, unchanged_color, 0.5);
                }
            }
            crate::primitives::CandleStyle::Footprint => {
                render_footprint_candles(
                    footprint_candles,
                    state,
                    renderer,
                    bar_width / pixel_ratio,
                );
            }
            _ => {
                for candle in render_candles {
                    let x = vp.time_to_x(candle.time);
                    let open_y = vp.price_to_y(candle.o);
                    let high_y = vp.price_to_y(candle.h);
                    let low_y = vp.price_to_y(candle.l);
                    let close_y = vp.price_to_y(candle.c);
                    let width = bar_width / pixel_ratio; // Convert back to CSS pixels

                    let soft = state.options.soft_candles;
                    match candle_style {
                        crate::primitives::CandleStyle::Candlestick
                        | crate::primitives::CandleStyle::Hollow
                            if soft =>
                        {
                            renderer.draw_soft_candle(
                                x,
                                open_y,
                                high_y,
                                low_y,
                                close_y,
                                width,
                                bullish_color,
                                bearish_color,
                                unchanged_color,
                                candle_style == crate::primitives::CandleStyle::Hollow,
                            );
                        }
                        crate::primitives::CandleStyle::Candlestick => {
                            renderer.draw_candle(
                                x,
                                open_y,
                                high_y,
                                low_y,
                                close_y,
                                width,
                                bullish_color,
                                bearish_color,
                                unchanged_color,
                            );
                        }
                        crate::primitives::CandleStyle::OHLC => {
                            renderer.draw_ohlc(
                                x,
                                open_y,
                                high_y,
                                low_y,
                                close_y,
                                width,
                                bullish_color,
                                bearish_color,
                                unchanged_color,
                            );
                        }
                        crate::primitives::CandleStyle::Hollow => {
                            renderer.draw_hollow_candle(
                                x,
                                open_y,
                                high_y,
                                low_y,
                                close_y,
                                width,
                                bullish_color,
                                bearish_color,
                                unchanged_color,
                            );
                        }
                        // Heikin Ashi ist eine abgeleitete Serie: die Kerzen sind
                        // bereits umgerechnet und werden ganz normal gezeichnet.
                        // Vorher stand hier `unreachable!()` — eine neue Variante
                        // von `CandleStyle` ließ den Renderer damit abstürzen.
                        _ => {
                            renderer.draw_candle(
                                x,
                                open_y,
                                high_y,
                                low_y,
                                close_y,
                                width,
                                bullish_color,
                                bearish_color,
                                unchanged_color,
                            );
                        }
                    }
                }
            }
        }
    }

    renderer.clear_clip();

    // Draw session markers (rendered behind candles — drawn before tools)
    if state.options.show_sessions && !state.options.sessions.is_empty() {
        let vp = &state.viewport;
        let tf_secs = state.timeframe.duration_secs();
        // Only show session markers for timeframes <= 1h (3600s)
        if tf_secs <= 3600 {
            let chart_width = vp.plot_width();
            let chart_height = vp.price_height();
            let visible_time = vp.time_range();
            let time_start = visible_time.start.get();
            let time_end = visible_time.end.get();

            // Iterate over each day in the visible range (±1 day buffer)
            let day_secs: i64 = 86400;
            let first_day = ((time_start - day_secs) / day_secs) * day_secs;
            let last_day = ((time_end + day_secs) / day_secs) * day_secs;

            for session in &state.options.sessions.clone() {
                let line_color = crate::primitives::Color::rgba(
                    session.color.0,
                    session.color.1,
                    session.color.2,
                    session.color.3 as f32 / 255.0,
                );

                let mut day = first_day;
                while day <= last_day {
                    if session.show_open {
                        let open_ts =
                            day + session.open_utc.0 as i64 * 3600 + session.open_utc.1 as i64 * 60;
                        if open_ts >= time_start && open_ts <= time_end {
                            let x = vp.time_to_x(crate::core::Seconds::new(open_ts));
                            if x >= 0.0 && x <= chart_width {
                                renderer.draw_line(x, 0.0, x, chart_height, line_color, 1.0);
                            }
                        }
                    }
                    if session.show_close {
                        let close_ts = day
                            + session.close_utc.0 as i64 * 3600
                            + session.close_utc.1 as i64 * 60;
                        if close_ts >= time_start && close_ts <= time_end {
                            let x = vp.time_to_x(crate::core::Seconds::new(close_ts));
                            if x >= 0.0 && x <= chart_width {
                                let dashed_color = crate::primitives::Color::rgba(
                                    session.color.0,
                                    session.color.1,
                                    session.color.2,
                                    (session.color.3 as f32 / 255.0) * 0.5,
                                );
                                renderer.draw_line(x, 0.0, x, chart_height, dashed_color, 1.0);
                            }
                        }
                    }
                    day += day_secs;
                }
            }
        }
    }

    // Bis hierher bleibt die Viewport-Höhe die des Hauptbereichs: Overlays, Szenen,
    // Vergleiche und Werkzeuge bilden Preise über dieselbe Skala ab wie die Kerzen.
    // Mit der vollen Höhe lägen sie bei jedem Indikator-Pane neben den Kerzen.
    set_reveal_clip(state, renderer, 0.0, main_height);
    render_overlay_indicators(indicator_panes, state, renderer);

    for layer_scene in artifact_scene.iter().chain(scene) {
        crate::core::scene::render_scene_layer(
            layer_scene,
            state,
            renderer,
            crate::core::scene::SceneLayer::Front,
        );
    }

    render_compare_symbols(compare_symbols, state, renderer, main_height);
    super::annotations::render_markers(state, renderer);
    renderer.clear_clip();

    // Draw drawing tools
    {
        let vp = &state.viewport;
        let tools = state.tool_manager.tools();

        renderer.set_clip(0.0, 0.0, vp.plot_width(), main_height);
        for tool in tools {
            tool.render(renderer, vp);
        }
        renderer.clear_clip();
    }

    renderer.set_clip(0.0, 0.0, state.viewport.plot_width(), main_height);
    render_selected_tool_highlights(state, renderer);
    super::tool_interaction::render_tool_preview(state, renderer);
    super::annotations::render_price_lines(state, renderer);
    super::htf::render_htf_levels(state, renderer);
    renderer.clear_clip();

    render_last_price_line(state, main_height, renderer);

    super::explain::render_score_strip(state, renderer, main_height);

    let pane_frames = render_indicator_panes(indicator_panes, state, renderer);

    // Erklärbild: Fokus dämpft den Rest, Wertmarken und Quelle liegen darüber.
    let plot_bottom = state.viewport.dimensions.height as f64
        - TIME_AXIS_HEIGHT_PX
        - if state.options.show_scrollbar {
            SCROLLBAR_HEIGHT
        } else {
            0.0
        };
    super::presentation::render_focus(state, renderer, plot_bottom);
    super::presentation::render_callouts(state, renderer, &pane_frames, plot_bottom);
    super::presentation::render_source(state, renderer, main_height);

    // Draw crosshair with pixel-perfect rendering
    if state.options.show_crosshair && state.crosshair.visible {
        let crosshair = &state.crosshair;
        let color = state.options.crosshair_color;
        let vp = &state.viewport;

        // Das Fadenkreuz rastet auf der Kerze unter dem Zeiger ein: die Ablesung
        // gehört zu einer Kerze, nicht zu einem Pixel dazwischen.
        let x = if vp.bar_count() > 0 {
            let bar = vp.x_to_bar(crosshair.x).round();
            vp.bar_to_x(bar.clamp(0.0, vp.bar_count() as f64 - 1.0))
        } else {
            crosshair.x
        };
        let plot_w = vp.plot_width();
        if x >= 0.0 && x <= plot_w {
            renderer.draw_vertical_line(x, 0.0, vp.dimensions.height as f64, &color, 1.0);
        }
        if crosshair.x <= plot_w {
            renderer.draw_horizontal_line(crosshair.y, 0.0, plot_w, &color, 1.0);
        }
    }

    // Das Fadenkreuz eines verknüpften Charts: nur die senkrechte Linie.
    if state.options.show_crosshair && !state.crosshair.visible {
        if let Some(time) = state.crosshair_time() {
            let vp = &state.viewport;
            let x = match vp.bar_index().containing_index(time) {
                Some(bar) => vp.bar_to_x(bar as f64),
                None => vp.time_to_x(time),
            };
            if x.is_finite() && x >= 0.0 && x <= vp.plot_width() {
                renderer.draw_vertical_line(
                    x,
                    0.0,
                    vp.dimensions.height as f64,
                    &state.options.crosshair_color,
                    1.0,
                );
            }
        }
    }

    render_axes(state, indicator_panes, renderer);
    // Die Marken liegen über den deckenden Achsenspalten, daher erst nach den Achsen.
    render_last_price_label(state, main_height, renderer);
    super::annotations::render_price_line_labels(state, main_height, renderer);
    render_crosshair_labels(state, indicator_panes, main_height, renderer);

    if state.options.show_scrollbar {
        render_scrollbar(state, renderer);
    }

    renderer.end_frame();

    state.clear_dirty();
}

fn render_compare_symbols(
    compare_symbols: &[CompareSymbol],
    state: &ChartState,
    renderer: &mut dyn Renderer,
    chart_height: f64,
) {
    if compare_symbols.is_empty() {
        return;
    }

    let vp = &state.viewport;
    let chart_width = vp.dimensions.width as f64;
    let visible_time = vp.time_range();
    let time_start = visible_time.start;
    let time_end = visible_time.end;

    let mut series = Vec::new();
    let mut percent_min = 0.0_f64;
    let mut percent_max = 0.0_f64;

    for entry in compare_symbols {
        let visible: Vec<&Candle> = entry
            .candles
            .iter()
            .filter(|candle| candle.time >= time_start && candle.time <= time_end)
            .collect();
        if visible.len() < 2 {
            continue;
        }

        let base_close = visible
            .iter()
            .find(|candle| candle.c.is_finite() && candle.c > 0.0)
            .map(|candle| candle.c);
        let Some(base_close) = base_close else {
            continue;
        };

        let values: Vec<(Seconds, f64)> = visible
            .iter()
            .filter_map(|candle| {
                if candle.c.is_finite() {
                    Some((candle.time, ((candle.c / base_close) - 1.0) * 100.0))
                } else {
                    None
                }
            })
            .collect();

        if values.len() < 2 {
            continue;
        }

        for (_, percent) in &values {
            percent_min = percent_min.min(*percent);
            percent_max = percent_max.max(*percent);
        }

        series.push((entry.symbol.as_str(), entry.color, values));
    }

    if series.is_empty() {
        return;
    }

    let padding = ((percent_max - percent_min).abs() * 0.12).max(1.0);
    percent_min -= padding;
    percent_max += padding;
    let percent_range = (percent_max - percent_min).max(1.0);
    let percent_to_y =
        |percent: f64| chart_height - ((percent - percent_min) / percent_range) * chart_height;

    let axis_color = state.options.text_color.with_alpha(0.65);
    let grid_color = state.options.grid_color.with_alpha(0.45);

    let axis_x = chart_width - 1.0;
    renderer.draw_line(axis_x, 0.0, axis_x, chart_height, axis_color, 1.0);

    for i in 0..=4 {
        let percent = percent_min + (percent_range * i as f64 / 4.0);
        let y = percent_to_y(percent);
        renderer.draw_horizontal_line(y, chart_width - 42.0, chart_width, &grid_color, 1.0);
        renderer.draw_text(
            &format!("{:+.1}%", percent),
            chart_width - 4.0,
            y,
            axis_color,
            10.0,
            crate::rendering::TextAlign::Right,
            crate::rendering::TextBaseline::Middle,
        );
    }

    for (idx, (symbol, color, values)) in series.iter().enumerate() {
        // Über den Bar-Index des **Hauptinstruments** abgebildet, nicht über
        // Zeitstempel: `time_to_x` fragt den Hauptindex. Eine Bar des zweiten
        // Instruments, die in eine Handelspause des ersten fällt, landet damit
        // zwischen dessen Nachbarbars, statt eine Position vorzutäuschen; außer-
        // halb des Bestands wird über die Bar-Dauer extrapoliert.
        let points: Vec<(f64, f64)> = values
            .iter()
            .map(|(time, percent)| (vp.time_to_x(*time), percent_to_y(*percent)))
            .collect();
        renderer.draw_polyline(&points, *color, 1.8);

        if let Some((_, latest_percent)) = values.last() {
            let legend_y = 8.0 + idx as f64 * 15.0;
            renderer.draw_text(
                &format!("{} {:+.2}%", symbol, latest_percent),
                8.0,
                legend_y,
                *color,
                11.0,
                crate::rendering::TextAlign::Left,
                crate::rendering::TextBaseline::Top,
            );
        }
    }
}

/// Zahl an Achse oder Marke in der Schreibweise des Charts (Dezimalkomma auf Wunsch).
pub(crate) fn number_text(state: &ChartState, text: String) -> String {
    if state.options.decimal_comma {
        text.replace('.', ",")
    } else {
        text
    }
}

/// Beschnitt auf die Zeichenfläche von `top` über `height`, beim Aufbau
/// ([`crate::core::Reveal`]) zusätzlich auf den aufgedeckten Bereich der Reihe.
fn set_reveal_clip(state: &ChartState, renderer: &mut dyn Renderer, top: f64, height: f64) {
    let vp = &state.viewport;
    let plot_w = vp.plot_width();
    let (mut left, mut right) = (0.0, plot_w);
    if let Some(reveal) = state.options.reveal {
        if let Some(from) = reveal.from {
            left = vp.bar_to_x(from - 0.5).clamp(0.0, plot_w);
        }
        if let Some(to) = reveal.to {
            right = vp.bar_to_x(to + 0.5).clamp(0.0, plot_w);
        }
    }
    renderer.set_clip(left, top, (right - left).max(0.0), height);
}

/// Breite eines Kerzenkörpers in CSS-Pixeln — dieselbe für Kerzen und Volumen.
fn body_width_css(vp: &crate::core::viewport::Viewport) -> f64 {
    use crate::utils::bar_width::{optimal_candlestick_width, symmetric_bar_width};
    let pixel_ratio = vp.dimensions.pixel_ratio;
    let bar_spacing = vp.bar_width();
    let optimal = if vp.bar_width_ratio > 0.0 {
        bar_spacing * pixel_ratio * vp.bar_width_ratio
    } else {
        optimal_candlestick_width(bar_spacing, pixel_ratio)
    };
    let (width, _) = symmetric_bar_width(optimal, pixel_ratio, false);
    width / pixel_ratio
}

/// Volumen als Histogramm im unteren Teil der Preis-Pane, ab null, gedämpft.
///
/// Es zeichnet, was in den Kerzen steht. Ob dieses Volumen echt ist, entscheidet der
/// Aufrufer: er schaltet `show_volume` nur dort ein, wo eine echte Quelle vorliegt.
fn render_volume(state: &ChartState, renderer: &mut dyn Renderer, main_height: f64) {
    let vp = &state.viewport;
    let visible = state.visible_candles();
    let max_volume = visible.iter().map(|c| c.v).fold(0.0_f64, f64::max);
    if max_volume.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
        return;
    }
    let band = main_height * VOLUME_BAND_SHARE;
    let width = body_width_css(vp).max(1.0);
    let up = state.options.bullish_color.with_alpha(0.3);
    let down = state.options.bearish_color.with_alpha(0.3);
    for candle in visible {
        if candle.v <= 0.0 || !candle.v.is_finite() {
            continue;
        }
        let height = candle.v / max_volume * band;
        let x = vp.time_to_x(candle.time) - width / 2.0;
        let color = if candle.c >= candle.o { up } else { down };
        renderer.fill_rect(x, main_height - height, width, height, color);
    }
}

/// Höhenanteil aller Indikatoren mit eigenem Pane. Overlays zählen nicht mit —
/// sie liegen auf dem Preischart und kosten keine Höhe.
pub fn pane_height_total(indicator_panes: &[IndicatorPane]) -> f64 {
    indicator_panes
        .iter()
        .filter(|pane| pane.has_own_pane())
        .map(|pane| pane.height_fraction)
        .sum()
}

/// Pixel, die der Score-Streifen dem Preischart nimmt: seine Höhe, und ohne
/// Indikator-Pane darunter zusätzlich der Platz von Zeitachse und Zeitleiste — der
/// Streifen sitzt über ihnen, nicht unter ihnen. Mit Panes bleibt deren Geometrie
/// unberührt: der Streifen belegt das Ende des Bereichs über dem ersten Pane.
pub fn strip_reserve_px(state: &ChartState, indicator_panes: &[IndicatorPane]) -> f64 {
    let Some(strip) = &state.score_strip else {
        return 0.0;
    };
    let below = if pane_height_total(indicator_panes) > 0.0 {
        0.0
    } else {
        TIME_AXIS_HEIGHT_PX
            + if state.options.show_scrollbar {
                SCROLLBAR_HEIGHT
            } else {
                0.0
            }
    };
    strip.height + below
}

/// Höhe des Preischarts: der Bereich über den Indikator-Panes abzüglich `strip_reserve`
/// (siehe [`strip_reserve_px`]). Der Streifen nimmt dem Preischart höchstens die Hälfte.
fn main_chart_height(indicator_panes: &[IndicatorPane], height: f64, strip_reserve: f64) -> f64 {
    let indicator_total = pane_height_total(indicator_panes);
    let region = if indicator_total <= 0.0 {
        height
    } else {
        height * (1.0 - indicator_total).max(0.38)
    };
    (region - strip_reserve).max(region * 0.5)
}

/// Anzahl der Töne je Theme. Mehr als acht trennt das Auge nicht mehr.
const PALETTE_SIZE: usize = 8;

/// Farbe der n-ten Linie eines Indikators — acht ruhige Töne je Theme, wie im ruhigen
/// Chart (chartlet). Der Index läuft ringförmig durch die Palette.
fn line_color(index: usize, dark: bool) -> Color {
    const DARK: [(u8, u8, u8); PALETTE_SIZE] = [
        (126, 166, 255),
        (255, 156, 114),
        (154, 167, 189),
        (226, 232, 244),
        (196, 148, 255),
        (240, 205, 110),
        (96, 214, 196),
        (244, 140, 180),
    ];
    const LIGHT: [(u8, u8, u8); PALETTE_SIZE] = [
        (37, 99, 235),
        (194, 65, 12),
        (71, 85, 105),
        (17, 24, 39),
        (126, 34, 206),
        (161, 98, 7),
        (13, 148, 136),
        (190, 24, 93),
    ];
    let (r, g, b) = if dark { DARK } else { LIGHT }[index % PALETTE_SIZE];
    Color::rgba(r, g, b, if index == 0 { 0.95 } else { 0.85 })
}

/// Farbe der n-ten Indikatorlinie: die ersten acht folgen einer gesetzten Palette
/// (`line`, `line2` … `line8`), sonst gilt die Linienpalette des Themes.
fn series_color(state: &ChartState, index: usize) -> Color {
    let own = match index {
        0 => state.options.line_color,
        n => state
            .options
            .extra_line_colors
            .get(n - 1)
            .copied()
            .flatten(),
    };
    match own {
        Some(color) => color.with_alpha(if index == 0 { 0.95 } else { 0.85 }),
        None => line_color(index, is_dark(state)),
    }
}

/// Erster Paletteneintrag eines Indikators. Das n-te Overlay beginnt bei Farbe n, damit zwei
/// Overlays nie dieselbe erste Farbe tragen (EMA und SMA). Panes beginnen stets bei 0 — ihre
/// Farben bleiben stabil, egal was sonst im Chart liegt.
pub(crate) fn color_slot(panes: &[IndicatorPane], pane: &IndicatorPane) -> usize {
    if pane.placement() != IndicatorPlacement::Overlay {
        return 0;
    }
    if let Some(slot) = pane.color_slot {
        return slot;
    }
    panes
        .iter()
        .filter(|p| p.placement() == IndicatorPlacement::Overlay)
        .position(|p| std::ptr::eq(p, pane))
        .unwrap_or(0)
}

/// Farbe einer Linie: Supertrend und Histogramme folgen den Kerzenfarben der Optionen, alles
/// andere der Palette ab Platz `slot_index`.
fn paint_for(state: &ChartState, slot_index: usize, line: &IndicatorLine) -> Color {
    match (line.label, line.kind) {
        ("bullish", _) | (_, LineKind::Histogram) => state.options.bullish_color.with_alpha(0.95),
        ("bearish", _) => state.options.bearish_color.with_alpha(0.95),
        _ => series_color(state, slot_index),
    }
}

/// Ist der Hintergrund dunkel? Entscheidet über die Linienpalette.
fn is_dark(state: &ChartState) -> bool {
    let bg = state.options.background_color;
    u16::from(bg.r) + u16::from(bg.g) + u16::from(bg.b) < 384
}

/// Zeichnet Indikatoren, deren Werte in Preiseinheiten liegen, auf den Preischart.
fn render_overlay_indicators(
    indicator_panes: &[IndicatorPane],
    state: &ChartState,
    renderer: &mut dyn Renderer,
) {
    let vp = &state.viewport;
    let visible_time = vp.time_range();
    for pane in indicator_panes
        .iter()
        .filter(|pane| pane.placement() == IndicatorPlacement::Overlay && !pane.hidden)
    {
        let slot = color_slot(indicator_panes, pane);
        let faded = pane.opacity < 1.0;
        if faded {
            renderer.begin_opacity(pane.opacity);
        }
        for (index, line) in pane.series.lines().enumerate() {
            let segments = visible_segments(line, &visible_time);
            draw_line_shape(
                renderer,
                state,
                line,
                &segments,
                paint_for(state, slot + index, line),
                1.4,
                &|value| vp.price_to_y(value),
            );
        }
        if faded {
            renderer.end_opacity();
        }
    }
}

/// Sichtbare Teilpfade einer Linie: an `breaks` getrennt, auf den Zeitausschnitt
/// beschränkt. Bei [`LineKind::Pivots`] zählt der Eckpunkt vor und nach dem Ausschnitt mit,
/// sonst fehlte die Strecke, die ins Bild läuft.
fn visible_segments(line: &IndicatorLine, range: &TimeRange) -> Vec<Vec<(Seconds, f64)>> {
    let points = &line.points;
    let mut keep: std::ops::Range<usize> = 0..points.len();
    if line.kind == LineKind::Pivots {
        let first = points.partition_point(|(t, _)| *t < range.start);
        let end = points.partition_point(|(t, _)| *t <= range.end);
        keep = first.saturating_sub(1)..(end + 1).min(points.len());
    }

    let mut segments: Vec<Vec<(Seconds, f64)>> = vec![Vec::new()];
    let mut breaks = line.breaks.iter().peekable();
    for (i, point) in points.iter().enumerate() {
        if breaks.next_if(|b| **b <= i).is_some() && !segments.last().is_some_and(Vec::is_empty) {
            segments.push(Vec::new());
        }
        let (time, value) = *point;
        let visible = line.kind == LineKind::Pivots && keep.contains(&i)
            || line.kind != LineKind::Pivots && time >= range.start && time <= range.end;
        if visible && value.is_finite() {
            segments
                .last_mut()
                .expect("mindestens ein Pfad")
                .push(*point);
        }
    }
    segments.retain(|s| !s.is_empty());
    segments
}

/// Zeichnet eine Linie in ihrer Darstellungsart. `y_of` bildet Werte auf y ab — Preisskala
/// beim Overlay, Panoskala im Pane.
fn draw_line_shape(
    renderer: &mut dyn Renderer,
    state: &ChartState,
    line: &IndicatorLine,
    segments: &[Vec<(Seconds, f64)>],
    color: Color,
    width: f64,
    y_of: &dyn Fn(f64) -> f64,
) {
    let vp = &state.viewport;
    match line.kind {
        LineKind::Line | LineKind::Pivots => {
            for segment in segments {
                let points: Vec<(f64, f64)> = segment
                    .iter()
                    .map(|(time, value)| (vp.time_to_x(*time), y_of(*value)))
                    .collect();
                if points.len() >= 2 {
                    renderer.draw_polyline(&points, color, width);
                }
            }
        }
        LineKind::Dots => {
            for (time, value) in segments.iter().flatten() {
                renderer.draw_circle(vp.time_to_x(*time), y_of(*value), 1.8, color);
            }
        }
        LineKind::Histogram => {
            let zero_y = y_of(0.0);
            let bar_w = (vp.bar_width() * 0.7).max(1.0);
            let (up, down) = (state.options.bullish_color, state.options.bearish_color);
            for segment in segments {
                let mut previous: Option<f64> = None;
                for (time, value) in segment {
                    // Schrumpfende Balken heller: der Schwung lässt nach.
                    let shrinking = previous.is_some_and(|p| value.abs() < p.abs());
                    previous = Some(*value);
                    let base = if *value >= 0.0 { up } else { down };
                    let fill = base.with_alpha(if shrinking { 0.45 } else { 0.9 });
                    let y = y_of(*value);
                    renderer.fill_rect(
                        vp.time_to_x(*time) - bar_w / 2.0,
                        y.min(zero_y),
                        bar_w,
                        (y - zero_y).abs().max(1.0),
                        fill,
                    );
                }
            }
        }
    }
}

fn render_footprint_candles(
    footprint_candles: &[FootprintCandle],
    state: &ChartState,
    renderer: &mut dyn Renderer,
    candle_width: f64,
) {
    if footprint_candles.is_empty() || candle_width < 20.0 {
        return;
    }

    let vp = &state.viewport;
    let visible_time = vp.time_range();
    let visible: Vec<&FootprintCandle> = footprint_candles
        .iter()
        .filter(|candle| candle.time >= visible_time.start && candle.time <= visible_time.end)
        .collect();
    if visible.is_empty() {
        return;
    }

    let price_per_pixel = ((vp.price.max - vp.price.min) / vp.price_height())
        .abs()
        .max(0.0000001);
    let bid_color = crate::primitives::Color::rgba(248, 81, 73, 0.72);
    let ask_color = crate::primitives::Color::rgba(63, 185, 80, 0.72);
    let poc_color = crate::primitives::Color::rgba(227, 179, 65, 0.32);
    let text_color = state.options.text_color.with_alpha(0.78);
    let slot_w = candle_width * 0.9;
    let half_slot = slot_w / 2.0;
    let show_delta_text = candle_width >= 42.0;

    for candle in visible {
        if candle.levels.is_empty() {
            continue;
        }

        let cx = vp.time_to_x(candle.time);
        let max_vol = candle.max_level_volume().max(1.0);
        let poc_price = candle.poc_price();
        let row_height = if candle.levels.len() >= 2 {
            let step = (candle.levels[1].price - candle.levels[0].price).abs();
            (step / price_per_pixel).clamp(3.0, 18.0)
        } else {
            8.0
        };

        for level in &candle.levels {
            let y = vp.price_to_y(level.price);
            let y_top = y - row_height / 2.0;

            if poc_price == Some(level.price) {
                renderer.fill_rect(cx - half_slot, y_top, slot_w, row_height, poc_color);
            }

            if level.bid_volume > 0.0 {
                let width = (level.bid_volume / max_vol) * half_slot;
                renderer.fill_rect(
                    cx - width,
                    y_top + 1.0,
                    width,
                    (row_height - 2.0).max(1.0),
                    bid_color,
                );
            }

            if level.ask_volume > 0.0 {
                let width = (level.ask_volume / max_vol) * half_slot;
                renderer.fill_rect(
                    cx,
                    y_top + 1.0,
                    width,
                    (row_height - 2.0).max(1.0),
                    ask_color,
                );
            }

            if show_delta_text {
                let delta = crate::core::FootprintCandle::level_delta(level);
                renderer.draw_text(
                    &format!("{:+.0}", delta),
                    cx,
                    y,
                    text_color,
                    8.0,
                    crate::rendering::TextAlign::Center,
                    crate::rendering::TextBaseline::Middle,
                );
            }
        }
    }
}

fn render_selected_tool_highlights(state: &ChartState, renderer: &mut dyn Renderer) {
    if state.selected_tools.is_empty() {
        return;
    }

    let highlight = crate::primitives::Color::rgba(88, 166, 255, 0.95);
    let fill = crate::primitives::Color::rgba(88, 166, 255, 0.22);

    for tool in state.tool_manager.tools() {
        if !state.selected_tools.iter().any(|id| id == tool.id()) {
            continue;
        }

        let mut min_x = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut min_y = f64::INFINITY;
        let mut max_y = f64::NEG_INFINITY;

        for (handle_index, node) in tool.nodes().iter().enumerate() {
            let x = state.viewport.time_to_x(node.time);
            let y = state.viewport.price_to_y(node.price);
            min_x = min_x.min(x);
            max_x = max_x.max(x);
            min_y = min_y.min(y);
            max_y = max_y.max(y);
            // Der Anker unter dem Zeiger (oder in der Hand) ist größer und gefüllt.
            let hovered = state
                .tool_input
                .hover_handle
                .as_ref()
                .is_some_and(|(id, index)| id == tool.id() && *index == handle_index);
            if hovered {
                renderer.fill_rect(x - 5.0, y - 5.0, 10.0, 10.0, highlight);
            } else {
                renderer.fill_rect(x - 3.0, y - 3.0, 6.0, 6.0, fill);
                renderer.stroke_rect(x - 3.0, y - 3.0, 6.0, 6.0, highlight, 1.0);
            }
        }

        if min_x.is_finite() {
            let pad = 5.0;
            renderer.stroke_rect(
                min_x - pad,
                min_y - pad,
                (max_x - min_x).max(1.0) + pad * 2.0,
                (max_y - min_y).max(1.0) + pad * 2.0,
                highlight,
                1.0,
            );
        }
    }
}

fn render_indicator_panes(
    indicator_panes: &[IndicatorPane],
    state: &ChartState,
    renderer: &mut dyn Renderer,
) -> Vec<super::presentation::PaneFrame> {
    let mut frames = Vec::new();
    if indicator_panes.is_empty() || state.candles().len() < 3 {
        return frames;
    }

    let vp = &state.viewport;
    let width = vp.dimensions.width as f64;
    let height = vp.dimensions.height as f64;
    let indicator_total = pane_height_total(indicator_panes);
    let mut top = height * (1.0 - indicator_total).max(0.38);
    let bg = state.options.background_color.with_alpha(1.0);
    let text = state.options.text_color.with_alpha(0.82);

    // Price axis column width — oscillator content stops here, scale labels go here.
    let price_axis_w = 64.0;
    let content_w = width - price_axis_w;
    // Zeitachse und Zeitleiste liegen unten über dem letzten Pane; seine Zeichenfläche endet
    // darüber, sonst verdecken sie die untersten Werte.
    let plot_limit = height
        - TIME_AXIS_HEIGHT_PX
        - if state.options.show_scrollbar {
            SCROLLBAR_HEIGHT
        } else {
            0.0
        };

    for pane in indicator_panes.iter().filter(|pane| pane.has_own_pane()) {
        let pane_h = (height * pane.height_fraction).max(56.0);

        // Pane und Achsenspalte deckend, ohne Trennlinien: Abstand und Titel genügen.
        renderer.fill_rect(0.0, top, content_w, pane_h, bg);
        renderer.fill_rect(content_w, top, price_axis_w, pane_h, bg);
        // Der Titel steht über dem Pane; darunter beginnt die Zeichenfläche.
        let (plot_top, plot_h) = pane_plot_area(top, pane_h, plot_limit);

        // Alle Linien des Indikators, auf eine gemeinsame Skala gebracht.
        let lines = pane_lines(pane, state);

        if let Some((min_v, max_v)) = pane_value_range(pane, &lines) {
            let span = max_v - min_v;
            let value_to_y = |value: f64| plot_top + plot_h - ((value - min_v) / span) * plot_h;

            let frame = super::presentation::PaneFrame {
                pane_id: pane.pane_id.clone(),
                indicator_id: pane.indicator_id.clone(),
                plot_top,
                plot_h,
                min: min_v,
                max: max_v,
            };
            super::presentation::render_pane_zones(state, renderer, &frame, content_w);
            frames.push(frame);

            // Referenzlinien unter den Werten: Schwellen (RSI 70/30) und Mittellinien.
            for level in pane.series.reference_levels() {
                if level > min_v && level < max_v {
                    draw_reference_line(renderer, value_to_y(level), content_w, text);
                }
            }

            let slot = color_slot(indicator_panes, pane);
            if state.options.reveal.is_some() {
                // Linien dürfen an Ober- und Unterkante etwas überstehen wie ohne Aufbau.
                set_reveal_clip(state, renderer, top, pane_h);
            }
            let faded = pane.opacity < 1.0;
            if faded {
                renderer.begin_opacity(pane.opacity);
            }
            for (index, (line, segments)) in pane.series.lines().zip(&lines).enumerate() {
                draw_line_shape(
                    renderer,
                    state,
                    line,
                    segments,
                    paint_for(state, slot + index, line),
                    if index == 0 { 1.6 } else { 1.2 },
                    &value_to_y,
                );
            }
            if faded {
                renderer.end_opacity();
            }
            if state.options.reveal.is_some() {
                renderer.clear_clip();
            }

            // Gitter und Beschriftung auf glatten Marken des Panes.
            let pane_ticks = ticks::price_ticks(min_v, max_v, (plot_h / 40.0).clamp(2.0, 4.0));
            for value in &pane_ticks.values {
                let y = value_to_y(*value);
                renderer.draw_line(0.0, y, content_w, y, state.options.grid_color, 1.0);
                if y < plot_top + 3.0 || y > plot_top + plot_h - 3.0 {
                    continue;
                }
                renderer.draw_text(
                    &number_text(
                        state,
                        ticks::format_price(*value, pane_ticks.decimals, None),
                    ),
                    width - 6.0,
                    y,
                    text,
                    LABEL_FONT_PX,
                    crate::rendering::TextAlign::Right,
                    crate::rendering::TextBaseline::Middle,
                );
            }
        }

        renderer.draw_text(
            &pane.indicator_id.to_uppercase(),
            8.0,
            top + 4.0,
            text,
            LABEL_FONT_PX,
            crate::rendering::TextAlign::Left,
            crate::rendering::TextBaseline::Top,
        );
        top += pane_h;
    }
    frames
}

/// Sichtbare, endliche Teilpfade aller Linien eines Panes.
fn pane_lines(pane: &IndicatorPane, state: &ChartState) -> Vec<Vec<Vec<(Seconds, f64)>>> {
    let visible_time = state.viewport.time_range();
    pane.series
        .lines()
        .map(|line| visible_segments(line, &visible_time))
        .collect()
}

/// Wertebereich eines Panes samt Rand; `None`, wenn zu wenig sichtbare Punkte da sind.
fn pane_value_range(
    pane: &IndicatorPane,
    lines: &[Vec<Vec<(Seconds, f64)>>],
) -> Option<(f64, f64)> {
    let count = |line: &Vec<Vec<(Seconds, f64)>>| line.iter().map(Vec::len).sum::<usize>();
    if lines.first().map(count).unwrap_or(0) < 2 {
        return None;
    }
    let values = || lines.iter().flatten().flatten().map(|(_, v)| *v);
    let mut min_v = values().fold(f64::INFINITY, f64::min);
    let mut max_v = values().fold(f64::NEG_INFINITY, f64::max);
    if matches!(
        pane.indicator_id.as_str(),
        "rsi" | "stochastic" | "williams_r"
    ) {
        min_v = 0.0;
        max_v = 100.0;
    }
    // Balken wachsen von der Nulllinie: sie gehört in den Bereich.
    if pane
        .series
        .lines()
        .any(|line| line.kind == LineKind::Histogram)
    {
        min_v = min_v.min(0.0);
        max_v = max_v.max(0.0);
    }
    // Rand relativ zur Spanne: eine feste Mindestspanne drückte kleine Werte
    // (MACD bei niedrigen Kursen) zu einer flachen Linie.
    let raw_span = (max_v - min_v).abs();
    let pad = if raw_span > 0.0 {
        raw_span * 0.1
    } else {
        (min_v.abs() * 0.1).max(f64::EPSILON)
    };
    Some((min_v - pad, max_v + pad))
}

/// Gestrichelte Referenzlinie (Schwelle, Mittellinie) über die Breite des Panes.
fn draw_reference_line(renderer: &mut dyn Renderer, y: f64, width: f64, color: Color) {
    const DASH_PX: f64 = 4.0;
    const GAP_PX: f64 = 3.0;
    let color = color.with_alpha(0.45);
    let mut x = 0.0;
    while x < width {
        renderer.draw_line(x, y, (x + DASH_PX).min(width), y, color, 1.0);
        x += DASH_PX + GAP_PX;
    }
}

/// Zeichenfläche eines Panes unter dem Titelstreifen: `(plot_top, plot_h)`.
fn pane_plot_area(top: f64, pane_h: f64, plot_limit: f64) -> (f64, f64) {
    let plot_top = top + PANE_TITLE_BAND_PX;
    let plot_h = (pane_h - PANE_TITLE_BAND_PX)
        .min(plot_limit - plot_top)
        .max(24.0);
    (plot_top, plot_h)
}

/// Kleinster und größter endlicher Wert aller Overlay-Linien im sichtbaren Ausschnitt.
/// Die Auto-Skalierung bezieht sie ein, damit Bänder nicht aus dem Bild ragen.
fn overlay_price_extent(
    indicator_panes: &[IndicatorPane],
    state: &ChartState,
) -> Option<(f64, f64)> {
    let visible_time = state.viewport.time_range();
    let mut extent: Option<(f64, f64)> = None;
    for pane in indicator_panes
        .iter()
        .filter(|pane| pane.placement() == IndicatorPlacement::Overlay && !pane.hidden)
    {
        for line in pane.series.lines() {
            for (time, value) in line.points.iter() {
                if *time < visible_time.start || *time > visible_time.end || !value.is_finite() {
                    continue;
                }
                extent = Some(match extent {
                    Some((lo, hi)) => (lo.min(*value), hi.max(*value)),
                    None => (*value, *value),
                });
            }
        }
    }
    extent
}

/// Preismarken der Achse und ihre Nachkommastellen — von Achse, Gitter und
/// Beschriftungen gemeinsam genutzt, damit alle Zahlen gleich aussehen. Automatisch
/// folgen die Stellen dem Markenabstand, nie weniger als nötig, um benachbarte Marken
/// zu unterscheiden.
pub(crate) fn price_axis_ticks(state: &ChartState) -> (Vec<f64>, usize) {
    let vp = &state.viewport;
    let format = state.price_format;
    let (min, max) = (vp.price.min, vp.price.max);
    let (values, tick_decimals) = if vp.log_scale {
        let step = ticks::nice_step(max - min, TARGET_INTERVALS);
        (vp.log_grid_prices(6), ticks::decimals_of(step))
    } else {
        let t = ticks::price_ticks_snapped(min, max, TARGET_INTERVALS, format.tick_size);
        (t.values, t.decimals)
    };
    let decimals = match (format.decimals, format.tick_size) {
        (Some(decimals), _) => decimals,
        (None, tick) => {
            let from_tick = tick.map_or(0, ticks::decimals_of);
            ticks::distinguishing_decimals(&values, tick_decimals.max(from_tick))
        }
    };
    (values, decimals)
}

/// Zeichen, die eine Preismarke in der Achsbreite trägt (11 px Schrift, 64 px Achse).
const PRICE_TAG_CHARS: usize = 8;

/// Stellen für Fadenkreuz, letzten Kurs und Preislinien: das Format, sonst die
/// Genauigkeit des Instruments aus den Daten (ohne Daten die der Achse).
///
/// Aus den Daten abgeleitete Stellen werden so gekappt, dass die Marke in die
/// Preisachse passt (ungerundete Kurse wie `2081.32131151`), aber nie unter die
/// Stellen der Achsbeschriftung. Ein gesetztes `priceFormat` gilt unverändert.
pub(crate) fn price_label_decimals(state: &ChartState) -> usize {
    let format = state.price_format;
    if let Some(decimals) = format.decimals {
        return decimals;
    }
    let from_tick = format.tick_size.map_or(0, ticks::decimals_of);
    let axis = price_axis_ticks(state).1;
    if state.candles().is_empty() {
        return axis.max(from_tick);
    }
    let top = state
        .candles()
        .iter()
        .map(|c| c.h.abs().max(c.l.abs()))
        .fold(0.0_f64, f64::max);
    let integer_digits = format!("{top:.0}").len();
    let fits = PRICE_TAG_CHARS.saturating_sub(integer_digits + 1);
    state.data_decimals().min(fits.max(axis)).max(from_tick)
}

/// Lesbare Textfarbe (dunkel oder hell) auf einer Füllfarbe.
fn contrast_text(fill: Color) -> Color {
    let luma = 0.299 * f64::from(fill.r) + 0.587 * f64::from(fill.g) + 0.114 * f64::from(fill.b);
    if luma > 150.0 {
        Color::rgba(14, 19, 28, 1.0)
    } else {
        Color::rgba(255, 255, 255, 1.0)
    }
}

/// Marke an der Preisachse: gefüllter Kasten mit Wert, vertikal auf `y` zentriert und in
/// `[top, bottom]` gehalten.
pub(crate) fn draw_price_tag(
    renderer: &mut dyn Renderer,
    width: f64,
    y: f64,
    top: f64,
    bottom: f64,
    text: &str,
    fill: Color,
) {
    let height = f64::from(LABEL_FONT_PX) + 7.0;
    let box_y = (y - height / 2.0).clamp(top, (bottom - height).max(top));
    renderer.fill_rect(
        width - PRICE_AXIS_WIDTH_PX,
        box_y,
        PRICE_AXIS_WIDTH_PX,
        height,
        fill,
    );
    renderer.draw_text(
        text,
        width - 6.0,
        box_y + height / 2.0,
        contrast_text(fill),
        LABEL_FONT_PX,
        crate::rendering::TextAlign::Right,
        crate::rendering::TextBaseline::Middle,
    );
}

/// Farbe des letzten Schlusskurses nach der Richtung der letzten Kerze.
fn last_price_color(state: &ChartState, last: &Candle) -> Color {
    if last.c > last.o {
        state.options.bullish_color
    } else if last.c < last.o {
        state.options.bearish_color
    } else {
        state.options.unchanged_color
    }
}

/// y des letzten Schlusskurses, wenn er im Hauptbereich liegt.
fn last_price_y(state: &ChartState, main_height: f64) -> Option<(f64, Color, f64)> {
    if !state.options.show_last_price {
        return None;
    }
    let last = state.candles().last()?;
    let y = state.viewport.price_to_y(last.c);
    (y.is_finite() && y >= 0.0 && y <= main_height)
        .then(|| (y, last_price_color(state, last), last.c))
}

/// Gestrichelte Linie auf Höhe des letzten Schlusskurses über die Zeichenfläche.
fn render_last_price_line(state: &ChartState, main_height: f64, renderer: &mut dyn Renderer) {
    const DASH_PX: f64 = 4.0;
    const GAP_PX: f64 = 3.0;
    // Beim Aufbau von links verriete die Marke den letzten Kurs vorab.
    if state.options.reveal.is_some_and(|r| r.to.is_some()) {
        return;
    }
    let Some((y, color, _)) = last_price_y(state, main_height) else {
        return;
    };
    let line_color = color.with_alpha(0.8);
    let plot_w = state.viewport.plot_width();
    let mut x = 0.0;
    while x < plot_w {
        renderer.draw_line(x, y, (x + DASH_PX).min(plot_w), y, line_color, 1.0);
        x += DASH_PX + GAP_PX;
    }
}

/// Marke des letzten Schlusskurses an der Preisachse.
fn render_last_price_label(state: &ChartState, main_height: f64, renderer: &mut dyn Renderer) {
    let Some((y, color, price)) = last_price_y(state, main_height) else {
        return;
    };
    let decimals = price_label_decimals(state);
    let width = f64::from(state.viewport.dimensions.width);
    draw_price_tag(
        renderer,
        width,
        y,
        0.0,
        main_height,
        &number_text(
            state,
            ticks::format_price(price, decimals, state.price_format.tick_size),
        ),
        color.with_alpha(1.0),
    );
}

/// Marken des Fadenkreuzes: Preis an der Preisachse (im Hauptbereich oder auf der Skala
/// des Indikator-Panes darunter) und Zeitpunkt unter der Zeitachse.
fn render_crosshair_labels(
    state: &ChartState,
    indicator_panes: &[IndicatorPane],
    main_height: f64,
    renderer: &mut dyn Renderer,
) {
    if !state.options.show_crosshair || !state.crosshair.visible {
        return;
    }
    let vp = &state.viewport;
    let crosshair = &state.crosshair;
    let width = f64::from(vp.dimensions.width);
    let height = f64::from(vp.dimensions.height);
    let plot_w = vp.plot_width();
    if crosshair.x > plot_w {
        return;
    }
    let fill = state.options.crosshair_color.with_alpha(1.0);
    let y = crosshair.y;

    // Preis: Hauptbereich oder Pane unter dem Zeiger.
    if (0.0..=main_height).contains(&y) {
        let decimals = price_label_decimals(state);
        draw_price_tag(
            renderer,
            width,
            y,
            0.0,
            main_height,
            &number_text(
                state,
                ticks::format_price(vp.y_to_price(y), decimals, state.price_format.tick_size),
            ),
            fill,
        );
    } else if let Some(strip) = state
        .score_strip
        .as_ref()
        .filter(|strip| y > main_height && y <= main_height + strip.height)
    {
        // Über dem Score-Streifen: der Wert der Bar unter dem Fadenkreuz.
        let bar = vp.x_to_bar(crosshair.x).round();
        let reading = (bar >= 0.0)
            .then(|| vp.bar_index().index_to_time(bar as usize))
            .flatten()
            .and_then(|time| state.score_at(time));
        if let Some(reading) = reading {
            draw_price_tag(
                renderer,
                width,
                main_height + strip.height / 2.0,
                main_height,
                main_height + strip.height,
                &format!("{:+.2}", reading.value),
                reading.color.with_alpha(1.0),
            );
        }
    } else if let Some((value, decimals, plot_top, plot_bottom)) =
        pane_value_at(state, indicator_panes, y)
    {
        draw_price_tag(
            renderer,
            width,
            y,
            plot_top,
            plot_bottom,
            &number_text(state, ticks::format_price(value, decimals, None)),
            fill,
        );
    }

    // Zeit: an der Kerze, auf der das Fadenkreuz einrastet.
    if vp.bar_count() > 0 {
        let bar = vp
            .x_to_bar(crosshair.x)
            .round()
            .clamp(0.0, vp.bar_count() as f64 - 1.0);
        let x = vp.bar_to_x(bar);
        if let Some(time) = vp.bar_index().index_to_time(bar as usize) {
            let with_time = state.timeframe.duration_secs() < 86_400;
            let label = crate::core::time_axis::crosshair_label(
                time,
                vp.timezone_offset_minutes,
                with_time,
            );
            let box_w = label.chars().count() as f64 * 6.4 + 12.0;
            let box_h = f64::from(LABEL_FONT_PX) + 7.0;
            let box_x = (x - box_w / 2.0).clamp(0.0, (plot_w - box_w).max(0.0));
            let box_y = height - TIME_AXIS_HEIGHT_PX + (TIME_AXIS_HEIGHT_PX - box_h) / 2.0;
            renderer.fill_rect(box_x, box_y, box_w, box_h, fill);
            renderer.draw_text(
                &label,
                box_x + box_w / 2.0,
                box_y + box_h / 2.0,
                contrast_text(fill),
                LABEL_FONT_PX,
                crate::rendering::TextAlign::Center,
                crate::rendering::TextBaseline::Middle,
            );
        }
    }
}

/// Wert auf der Skala des Indikator-Panes bei `y`: `(Wert, Nachkommastellen, plot_top,
/// plot_bottom)`. Dieselbe Geometrie wie `render_indicator_panes`.
fn pane_value_at(
    state: &ChartState,
    indicator_panes: &[IndicatorPane],
    y: f64,
) -> Option<(f64, usize, f64, f64)> {
    if indicator_panes.is_empty() || state.candles().len() < 3 {
        return None;
    }
    let height = f64::from(state.viewport.dimensions.height);
    let mut top = height * (1.0 - pane_height_total(indicator_panes)).max(0.38);
    let plot_limit = height
        - TIME_AXIS_HEIGHT_PX
        - if state.options.show_scrollbar {
            SCROLLBAR_HEIGHT
        } else {
            0.0
        };
    for pane in indicator_panes.iter().filter(|pane| pane.has_own_pane()) {
        let pane_h = (height * pane.height_fraction).max(56.0);
        let (plot_top, plot_h) = pane_plot_area(top, pane_h, plot_limit);
        if y >= plot_top && y <= plot_top + plot_h {
            let (min_v, max_v) = pane_value_range(pane, &pane_lines(pane, state))?;
            let value = min_v + (plot_top + plot_h - y) / plot_h * (max_v - min_v);
            let decimals =
                ticks::price_ticks(min_v, max_v, (plot_h / 40.0).clamp(2.0, 4.0)).decimals;
            return Some((value, decimals, plot_top, plot_top + plot_h));
        }
        top += pane_h;
    }
    None
}

fn render_axes(state: &ChartState, indicator_panes: &[IndicatorPane], renderer: &mut dyn Renderer) {
    let vp = &state.viewport;
    let width = vp.dimensions.width as f64;
    let height = vp.dimensions.height as f64;
    let main_height = main_chart_height(
        indicator_panes,
        height,
        strip_reserve_px(state, indicator_panes),
    );
    let axis_color = state.options.text_color.with_alpha(0.7);
    // Die Achsenspalten sind deckend: der Datenbereich endet vor ihnen.
    let bg = state.options.background_color.with_alpha(1.0);

    let price_axis_w = PRICE_AXIS_WIDTH_PX;
    let time_axis_h = TIME_AXIS_HEIGHT_PX;
    renderer.fill_rect(width - price_axis_w, 0.0, price_axis_w, main_height, bg);
    renderer.fill_rect(0.0, height - time_axis_h, width, time_axis_h, bg);

    // Preismarken: glatte Schritte, gleich viele Nachkommastellen, und bei zu
    // dichter Lage nur jede n-te beschriftet — das Gitter bleibt an allen.
    let (min, max) = (vp.price.min, vp.price.max);
    if max > min {
        let (values, decimals) = price_axis_ticks(state);
        let price_y = |price: f64| {
            if vp.log_scale {
                let (lo, hi) = (min.max(1e-10).ln(), max.max(1e-10).ln());
                (hi - price.max(1e-10).ln()) / (hi - lo) * main_height
            } else {
                (max - price) / (max - min) * main_height
            }
        };
        let gap = match values.as_slice() {
            [a, b, ..] => (price_y(*a) - price_y(*b)).abs(),
            _ => 0.0,
        };
        let stride = ticks::label_stride(gap, MIN_LABEL_GAP_PX).max(1);
        for (index, price) in values.iter().enumerate() {
            let y = price_y(*price);
            // Eine Beschriftung, die am Rand halb abgeschnitten würde, entfällt.
            let edge = f64::from(LABEL_FONT_PX) / 2.0 + 1.0;
            if index % stride != 0 || y < edge || y > main_height - edge {
                continue;
            }
            renderer.draw_text(
                &number_text(
                    state,
                    ticks::format_price(*price, decimals, state.price_format.tick_size),
                ),
                width - 6.0,
                y,
                axis_color,
                LABEL_FONT_PX,
                crate::rendering::TextAlign::Right,
                crate::rendering::TextBaseline::Middle,
            );
        }
    }

    // Ticks stehen an Bars mit Kalendersprung. In gleichen Zeitabständen ginge
    // es auf der Bar-Achse nicht mehr: zwischen zwei benachbarten Bars können
    // fünf Minuten oder ein Wochenende liegen.
    let plot_w = vp.plot_width();
    for tick in crate::core::time_axis::axis_ticks(
        vp.bar_index(),
        vp.bars(),
        plot_w,
        vp.timezone_offset_minutes,
        AXIS_LABEL_WIDTH_PX,
    ) {
        let x = vp.time_to_x(tick.time);
        if x < 0.0 || x > plot_w {
            continue;
        }
        renderer.draw_text(
            &state
                .options
                .time_labels
                .label(&tick, vp.timezone_offset_minutes),
            x,
            height - 4.0,
            axis_color,
            LABEL_FONT_PX,
            crate::rendering::TextAlign::Center,
            crate::rendering::TextBaseline::Bottom,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::Timeframe;

    fn pane(id: &str, indicator: &str) -> IndicatorPane {
        IndicatorPane::new(id, indicator, HashMap::new(), 0.2).unwrap()
    }

    #[test]
    fn instances_of_one_indicator_get_numbered_ids_and_own_colours() {
        let mut panes = vec![];
        for expected in ["pane-ema", "pane-ema-2", "pane-ema-3"] {
            let id = next_pane_id(&panes, "ema");
            assert_eq!(id, expected);
            panes.push(pane(&id, "ema"));
        }
        // Eine frei gewordene Nummer wird wieder vergeben.
        panes.remove(1);
        assert_eq!(next_pane_id(&panes, "ema"), "pane-ema-2");
        assert_eq!(color_slot(&panes, &panes[0]), 0);
        assert_eq!(color_slot(&panes, &panes[1]), 1);
    }

    /// Overlays wie die Demo sie anlegt: Platz beim Anlegen vergeben.
    fn added(panes: &mut Vec<IndicatorPane>, id: &str, indicator: &str) {
        let mut p = pane(id, indicator);
        assign_color_slot(panes, &mut p);
        panes.push(p);
    }

    fn candles_for(n: i64) -> Vec<Candle> {
        (0..n)
            .map(|i| {
                let c = 100.0 + i as f64;
                Candle::new(Seconds(1_000 + i * 300), c, c + 1.0, c - 1.0, c, 10.0)
            })
            .collect()
    }

    #[test]
    fn a_colour_slot_survives_removing_an_earlier_overlay() {
        let mut panes = vec![];
        for id in ["a", "b", "c"] {
            added(&mut panes, id, "ema");
        }
        assert_eq!(color_slot(&panes, &panes[2]), 2);
        panes.remove(0);
        // Früher rutschte "c" auf Platz 1 und wechselte die Farbe.
        assert_eq!(color_slot(&panes, &panes[0]), 1);
        assert_eq!(color_slot(&panes, &panes[1]), 2);
        // Der freie Platz 0 wird als Nächstes vergeben.
        added(&mut panes, "d", "sma");
        assert_eq!(color_slot(&panes, &panes[2]), 0);
        // Umordnen ändert keine Farbe.
        let before: Vec<usize> = panes.iter().map(|p| color_slot(&panes, p)).collect();
        panes.reverse();
        let after: Vec<usize> = panes.iter().map(|p| color_slot(&panes, p)).collect();
        assert_eq!(before.iter().rev().copied().collect::<Vec<_>>(), after);
    }

    #[test]
    fn a_hidden_overlay_is_left_out_of_autoscale_and_values() {
        let mut state = ChartState::new(800, 400, Timeframe::M5);
        let candles = candles_for(40);
        state.set_candles(candles.clone());
        let mut panes = vec![];
        added(&mut panes, "bb", "bollinger");
        update_indicator_panes(&mut panes, &candles);
        let shown = overlay_price_extent(&panes, &state);
        assert!(shown.is_some());

        panes[0].hidden = true;
        assert_eq!(overlay_price_extent(&panes, &state), None);
        // Die Werte laufen weiter: Einblenden ist sofort wieder da.
        update_indicator_panes(&mut panes, &candles);
        assert!(panes[0].series.lines().next().unwrap().points.len() > 10);
        panes[0].hidden = false;
        assert_eq!(overlay_price_extent(&panes, &state), shown);
    }

    #[test]
    fn a_hidden_pane_takes_no_height() {
        let mut panes = vec![pane("rsi", "rsi"), pane("macd", "macd")];
        assert!((pane_height_total(&panes) - 0.4).abs() < 1e-9);
        panes[0].hidden = true;
        assert!((pane_height_total(&panes) - 0.2).abs() < 1e-9);
        assert!(!panes[0].has_own_pane());
        assert!(panes[1].has_own_pane());
    }

    #[test]
    fn values_at_reports_the_drawn_series_and_colours() {
        let state = ChartState::new(800, 400, Timeframe::M5);
        let candles: Vec<Candle> = (0..40)
            .map(|i| {
                let c = 100.0 + i as f64;
                Candle::new(Seconds(1_000 + i * 300), c, c + 1.0, c - 1.0, c, 10.0)
            })
            .collect();
        let mut p = vec![pane("a", "ema"), pane("b", "ema")];
        update_indicator_panes(&mut p, &candles);
        let last = candles.last().unwrap().time;
        let va = p[0].values_at(&state, &p, last);
        let vb = p[1].values_at(&state, &p, last);
        let drawn = p[0].series.values().last().unwrap().1;
        assert_eq!(va[0].value, Some(drawn));
        assert_ne!(va[0].color, vb[0].color, "jede Instanz eine eigene Farbe");
        assert_eq!(va[0].color, p[0].line_colors(&state, &p)[0].2);
        // Einlaufphase: vor dem ersten Wert gibt es keinen.
        assert_eq!(p[0].values_at(&state, &p, Seconds(1_000))[0].value, None);
    }

    #[test]
    fn price_label_decimals_fit_the_axis_unless_a_format_is_set() {
        let mut state = ChartState::new(800, 400, Timeframe::M5);
        let candles: Vec<Candle> = (0..40)
            .map(|i| {
                let c = 2_081.321_311_51 + i as f64 * 0.137_77;
                Candle::new(Seconds(1_000 + i * 300), c, c + 1.0, c - 1.0, c, 10.0)
            })
            .collect();
        state.set_candles(candles);
        assert_eq!(state.data_decimals(), ticks::MAX_DECIMALS);
        let decimals = price_label_decimals(&state);
        let text = ticks::format_price(2_081.321_311_51, decimals, None);
        assert!(
            text.len() <= PRICE_TAG_CHARS,
            "{text} passt nicht in die Achse"
        );
        assert!(decimals >= price_axis_ticks(&state).1);
        // Ein gesetztes Format gilt unverändert.
        state.price_format.decimals = Some(6);
        assert_eq!(price_label_decimals(&state), 6);
    }

    #[test]
    fn price_label_decimals_keep_the_instrument_precision_when_it_fits() {
        let mut state = ChartState::new(800, 400, Timeframe::M5);
        let candles: Vec<Candle> = (0..40)
            .map(|i| {
                let c = 1.0843 + i as f64 * 0.0001;
                Candle::new(Seconds(1_000 + i * 300), c, c + 0.0002, c - 0.0002, c, 10.0)
            })
            .collect();
        state.set_candles(candles);
        assert_eq!(price_label_decimals(&state), 4);
    }

    #[test]
    fn the_palette_has_eight_distinct_colours_per_theme() {
        for dark in [true, false] {
            let colors: Vec<(u8, u8, u8)> = (0..PALETTE_SIZE)
                .map(|i| {
                    let c = line_color(i, dark);
                    (c.r, c.g, c.b)
                })
                .collect();
            let unique: std::collections::HashSet<_> = colors.iter().collect();
            assert_eq!(unique.len(), PALETTE_SIZE);
            assert_eq!(line_color(PALETTE_SIZE, dark).r, colors[0].0, "rotiert");
        }
    }

    #[test]
    fn overlays_start_at_consecutive_colours_and_panes_stay_put() {
        let state = ChartState::new(800, 400, Timeframe::M5);
        let panes = vec![
            pane("rsi", "rsi"),
            pane("ema", "ema"),
            pane("sma", "sma"),
            pane("macd", "macd"),
        ];
        assert_eq!(color_slot(&panes, &panes[1]), 0);
        assert_eq!(color_slot(&panes, &panes[2]), 1);
        assert_eq!(color_slot(&panes, &panes[0]), 0);
        assert_eq!(color_slot(&panes, &panes[3]), 0);

        let dark = is_dark(&state);
        let first = |p: &IndicatorPane| {
            let c = line_color(color_slot(&panes, p), dark);
            (c.r, c.g, c.b)
        };
        assert_ne!(
            first(&panes[1]),
            first(&panes[2]),
            "EMA und SMA nicht gleich"
        );
    }
}
