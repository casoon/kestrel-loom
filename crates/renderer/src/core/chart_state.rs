//! Chart State Management - Central state container for the chart engine

use super::replay::{ReplayInfo, ReplaySession};
use super::types::{Candle, Seconds, SessionConfig, Timeframe};
use super::viewport::{BarRange, PriceRange, TimeRange, Viewport};
use crate::primitives::{CandleStyle, Color};

/// Magnet/snap mode for drawing tool placement
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MagnetMode {
    /// Snapping disabled
    Off,
    /// Snap only when near a candle high or low (within 20px)
    Weak,
    /// Snap to any OHLC level (within 20px)
    Strong,
}

/// Preisformat eines Instruments. Beides leer = automatisch: die Achse nimmt die
/// Stellen aus dem Markenabstand, Fadenkreuz, letzter Kurs und Preislinien die aus den
/// geladenen Daten.
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PriceFormat {
    /// Feste Nachkommastellen aller Preisbeschriftungen.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decimals: Option<usize>,
    /// Kleinste Preisstufe (z. B. `0.25` bei Futures): Marken und Fadenkreuz rasten
    /// auf Vielfache. Ohne `decimals` ergeben sich die Stellen aus ihr.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tick_size: Option<f64>,
}

impl PriceFormat {
    /// Prüft das Format: höchstens 8 Stellen, Tick-Größe endlich und größer null.
    pub fn validate(&self) -> Result<(), String> {
        if self
            .decimals
            .is_some_and(|d| d > crate::utils::ticks::MAX_DECIMALS)
        {
            return Err(format!(
                "decimals höchstens {}",
                crate::utils::ticks::MAX_DECIMALS
            ));
        }
        if self.tick_size.is_some_and(|t| !(t.is_finite() && t > 0.0)) {
            return Err("tickSize muss größer als 0 sein".to_string());
        }
        Ok(())
    }
}

/// Zahl der eigenen Linienfarben nach der ersten (`line2` … `line8`).
pub const EXTRA_LINE_COLORS: usize = 7;

/// Chart configuration
#[derive(Debug, Clone)]
pub struct ChartOptions {
    pub background_color: Color,
    pub grid_color: Color,
    pub text_color: Color,
    pub crosshair_color: Color,
    pub bullish_color: Color,
    pub bearish_color: Color,
    pub unchanged_color: Color,
    /// Farbe der ersten Indikatorlinie; `None` nimmt die Linienpalette des Themes.
    pub line_color: Option<Color>,
    /// Farben der zweiten bis achten Indikatorlinie (`line2` … `line8`); `None` nimmt
    /// die Linienpalette des Themes.
    pub extra_line_colors: [Option<Color>; EXTRA_LINE_COLORS],
    pub candle_style: CandleStyle,
    pub show_grid: bool,
    pub show_crosshair: bool,
    pub show_volume: bool,
    pub sessions: Vec<SessionConfig>,
    pub show_sessions: bool,
    /// Zeitleiste am unteren Rand.
    pub show_scrollbar: bool,
    /// Letzter Schlusskurs als gestrichelte Linie mit Marke an der Preisachse.
    pub show_last_price: bool,
    /// Schriftfamilie aller Beschriftungen in CSS-Schreibweise; `None` nimmt die
    /// Standardschrift des Renderers.
    pub font_family: Option<String>,
    /// Schreibweise der Zeitachse.
    pub time_labels: super::time_axis::TimeLabels,
    /// Weiche Kerzen (abgerundet, getönt) statt pixelgenauer; für Präsentationsbilder.
    pub soft_candles: bool,
    /// Dezimalkomma statt Punkt an Achsen und Marken (`4350,5`).
    pub decimal_comma: bool,
    /// Aufbau: nur dieser Bereich der Reihe wird gezeichnet (siehe [`Reveal`]).
    pub reveal: Option<Reveal>,
}

/// Aufbau eines Charts von links, von rechts oder aus der Mitte.
///
/// `from` und `to` sind Bar-Indizes der ganzen Reihe, auch gebrochen: Bar `i` belegt
/// die Breite von `i − 0,5` bis `i + 0,5`, und gezeichnet wird von `from − 0,5` bis
/// `to + 0,5`. `to: 87.4` zeigt die Bars bis 87 ganz und von Bar 88 die linken 40 %;
/// ein stetig wachsendes `to` lässt Kerzen und Linien gleichmäßig nach rechts wachsen,
/// ein stetig fallendes `from` deckt die Reihe von rechts nach links auf.
///
/// Der Aufbau betrifft nur, was gezeichnet wird. Achsen, Gitter und Preisskala folgen
/// dem ganzen sichtbaren Ausschnitt und stehen still; Indikatoren sind auf der ganzen
/// Reihe gerechnet. Bei kausalen Indikatoren (RSI, gleitende Durchschnitte, MACD …) ist
/// das dasselbe wie eine Rechnung bis zur aufgedeckten Bar; Indikatoren, die Punkte
/// nachträglich setzen (ZigZag, Pivots), zeigen beim Aufbau von links mehr, als zu
/// jener Bar bekannt war — dafür gibt es das Replay.
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reveal {
    #[serde(default)]
    pub from: Option<f64>,
    #[serde(default)]
    pub to: Option<f64>,
}

impl Default for ChartOptions {
    fn default() -> Self {
        Self {
            background_color: Color::rgba(14, 19, 28, 1.0),
            grid_color: Color::rgba(42, 51, 66, 1.0),
            text_color: Color::rgba(232, 237, 246, 1.0),
            crosshair_color: Color::rgba(169, 180, 199, 0.7),
            bullish_color: Color::rgba(153, 246, 228, 1.0),
            bearish_color: Color::rgba(229, 72, 77, 1.0),
            unchanged_color: Color::rgba(169, 180, 199, 1.0), // Doji
            line_color: None,
            extra_line_colors: [None; EXTRA_LINE_COLORS],
            candle_style: CandleStyle::Candlestick,
            show_grid: true,
            show_crosshair: true,
            // Volumen nur auf ausdrücklichen Wunsch des Aufrufers: ob es echt ist,
            // weiß der Chart nicht.
            show_volume: false,
            sessions: Vec::new(),
            show_sessions: false,
            show_scrollbar: true,
            show_last_price: true,
            font_family: None,
            time_labels: super::time_axis::TimeLabels::Iso,
            soft_candles: false,
            decimal_comma: false,
            reveal: None,
        }
    }
}

/// Eigene Farben für den Chart. Nur gesetzte Felder ändern etwas; der Rest bleibt,
/// wie er ist.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Palette {
    /// Hintergrund
    pub bg: Option<Color>,
    /// Gitterlinien
    pub grid: Option<Color>,
    /// Schrift und Achsenbeschriftung
    pub text: Option<Color>,
    /// Kerze steigend
    pub up: Option<Color>,
    /// Kerze fallend
    pub down: Option<Color>,
    /// Erste Indikatorlinie (weitere Linien behalten die Töne des Themes)
    pub line: Option<Color>,
    /// Fadenkreuz
    pub crosshair: Option<Color>,
    /// Kerze unverändert (Doji)
    pub unchanged: Option<Color>,
    /// Zweite bis achte Indikatorlinie (`line2` … `line8`)
    pub lines: [Option<Color>; EXTRA_LINE_COLORS],
}

impl Palette {
    /// Liest ein Palette-Objekt aus JSON (`{"bg": "#0e131c", ...}`); unbekannte Felder
    /// und ungültige Farben sind Fehler.
    pub fn from_json(json: &str) -> Result<Self, String> {
        let map: std::collections::HashMap<String, String> =
            serde_json::from_str(json).map_err(|e| format!("Palette: {e}"))?;
        Self::from_map(&map)
    }

    /// Wie [`Palette::from_json`], aus einer schon gelesenen Zuordnung.
    pub fn from_map(map: &std::collections::HashMap<String, String>) -> Result<Self, String> {
        let mut palette = Palette::default();
        for (key, value) in map {
            let color = Color::from_hex(value).map_err(|e| format!("Palette {key}: {e}"))?;
            let slot = match key.as_str() {
                "bg" => &mut palette.bg,
                "grid" => &mut palette.grid,
                "text" => &mut palette.text,
                "up" => &mut palette.up,
                "down" => &mut palette.down,
                "line" => &mut palette.line,
                "crosshair" => &mut palette.crosshair,
                "unchanged" => &mut palette.unchanged,
                other => match line_slot(other) {
                    Some(i) => &mut palette.lines[i],
                    None => return Err(format!("Palette: unbekanntes Feld {other}")),
                },
            };
            *slot = Some(color);
        }
        Ok(palette)
    }
}

impl ChartOptions {
    /// Setzt die Farben des dunklen oder hellen Themes.
    ///
    /// Ruhige Palette: neutrale Fläche, kontrastarmes Gitter, Auf/Ab in zwei Farben,
    /// die auch in Graustufen und bei Farbsehschwäche auseinanderliegen. Ein
    /// Themenwechsel verwirft die Linienfarbe einer früheren Palette.
    pub fn apply_theme(&mut self, dark: bool) {
        if dark {
            self.background_color = Color::rgba(14, 19, 28, 1.0);
            self.grid_color = Color::rgba(42, 51, 66, 1.0);
            self.text_color = Color::rgba(232, 237, 246, 1.0);
            self.crosshair_color = Color::rgba(169, 180, 199, 0.7);
            self.bullish_color = Color::rgba(153, 246, 228, 1.0);
            self.bearish_color = Color::rgba(229, 72, 77, 1.0);
            self.unchanged_color = Color::rgba(169, 180, 199, 1.0);
        } else {
            self.background_color = Color::rgba(255, 255, 255, 1.0);
            self.grid_color = Color::rgba(217, 222, 232, 1.0);
            self.text_color = Color::rgba(23, 32, 51, 1.0);
            self.crosshair_color = Color::rgba(102, 112, 133, 0.7);
            self.bullish_color = Color::rgba(10, 79, 73, 1.0);
            self.bearish_color = Color::rgba(208, 58, 15, 1.0);
            self.unchanged_color = Color::rgba(102, 112, 133, 1.0);
        }
        self.line_color = None;
        self.extra_line_colors = [None; EXTRA_LINE_COLORS];
    }

    /// Übernimmt die gesetzten Farben der Palette.
    pub fn apply_palette(&mut self, palette: &Palette) {
        if let Some(c) = palette.bg {
            self.background_color = c;
        }
        if let Some(c) = palette.grid {
            self.grid_color = c;
        }
        if let Some(c) = palette.text {
            self.text_color = c;
        }
        if let Some(c) = palette.up {
            self.bullish_color = c;
        }
        if let Some(c) = palette.down {
            self.bearish_color = c;
        }
        if let Some(c) = palette.line {
            self.line_color = Some(c);
        }
        if let Some(c) = palette.crosshair {
            self.crosshair_color = c;
        }
        if let Some(c) = palette.unchanged {
            self.unchanged_color = c;
        }
        for (slot, color) in self.extra_line_colors.iter_mut().zip(palette.lines) {
            if color.is_some() {
                *slot = color;
            }
        }
    }
}

/// `line2` … `line8` → Platz 0 … 6 in [`Palette::lines`].
fn line_slot(key: &str) -> Option<usize> {
    let n: usize = key.strip_prefix("line")?.parse().ok()?;
    (2..=EXTRA_LINE_COLORS + 1).contains(&n).then(|| n - 2)
}

/// Crosshair state
#[derive(Debug, Clone, Copy)]
pub struct CrosshairState {
    pub visible: bool,
    pub x: f64,
    pub y: f64,
    pub time: Seconds,
    pub price: f64,
}

impl Default for CrosshairState {
    fn default() -> Self {
        Self {
            visible: false,
            x: 0.0,
            y: 0.0,
            time: Seconds::default(),
            price: 0.0,
        }
    }
}

/// Interaction state for tracking mouse/touch input
#[derive(Debug, Clone, PartialEq, Default)]
pub enum InteractionState {
    #[default]
    Idle,
    Panning {
        start_x: f64,
        start_y: f64,
    },
    Selecting {
        start_x: f64,
        start_y: f64,
    },
    ScalingPrice {
        start_y: f64,                    // Inverted Y coordinate from start
        initial_price_range: PriceRange, // Snapshot of price range
    },
    ScalingTime {
        start_x: f64,           // X coordinate from start
        initial_bars: BarRange, // Schnappschuss des Bar-Ausschnitts
    },
    /// Der Griff der Zeitleiste wird gezogen.
    DraggingScrollbar {
        /// Wo im Griff gepackt wurde, in Bars ab dessen linkem Rand — damit der
        /// Griff nicht unter dem Zeiger wegspringt.
        grab_offset_bars: f64,
    },
    /// Ein Rand des Griffs wird gezogen (zoomen).
    ResizingScrollbar {
        /// `true` = linker Rand.
        start_edge: bool,
    },
}

/// Main chart state container
pub struct ChartState {
    pub viewport: Viewport,
    /// Der Kerzensatz. **Privat**, weil der Bar-Index des Viewports mit ihm
    /// synchron bleiben muss: jeder Schreibweg geht über [`ChartState::set_candles`]
    /// oder [`ChartState::add_candle`], und beide schreiben den Index mit fort.
    /// Dasselbe Muster wie `apply_dimensions` gegen B4 — ein Desync ist damit
    /// nicht formulierbar, statt nur unwahrscheinlich.
    candles: Vec<Candle>,
    pub options: ChartOptions,
    pub crosshair: CrosshairState,
    pub interaction: InteractionState,
    pub timeframe: Timeframe,
    pub tool_manager: crate::tools::ToolManager,
    pub selected_tools: Vec<String>,
    /// Bereitliegendes Werkzeug, Vorschau, laufende Änderung und Verlauf.
    pub tool_input: crate::tools::ToolInput,
    pub magnet_mode: MagnetMode,
    /// Marker an Kerzen, vom Einbettenden gesetzt.
    pub markers: Vec<super::annotations::Marker>,
    /// Preislinien, vom Einbettenden gesetzt; ziehbare melden ihre Bewegung über
    /// [`ChartState::take_price_line_events`].
    pub price_lines: Vec<super::annotations::PriceLine>,
    /// Regime-Bänder hinter den Kerzen, vom Einbettenden gesetzt.
    pub regime: Vec<super::explain::RegimeBand>,
    /// Score-Streifen unter dem Preischart, vom Einbettenden gesetzt.
    pub score_strip: Option<super::explain::ScoreStrip>,
    /// Zonen, Fokus, Wertmarken und Quellenzeile eines Erklärbildes.
    pub presentation: super::presentation::PresentationLayer,
    /// Überlagerung eines höheren Zeitrahmens, vom Einbettenden gesetzt.
    pub(super) htf: Option<super::htf::HtfOverlay>,
    /// Zeit des Fadenkreuzes eines verknüpften Charts: eine senkrechte Linie, ohne Marken.
    foreign_crosshair: Option<Seconds>,
    /// Preisformat des Instruments (`view.priceFormat`).
    pub price_format: PriceFormat,
    /// Größte Stellenzahl der geladenen OHLC-Werte, höchstens 8.
    data_decimals: usize,
    /// Laufendes Replay: die verborgene Serie und die Ansicht davor.
    replay: Option<ReplaySession>,
    /// Zählt jede Änderung des Replay-Zustands, damit die Einbettung `onReplay` meldet,
    /// ohne zu fragen.
    replay_revision: u32,
    pub(super) price_line_drag: Option<super::annotations::PriceLineDrag>,
    pub(super) price_line_events: Vec<super::annotations::PriceLineEvent>,
    dirty: bool,
}

impl ChartState {
    pub fn new(width: u32, height: u32, timeframe: Timeframe) -> Self {
        let mut viewport = Viewport::new(width, height);
        viewport.set_timeframe(timeframe);
        // `render_chart` zeichnet die Preisachse immer; der Datenbereich endet davor.
        viewport.axis_inset = crate::core::chart_renderer::PRICE_AXIS_WIDTH_PX;

        Self {
            viewport,
            candles: Vec::new(),
            options: ChartOptions::default(),
            crosshair: CrosshairState::default(),
            interaction: InteractionState::default(),
            timeframe,
            tool_manager: crate::tools::ToolManager::new(),
            selected_tools: Vec::new(),
            tool_input: crate::tools::ToolInput::default(),
            magnet_mode: MagnetMode::Off,
            markers: Vec::new(),
            price_lines: Vec::new(),
            regime: Vec::new(),
            score_strip: None,
            presentation: Default::default(),
            htf: None,
            foreign_crosshair: None,
            price_format: PriceFormat::default(),
            data_decimals: 0,
            replay: None,
            replay_revision: 0,
            price_line_drag: None,
            price_line_events: Vec::new(),
            dirty: true,
        }
    }

    /// Wechselt den Zeitrahmen zur Laufzeit.
    ///
    /// Der Zeitrahmen bestimmt die Bar-Dauer, mit der Achse und Werkzeuge über die
    /// Daten hinaus rechnen, und die Schritte der Zeitachse. `pub timeframe` allein
    /// zu setzen, ließe den Viewport bei der alten Dauer. Die Kerzen bleiben, wie sie
    /// sind — wer einen anderen Zeitrahmen zeigt, setzt danach die passenden.
    pub fn set_timeframe(&mut self, timeframe: Timeframe) {
        self.timeframe = timeframe;
        self.viewport.set_timeframe(timeframe);
        // Ein höherer Zeitrahmen, der nicht mehr höher ist, fällt weg.
        if self
            .htf
            .as_ref()
            .is_some_and(|htf| htf.timeframe.duration_secs() <= timeframe.duration_secs())
        {
            self.htf = None;
        }
        self.mark_dirty();
    }

    /// Lesezugriff auf den Kerzensatz.
    pub fn candles(&self) -> &[Candle] {
        &self.candles
    }

    /// Setzt das Preisformat; bei einem ungültigen bleibt das bisherige.
    pub fn set_price_format(&mut self, format: PriceFormat) -> Result<(), String> {
        format.validate()?;
        self.price_format = format;
        self.mark_dirty();
        Ok(())
    }

    /// Stellenzahl des Instruments, abgeleitet aus den geladenen OHLC-Werten.
    pub fn data_decimals(&self) -> usize {
        self.data_decimals
    }

    fn candle_decimals(candle: &Candle, so_far: usize) -> usize {
        let mut decimals = so_far;
        for value in [candle.o, candle.h, candle.l, candle.c] {
            if decimals >= crate::utils::ticks::MAX_DECIMALS {
                break;
            }
            decimals = decimals.max(crate::utils::ticks::decimals_of(value));
        }
        decimals
    }

    fn note_precision(&mut self, candle: &Candle) {
        self.data_decimals = Self::candle_decimals(candle, self.data_decimals);
    }

    fn recompute_precision(&mut self) {
        self.data_decimals = self
            .candles
            .iter()
            .fold(0, |acc, candle| Self::candle_decimals(candle, acc));
    }

    /// Set candle data and auto-fit viewport
    pub fn set_candles(&mut self, candles: Vec<Candle>) {
        // Neue Daten gewinnen: ein laufendes Replay endet, ohne die alte Serie zurückzulegen.
        if self.replay.take().is_some() {
            self.replay_revision = self.replay_revision.wrapping_add(1);
        }
        self.candles = candles;
        self.recompute_precision();
        self.viewport.sync_bars(&self.candles);
        if !self.candles.is_empty() {
            self.fit_to_data();
        }
        self.mark_dirty();
    }

    /// Ersetzt den Kerzensatz bei laufendem Betrieb, ohne den Ausschnitt anzufassen.
    ///
    /// `set_candles` passt Zeit- und Preisbereich auf den ganzen Satz an — bei jedem
    /// Tick. Wer gezoomt oder verschoben hat, verlöre seinen Ausschnitt. Hier bleibt
    /// er stehen; nur wer den neuesten Bar im Blick hatte, dessen Ausschnitt läuft
    /// mit den neuen Bars mit. Der Preisbereich wächst nur, wenn eine neue Kerze
    /// ihn sprengt, und nur solange er nicht gesperrt ist.
    pub fn replace_candles_keep_view(&mut self, candles: Vec<Candle>) {
        self.replay_stop();
        if self.candles.is_empty() || candles.is_empty() {
            self.set_candles(candles);
            return;
        }
        let old_count = self.viewport.bar_count() as f64;
        let bars = self.viewport.bars();
        // Der neueste Bar liegt im Bild (oder rechts davon im Leerraum).
        let following = bars.last >= old_count - 1.0;

        self.candles = candles;
        self.recompute_precision();
        self.viewport.sync_bars(&self.candles);

        let new_count = self.viewport.bar_count() as f64;
        if following && new_count != old_count {
            let shift = new_count - old_count;
            self.viewport
                .set_bars(bars.first + shift, bars.last + shift);
        } else {
            self.viewport.set_bars(bars.first, bars.last);
        }

        if !self.viewport.price_locked {
            let first = self.viewport.bars().first.max(0.0).floor() as usize;
            let last = self.viewport.bars().last.max(0.0).ceil() as usize;
            let visible = self
                .candles
                .iter()
                .skip(first)
                .take(last.saturating_sub(first) + 1);
            let (mut low, mut high) = (f64::MAX, f64::MIN);
            for candle in visible {
                low = low.min(candle.l);
                high = high.max(candle.h);
            }
            if low <= high {
                let padding = (high - low) * 0.05;
                let price = &mut self.viewport.price;
                price.min = price.min.min(low - padding);
                price.max = price.max.max(high + padding);
            }
        }
        self.mark_dirty();
    }

    /// Add a single candle (for real-time updates)
    pub fn add_candle(&mut self, candle: Candle) {
        self.replay_stop();
        let time = candle.time;
        self.note_precision(&candle);
        // Check if we should update the last candle or add a new one
        if let Some(last) = self.candles.last_mut() {
            if last.time == candle.time {
                *last = candle;
            } else {
                self.candles.push(candle);
            }
        } else {
            self.candles.push(candle);
        }
        // Fortschreiben statt neu aufbauen: `sync_bars` wäre je Tick eine
        // O(n)-Kopie des gesamten Zeitstempelsatzes.
        self.viewport.push_bar(time);
        self.mark_dirty();
    }

    // ========== Replay ==========

    /// Beginnt ein Replay bei der Bar, die `from_time` enthält (die letzte Bar mit
    /// `time <= from_time`): bis dahin sieht der Chart die Daten, der Rest liegt
    /// beiseite. Läuft schon eines, springt es auf den neuen Punkt; die Ansicht vor dem
    /// ersten Start bleibt die, zu der `replay_stop` zurückkehrt. Gibt es keine Bar bis
    /// `from_time`, bleibt alles, wie es war.
    pub fn replay_start(&mut self, from_time: Seconds) -> Result<(), String> {
        let source = self.replay.as_ref().map_or(&self.candles, |s| &s.full);
        let count = source.partition_point(|c| c.time <= from_time);
        if count == 0 {
            return Err(format!(
                "Replay-Start {} liegt vor der ersten Kerze oder es gibt keine",
                from_time.get()
            ));
        }
        let session = self.replay.take().unwrap_or_else(|| ReplaySession {
            full: std::mem::take(&mut self.candles),
            bars: self.viewport.bars(),
            price: self.viewport.price,
        });
        let total = session.full.len() as f64;
        // Die Ansicht springt an den Replay-Punkt: gleiche Breite, der Leerraum rechts
        // vom neuesten Bar bleibt, wie er war (nie negativ).
        let offset = (session.bars.last - (total - 0.5)).max(0.0);
        self.candles = session.full[..count].to_vec();
        self.replay = Some(session);
        self.recompute_precision();
        self.viewport.sync_bars(&self.candles);
        self.viewport.set_right_offset(offset);
        self.replay_changed();
        Ok(())
    }

    /// Zeigt `n` Bars mehr. Gibt `true`, wenn sich etwas bewegt hat (am Ende der Serie
    /// nicht). Ohne laufendes Replay ein Fehler.
    pub fn replay_step(&mut self, n: usize) -> Result<bool, String> {
        let session = self.replay.take().ok_or("Kein Replay aktiv")?;
        let old = self.candles.len();
        let new = old.saturating_add(n).min(session.full.len());
        let following = self.following_newest();
        for candle in &session.full[old..new] {
            self.note_precision(candle);
            self.candles.push(candle.clone());
            self.viewport.push_bar(candle.time);
        }
        self.replay = Some(session);
        Ok(self.replay_moved(old, following))
    }

    /// Nimmt `n` Bars zurück, höchstens bis auf die erste. Die Serie wird gekürzt; die
    /// Indikatoren bauen sich daraufhin vom Anfang der Warm-up-Phase neu auf — bewusst
    /// kein Zurückrechnen, damit zurück und wieder vor dieselben Werte ergeben wie vor.
    /// Gibt `true`, wenn sich etwas bewegt hat.
    pub fn replay_back(&mut self, n: usize) -> Result<bool, String> {
        if self.replay.is_none() {
            return Err("Kein Replay aktiv".into());
        }
        let old = self.candles.len();
        let new = old.saturating_sub(n).max(1);
        let following = self.following_newest();
        self.candles.truncate(new);
        self.recompute_precision();
        self.viewport.sync_bars(&self.candles);
        Ok(self.replay_moved(old, following))
    }

    /// Beendet das Replay: die ganze Serie und die Ansicht vor dem Start kommen zurück.
    /// Ohne laufendes Replay ohne Wirkung.
    pub fn replay_stop(&mut self) {
        let Some(session) = self.replay.take() else {
            return;
        };
        self.candles = session.full;
        self.recompute_precision();
        self.viewport.sync_bars(&self.candles);
        self.viewport
            .set_bars(session.bars.first, session.bars.last);
        self.viewport.price = session.price;
        self.replay_changed();
    }

    /// Zustand des Replays.
    pub fn replay_info(&self) -> ReplayInfo {
        match &self.replay {
            Some(session) => ReplayInfo {
                active: true,
                index: self.candles.len().saturating_sub(1),
                time: self.candles.last().map(|c| c.time.get()),
                total: session.full.len(),
            },
            None => ReplayInfo {
                active: false,
                index: 0,
                time: None,
                total: self.candles.len(),
            },
        }
    }

    /// Zähler, der bei jeder Änderung des Replay-Zustands weiterläuft.
    pub fn replay_revision(&self) -> u32 {
        self.replay_revision
    }

    /// Liegt der neueste Bar im Bild (oder rechts davon im Leerraum)? Dann folgt die
    /// Ansicht ihm, wie bei Live-Daten.
    fn following_newest(&self) -> bool {
        self.viewport.bars().last >= self.viewport.bar_count() as f64 - 1.0
    }

    /// Schluss eines Schritts: die Ansicht folgt dem neuesten Bar um dieselbe
    /// Verschiebung wie bei Live-Daten, sonst bleibt sie stehen.
    fn replay_moved(&mut self, old_count: usize, following: bool) -> bool {
        let new_count = self.candles.len();
        if new_count == old_count {
            return false;
        }
        let bars = self.viewport.bars();
        if following {
            let shift = new_count as f64 - old_count as f64;
            self.viewport
                .set_bars(bars.first + shift, bars.last + shift);
        } else {
            self.viewport.set_bars(bars.first, bars.last);
        }
        self.replay_changed();
        true
    }

    fn replay_changed(&mut self) {
        self.replay_revision = self.replay_revision.wrapping_add(1);
        self.mark_dirty();
    }

    /// Fit viewport to show all data
    pub fn fit_to_data(&mut self) {
        if self.candles.is_empty() {
            return;
        }

        let time_start = self.candles.first().unwrap().time;
        let time_end = self.candles.last().unwrap().time;

        let price = padded_price_range(&self.candles, None);

        self.viewport.fit_to_data(
            TimeRange {
                start: time_start,
                end: time_end,
            },
            price,
        );

        self.mark_dirty();
    }

    /// Auto-Skalierung: passt den Preisbereich an die sichtbaren Kerzen an.
    ///
    /// Dieselbe Rechnung wie [`ChartState::fit_to_data`], nur über den Ausschnitt —
    /// nach dem Einpassen auf alle Daten ändert sie also nichts. Gilt nur, solange
    /// die Preisskala nicht gesperrt ist; vertikales Verschieben oder Ziehen an der
    /// Preisachse sperrt sie, ein Doppelklick gibt sie wieder frei. `render_chart`
    /// ruft das je Frame, damit Zoom, Verschieben, Zeitleiste, Nachlauf und neue
    /// Kerzen nicht jeder für sich daran denken müssen.
    pub fn fit_price_to_visible(&mut self) {
        self.fit_price_to_visible_with(None);
    }

    /// Wie [`ChartState::fit_price_to_visible`], bezieht aber zusätzlich eine Spanne
    /// `(min, max)` ein — etwa die Werte von Overlay-Indikatoren im Ausschnitt, damit
    /// Bänder (Bollinger, Keltner, Donchian) nicht abgeschnitten werden. Nicht endliche
    /// Enden der Spanne zählen nicht.
    pub fn fit_price_to_visible_with(&mut self, extra: Option<(f64, f64)>) {
        if self.viewport.price_locked {
            return;
        }
        let visible = self.visible_candles();
        if visible.is_empty() {
            return;
        }
        self.viewport.price = padded_price_range(visible, extra);
    }

    /// Resize the chart
    pub fn resize(&mut self, width: u32, height: u32) {
        let pixel_ratio = self.viewport.dimensions.pixel_ratio;
        self.apply_dimensions(width, height, pixel_ratio);
    }

    /// Setzt Maße samt Pixelverhältnis — und markiert den Zustand als verändert.
    ///
    /// Der einzige Weg, die Maße zu ändern. Vorher setzte die WASM-Fassade sie im
    /// Zweig mit angehängtem Renderer direkt am Viewport und vergaß dabei
    /// `mark_dirty()`; da der Browser den Canvas beim Setzen von `width`/`height`
    /// löscht und der nächste `render()` bei sauberem Zustand sofort zurückkehrt,
    /// blieb der Chart nach jeder Größenänderung leer. Über diesen Weg ist der
    /// Fehler nicht mehr formulierbar.
    pub fn apply_dimensions(&mut self, width: u32, height: u32, pixel_ratio: f64) {
        self.viewport.set_dimensions(width, height, pixel_ratio);
        self.mark_dirty();
    }

    /// Pan the viewport.
    ///
    /// Vertikales Verschieben sperrt die Preisskala — sonst zöge das nächste
    /// `fit_to_data()` (jede eintreffende Kerze) den Ausschnitt sofort wieder
    /// zurück. `reset_view()` hebt die Sperre auf.
    pub fn pan(&mut self, delta_x: i32, delta_y: i32) {
        self.viewport.pan(delta_x, delta_y);
        if delta_y != 0 {
            self.viewport.price_locked = true;
        }
        self.mark_dirty();
    }

    /// Setzt den sichtbaren Bar-Ausschnitt und markiert den Zustand als verändert.
    pub fn set_bars(&mut self, first: f64, last: f64) {
        self.viewport.set_bars(first, last);
        self.mark_dirty();
    }

    /// Wird gerade an der Zeitleiste gezogen?
    pub fn is_scrolling(&self) -> bool {
        matches!(
            self.interaction,
            InteractionState::DraggingScrollbar { .. } | InteractionState::ResizingScrollbar { .. }
        )
    }

    /// Cursor-Form über der Zeitleiste — `None`, wenn der Zeiger woanders ist.
    ///
    /// Der Kern zeichnet nur; die Einbindung setzt daraus `canvas.style.cursor`.
    /// Vorher gab es keine Trefferabfrage über die Fassade, also ließ sich die
    /// Greifhand am Griff von außen nicht anzeigen.
    pub fn scrollbar_cursor(&self, x: f64, y: f64) -> Option<&'static str> {
        if !self.options.show_scrollbar || self.viewport.bar_count() == 0 {
            return None;
        }

        if self.is_scrolling() {
            return Some("grabbing");
        }

        let geometry = super::chart_renderer::scrollbar_geometry(
            self.viewport.dimensions.width as f64,
            self.viewport.dimensions.height as f64,
        );
        geometry
            .hit(self.viewport.bars(), self.viewport.bar_count(), x, y)
            .map(super::scrollbar::ScrollbarHit::cursor)
    }

    /// Setzt die Ansicht zurück: Preissperre lösen und auf die Daten einpassen.
    pub fn reset_view(&mut self) {
        self.viewport.price_locked = false;
        self.fit_to_data();
    }

    /// Skaliert die Preisachse um die Mitte (`factor > 1` streckt den Bereich) und
    /// sperrt die Auto-Skalierung — sonst zöge sie den Bereich im nächsten Frame zurück.
    pub fn scale_price(&mut self, factor: f64) {
        self.viewport.scale_price_around_center(factor);
        self.viewport.price_locked = true;
        self.mark_dirty();
    }

    /// Schaltet die Auto-Skalierung wieder ein und passt den Preis an den Ausschnitt an.
    pub fn reset_price_scale(&mut self) {
        self.viewport.price_locked = false;
        self.fit_price_to_visible();
        self.mark_dirty();
    }

    /// Zoomt die Zeit um den rechten Rand des Bildes.
    pub fn zoom_time_right_edge(&mut self, factor: f64) {
        self.viewport.zoom_right_edge(factor);
        self.mark_dirty();
    }

    /// Zoom the viewport
    pub fn zoom(&mut self, factor: f64, center_x: Option<u32>) {
        self.viewport.zoom(factor, center_x);
        self.mark_dirty();
    }

    /// Update crosshair position
    pub fn update_crosshair(&mut self, x: f64, y: f64) {
        self.crosshair.visible = true;
        self.crosshair.x = x;
        self.crosshair.y = y;
        self.crosshair.time = self.viewport.x_to_time(x);
        self.crosshair.price = self.viewport.y_to_price(y);
        self.mark_dirty();
    }

    /// Hide crosshair
    pub fn hide_crosshair(&mut self) {
        self.crosshair.visible = false;
        self.mark_dirty();
    }

    /// Setzt das Fadenkreuz eines verknüpften Charts auf eine Zeit oder nimmt es weg.
    /// Es erscheint als senkrechte Linie auf der Bar, die die Zeit enthält (sonst an der
    /// Zeit selbst), ohne Preis- und Zeitmarke — und nur, solange kein eigenes
    /// Fadenkreuz sichtbar ist. Markiert nur bei einer Änderung zum Neuzeichnen.
    pub fn set_crosshair_time(&mut self, time: Option<Seconds>) {
        if self.foreign_crosshair != time {
            self.foreign_crosshair = time;
            self.mark_dirty();
        }
    }

    /// Zeit des fremden Fadenkreuzes, falls gesetzt.
    pub fn crosshair_time(&self) -> Option<Seconds> {
        self.foreign_crosshair
    }

    /// Sichtbarer Bar-Bereich als Index-Paar (einschließlich Start, ausschließlich
    /// Ende), auf den Kerzensatz geklemmt.
    pub fn visible_bar_range(&self) -> (usize, usize) {
        let n = self.candles.len();
        if n == 0 {
            return (0, 0);
        }
        let bars = self.viewport.bars();
        let first = bars.first.floor().clamp(0.0, n as f64) as usize;
        let last = (bars.last.ceil() + 1.0).clamp(0.0, n as f64) as usize;
        (first.min(last), last)
    }

    /// Get candles visible in current viewport.
    ///
    /// Ein Slice, keine Sammlung von Referenzen: auf der Bar-Achse sind die
    /// sichtbaren Kerzen ein zusammenhängender Abschnitt, also braucht es dafür
    /// weder einen Filterdurchlauf über alle Kerzen noch eine Allokation.
    pub fn visible_candles(&self) -> &[Candle] {
        let (first, last) = self.visible_bar_range();
        &self.candles[first..last]
    }

    /// Find candle at a given time
    pub fn candle_at_time(&self, time: Seconds) -> Option<&Candle> {
        self.candles.iter().find(|c| c.time == time)
    }

    /// Kerze an einer Bildschirmspalte — ein Direktzugriff statt einer Zeitsuche.
    ///
    /// Vorher suchte diese Funktion nach Kerzen innerhalb einer halben Bar-Dauer
    /// **in Zeit**. Neben einer Handelspause traf das die falsche Kerze oder gar
    /// keine, weil dort zwischen zwei benachbarten Bars Stunden liegen.
    pub fn candle_at_x(&self, x: f64) -> Option<&Candle> {
        let bar = self.viewport.x_to_bar(x).round();
        if bar < 0.0 {
            return None;
        }
        self.candles.get(bar as usize)
    }

    /// Find candle at position with hit-testing (includes Y coordinate check)
    pub fn candle_at_position(&self, x: f64, y: f64) -> Option<&Candle> {
        let bar_width = self.viewport.bar_width();
        let candle = self.candle_at_x(x)?;

        let candle_x = self.viewport.time_to_x(candle.time);
        let high_y = self.viewport.price_to_y(candle.h);
        let low_y = self.viewport.price_to_y(candle.l);

        candle
            .in_range(x, y, candle_x, bar_width, high_y, low_y)
            .then_some(candle)
    }

    /// Get OHLC data at crosshair position (for tooltip)
    pub fn get_ohlc_at_crosshair(&self) -> Option<(f64, f64, f64, f64, f64)> {
        if !self.crosshair.visible {
            return None;
        }

        self.candle_at_x(self.crosshair.x)
            .map(|c| (c.o, c.h, c.l, c.c, c.v))
    }

    /// Get formatted OHLC string at crosshair position
    pub fn get_ohlc_formatted(&self) -> Option<String> {
        if !self.crosshair.visible {
            return None;
        }

        self.candle_at_x(self.crosshair.x).map(|c| c.format_ohlc())
    }

    /// Mark state as dirty (needs redraw)
    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    /// Check if state needs redraw
    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// Clear dirty flag after rendering
    pub fn clear_dirty(&mut self) {
        self.dirty = false;
    }

    /// Start panning interaction
    pub fn start_pan(&mut self, x: f64, y: f64) {
        self.interaction = InteractionState::Panning {
            start_x: x,
            start_y: y,
        };
    }

    /// Start selection interaction
    pub fn start_select(&mut self, x: f64, y: f64) {
        self.interaction = InteractionState::Selecting {
            start_x: x,
            start_y: y,
        };
    }

    /// End current interaction
    pub fn end_interaction(&mut self) {
        self.interaction = InteractionState::Idle;
    }

    /// Die Bar für Werteanzeigen (Legende, Indikatorwerte): bei `Some(time)` die Bar, die
    /// `time` am nächsten liegt; sonst die Bar unter dem Fadenkreuz, und ohne Fadenkreuz
    /// auf dem Chart die letzte. Der Wahrheitswert sagt, ob das Fadenkreuz sie bestimmt hat.
    pub fn bar_for_values(&self, time: Option<Seconds>) -> Option<(&Candle, bool)> {
        if let Some(time) = time {
            let at = self.candles.partition_point(|c| c.time < time);
            let before = at.checked_sub(1).and_then(|i| self.candles.get(i));
            let nearest = match (before, self.candles.get(at)) {
                (Some(b), Some(a)) if time.0 - b.time.0 < a.time.0 - time.0 => Some(b),
                (_, Some(a)) => Some(a),
                (b, None) => b,
            };
            return nearest.map(|c| (c, false));
        }
        if self.crosshair.visible {
            if let Some(c) = self.candle_at_x(self.crosshair.x) {
                return Some((c, true));
            }
        }
        self.candles.last().map(|c| (c, false))
    }

    /// Get OHLCV data for display
    pub fn get_ohlcv_at_crosshair(&self) -> Option<(f64, f64, f64, f64, f64)> {
        if !self.crosshair.visible {
            return None;
        }

        self.candle_at_x(self.crosshair.x)
            .map(|c| (c.o, c.h, c.l, c.c, c.v))
    }
}

/// Preisbereich über `candles`: 5 % Luft, dann beide Enden nach außen auf den
/// glatten Schritt der Achse — oberste und unterste Gitterlinie liegen am Rand der
/// Zeichenfläche. Eine Spanne von null (eine einzelne Doji-Kerze) bekommt einen
/// Mindestabstand, sonst teilte die Preisabbildung durch null.
pub(crate) fn padded_price_range(candles: &[Candle], extra: Option<(f64, f64)>) -> PriceRange {
    let (mut low, mut high) = (f64::MAX, f64::MIN);
    for candle in candles {
        low = low.min(candle.l);
        high = high.max(candle.h);
    }
    if let Some((extra_low, extra_high)) = extra {
        if extra_low.is_finite() {
            low = low.min(extra_low);
        }
        if extra_high.is_finite() {
            high = high.max(extra_high);
        }
    }
    let span = high - low;
    let padding = if span > 0.0 {
        span * 0.05
    } else {
        (high.abs() * 0.001).max(f64::EPSILON)
    };
    let (min, max) = crate::utils::ticks::nice_bounds(
        low - padding,
        high + padding,
        crate::utils::ticks::TARGET_INTERVALS,
    );
    PriceRange { min, max }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_chart_state_creation() {
        let state = ChartState::new(800, 600, Timeframe::M5);
        assert_eq!(state.viewport.dimensions.width, 800);
        assert_eq!(state.viewport.dimensions.height, 600);
        assert!(state.is_dirty());
    }

    #[test]
    fn test_set_candles_and_fit() {
        let mut state = ChartState::new(800, 600, Timeframe::M5);
        let candles = vec![
            Candle::new(Seconds::new(1000), 100.0, 105.0, 95.0, 102.0, 1000.0),
            Candle::new(Seconds::new(1300), 102.0, 108.0, 100.0, 106.0, 1200.0),
        ];

        state.set_candles(candles);
        assert_eq!(state.candles.len(), 2);
        let time = state.viewport.time_range();
        assert!(time.start <= 1000);
        assert!(time.end >= 1300);
    }

    #[test]
    fn values_bar_follows_time_then_crosshair_then_last() {
        let mut state = ChartState::new(800, 600, Timeframe::M5);
        state.set_candles(
            (0..20)
                .map(|i| Candle::new(Seconds::new(1000 + i * 300), 1.0, 2.0, 0.5, 1.5, 1.0))
                .collect(),
        );
        let time_of = |s: &ChartState, t| s.bar_for_values(t).map(|(c, x)| (c.time.0, x));
        assert_eq!(
            time_of(&state, Some(Seconds::new(1310))),
            Some((1300, false))
        );
        assert_eq!(time_of(&state, Some(Seconds::new(1))), Some((1000, false)));
        assert_eq!(
            time_of(&state, Some(Seconds::new(i64::MAX / 2))),
            Some((6700, false))
        );
        assert_eq!(
            time_of(&state, None),
            Some((6700, false)),
            "ohne Fadenkreuz: letzte Bar"
        );
        let x = state.viewport.time_to_x(Seconds::new(1300));
        state.update_crosshair(x, 100.0);
        let (bar, by_crosshair) = state.bar_for_values(None).unwrap();
        assert!(by_crosshair);
        assert_eq!(bar.time.0, 1300);
    }

    #[test]
    fn test_crosshair_update() {
        let mut state = ChartState::new(800, 600, Timeframe::M5);
        state.update_crosshair(400.0, 300.0);

        assert!(state.crosshair.visible);
        assert_eq!(state.crosshair.x, 400.0);
        assert_eq!(state.crosshair.y, 300.0);
    }

    #[test]
    fn test_interaction_states() {
        let mut state = ChartState::new(800, 600, Timeframe::M5);

        state.start_pan(100.0, 200.0);
        assert!(matches!(
            state.interaction,
            InteractionState::Panning { .. }
        ));

        state.end_interaction();
        assert_eq!(state.interaction, InteractionState::Idle);
    }
}

#[cfg(test)]
mod dimension_tests {
    use super::*;

    fn state() -> ChartState {
        let mut state = ChartState::new(800, 400, Timeframe::M5);
        state.clear_dirty();
        state
    }

    #[test]
    fn applying_dimensions_marks_the_state_dirty() {
        let mut s = state();
        s.apply_dimensions(1000, 500, 2.0);

        assert_eq!(s.viewport.dimensions.width, 1000);
        assert_eq!(s.viewport.dimensions.height, 500);
        assert_eq!(s.viewport.dimensions.pixel_ratio, 2.0);
        assert!(
            s.is_dirty(),
            "sonst bleibt der Canvas nach dem Umschalten leer — siehe plan/spezifikation/04-befunde.md B4"
        );
    }

    #[test]
    fn resize_keeps_the_pixel_ratio() {
        let mut s = state();
        s.apply_dimensions(800, 400, 3.0);
        s.clear_dirty();

        s.resize(640, 320);

        assert_eq!(s.viewport.dimensions.pixel_ratio, 3.0);
        assert!(s.is_dirty());
    }
}

#[cfg(test)]
mod live_update_tests {
    use super::*;
    use crate::core::Seconds;

    fn candles(count: i64) -> Vec<Candle> {
        (0..count)
            .map(|i| {
                Candle::new(
                    Seconds::new(1_600_000_000 + i * 300),
                    100.0,
                    105.0,
                    95.0,
                    102.0,
                    1.0,
                )
            })
            .collect()
    }

    fn state_with(count: i64) -> ChartState {
        let mut state = ChartState::new(800, 400, Timeframe::M5);
        state.set_candles(candles(count));
        state
    }

    #[test]
    fn a_zoomed_in_view_survives_a_live_update() {
        let mut state = state_with(200);
        state.viewport.set_bars(40.0, 80.0);
        let bars = state.viewport.bars();

        state.replace_candles_keep_view(candles(201));

        assert_eq!(
            state.viewport.bars(),
            bars,
            "wer zurückgescrollt hat, behält den Ausschnitt"
        );
    }

    #[test]
    fn a_view_at_the_latest_bar_follows_new_bars() {
        let mut state = state_with(200);
        let span = state.viewport.bars().span();
        let right_gap = state.viewport.right_offset();

        state.replace_candles_keep_view(candles(201));

        assert_eq!(state.viewport.bars().span(), span);
        assert!((state.viewport.right_offset() - right_gap).abs() < 1e-9);
    }

    /// Ein Anstieg über 200 Bars: Kerze i liegt um 100 + i.
    fn rising(count: i64) -> Vec<Candle> {
        (0..count)
            .map(|i| {
                let base = 100.0 + i as f64;
                Candle::new(
                    Seconds::new(1_600_000_000 + i * 300),
                    base,
                    base + 1.0,
                    base - 1.0,
                    base + 0.5,
                    1.0,
                )
            })
            .collect()
    }

    #[test]
    fn auto_scale_follows_the_visible_bars() {
        let mut state = ChartState::new(800, 400, Timeframe::M5);
        state.set_candles(rising(200));
        let fitted = state.viewport.price;

        // Nur die letzten 20 Bars (Tief 279, Hoch 300) ins Bild holen.
        state.set_bars(180.0, 199.0);
        state.fit_price_to_visible();

        let price = state.viewport.price;
        assert!(price.min > fitted.min && price.max <= fitted.max);
        assert!(price.min <= 279.0 && price.min > 270.0, "{price:?}");
        assert!(price.max >= 300.0 && price.max < 310.0, "{price:?}");
    }

    #[test]
    fn auto_scale_includes_an_extra_span_wider_than_the_candles() {
        let mut state = ChartState::new(800, 400, Timeframe::M5);
        state.set_candles(rising(200));
        state.set_bars(180.0, 199.0);
        state.fit_price_to_visible();
        let plain = state.viewport.price;

        // Ein Band, das über Hoch (300) und Tief (279) der Kerzen hinausreicht.
        state.fit_price_to_visible_with(Some((250.0, 340.0)));
        let wide = state.viewport.price;
        assert!(wide.min <= 250.0 && wide.max >= 340.0, "{wide:?}");
        assert!(wide.min < plain.min && wide.max > plain.max);

        // NaN und Unendlich ändern nichts.
        state.fit_price_to_visible_with(Some((f64::NAN, f64::INFINITY)));
        assert_eq!(state.viewport.price, plain);
    }

    #[test]
    fn auto_scale_leaves_a_fitted_view_unchanged() {
        let mut state = ChartState::new(800, 400, Timeframe::M5);
        state.set_candles(rising(200));
        let fitted = state.viewport.price;

        state.fit_price_to_visible();

        assert_eq!(state.viewport.price, fitted);
    }

    #[test]
    fn auto_scale_stops_once_the_price_is_dragged() {
        let mut state = ChartState::new(800, 400, Timeframe::M5);
        state.set_candles(rising(200));
        state.pan(0, 30);
        let dragged = state.viewport.price;

        state.set_bars(180.0, 199.0);
        state.fit_price_to_visible();

        assert!(state.viewport.price_locked);
        assert_eq!(state.viewport.price, dragged);
    }

    #[test]
    fn a_single_flat_bar_still_has_a_price_span() {
        let mut state = ChartState::new(800, 400, Timeframe::M5);
        let mut flat = candles(1);
        let c = &mut flat[0];
        (c.o, c.h, c.l, c.c) = (100.0, 100.0, 100.0, 100.0);
        state.set_candles(flat);

        let price = state.viewport.price;
        assert!(price.max > price.min, "{price:?}");
    }

    #[test]
    fn a_locked_price_range_is_left_alone() {
        let mut state = state_with(200);
        state.viewport.price_locked = true;
        let price = state.viewport.price;
        let mut next = candles(201);
        next.last_mut().unwrap().h = 500.0;

        state.replace_candles_keep_view(next);

        assert_eq!(state.viewport.price, price);
    }

    #[test]
    fn a_new_high_widens_an_unlocked_price_range() {
        let mut state = state_with(200);
        let mut next = candles(201);
        next.last_mut().unwrap().h = 500.0;

        state.replace_candles_keep_view(next);

        assert!(state.viewport.price.max >= 500.0);
    }

    #[test]
    fn a_foreign_crosshair_time_marks_dirty_only_when_it_changes() {
        let mut state = ChartState::new(800, 600, Timeframe::M5);
        state.clear_dirty();
        state.set_crosshair_time(None);
        assert!(!state.is_dirty());
        state.set_crosshair_time(Some(Seconds::new(600)));
        assert!(state.is_dirty());
        assert_eq!(state.crosshair_time(), Some(Seconds::new(600)));
        state.clear_dirty();
        state.set_crosshair_time(Some(Seconds::new(600)));
        assert!(!state.is_dirty(), "gleiche Zeit: nichts zu zeichnen");
        state.set_crosshair_time(None);
        assert!(state.is_dirty());
        // Das eigene Fadenkreuz bleibt unberührt.
        assert!(!state.crosshair.visible);
    }

    #[test]
    fn switching_the_timeframe_reaches_the_viewport() {
        let mut state = state_with(10);
        state.set_timeframe(Timeframe::H1);
        assert_eq!(state.timeframe, Timeframe::H1);
        assert_eq!(state.viewport.timeframe(), Timeframe::H1);
    }
}
