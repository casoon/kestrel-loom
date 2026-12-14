//! Indikatoren als laufende Instanzen über der Kerzenserie.
//!
//! Gerechnet wird in `kestrel-chartkit`; dieses Modul hält nur die Instanzen,
//! füttert sie **inkrementell** (`Indicator::on_bar` je neuer Kerze, kein
//! Neuberechnen des Fensters) und bewahrt die Werte für die Darstellung auf.
//!
//! Das ist der Bruch mit `loomcharts` Modell, das jeden Indikator bei jedem Frame
//! über das volle Fenster neu rechnete.

use std::collections::{HashMap, VecDeque};

use kestrel_chartkit::artifact::Artifact;
use kestrel_chartkit::indicator::definition::definition;
use kestrel_chartkit::indicator::registry::{
    build_checked, catalog_of, output_range, threshold_params, IndicatorInput, OutputRange,
};
use kestrel_chartkit::{output_unit, Bar, Indicator, IndicatorUnit};

use crate::core::types::Seconds;
use crate::core::Candle;

/// Wohin ein Indikator gezeichnet wird.
///
/// Entscheidend ist, ob die Ausgabe in **Preiseinheiten** liegt — dann gehört sie
/// auf den Preischart, sonst in ein eigenes Pane mit eigener Skala. Das ist eine
/// Eigenschaft des Indikators, keine Darstellungsvorliebe, und deshalb sagt sie
/// seit `kestrel-chartkit` 0.12.2 der Katalog selbst: `output_unit(name)`. Loom
/// übersetzt nur noch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum IndicatorPlacement {
    /// Ausgabe in Preiseinheiten — auf den Preischart.
    Overlay,
    /// Eigene Skala — eigenes Pane.
    #[default]
    Pane,
}

/// Zusatzwerte aus `IndicatorOutput::extra`, die eine eigene Linie sind.
///
/// Chartkit legt Nebenserien überwiegend in `extra` ab (44 der Indikatoren nutzen
/// `with_extra`, nur 5 das Feld `secondary`) — MACDs Signallinie und Histogramm etwa,
/// oder die Bänder von Bollinger, Keltner und Donchian. Dort stehen aber auch Werte,
/// die **keine** Linie sind: `bandwidth`, `percent_b`, `width`, `atr`, `trend`. Die
/// als Linie zu zeichnen würde die Skala des Panes verzerren.
///
/// Deshalb eine ausdrückliche Liste statt „alles aus `extra`". Die Namen sind über
/// Chartkit hinweg einheitlich vergeben, sie gilt also nicht je Indikator.
const SERIES_EXTRA_KEYS: &[&str] = &[
    "basis", "upper", "lower", "signal", "hist", "tenkan", "kijun", "senkou_a", "senkou_b",
];

/// Reihenfolge der Linien — fest, damit Farben und Fixtures stabil bleiben.
const LINE_ORDER: &[&str] = &[
    "value",
    "basis",
    "upper",
    "lower",
    "secondary",
    "signal",
    "hist",
    "tenkan",
    "kijun",
    "senkou_a",
    "senkou_b",
];

/// Wie eine Linie gezeichnet wird.
///
/// Chartkit kennt keine Darstellungshinweise; die Zuordnung steht deshalb als Tabelle
/// in [`line_kind_for`], geschlüsselt nach Indikatorname und Linienbezeichnung.
/// Unbekanntes bleibt [`LineKind::Line`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LineKind {
    /// Durchgehender Linienzug.
    #[default]
    Line,
    /// Balken von der Nulllinie, nach Vorzeichen gefärbt (MACD-Histogramm).
    Histogram,
    /// Einzelne Punkte ohne Verbindung (Parabolic SAR).
    Dots,
    /// Gerade Strecken zwischen wenigen Eckpunkten (ZigZag): Zwischen zwei Punkten liegen
    /// beliebig viele Kerzen, deshalb zählt auch der letzte Eckpunkt vor dem sichtbaren
    /// Ausschnitt.
    Pivots,
}

impl LineKind {
    /// Name für die JS-Seite: `"line"`, `"histogram"`, `"dots"`, `"pivots"`.
    pub fn as_str(self) -> &'static str {
        match self {
            LineKind::Line => "line",
            LineKind::Histogram => "histogram",
            LineKind::Dots => "dots",
            LineKind::Pivots => "pivots",
        }
    }
}

/// Darstellungsart je (Indikator, Linie). `"*"` gilt für jeden Indikator.
const LINE_KINDS: &[(&str, &str, LineKind)] = &[
    ("*", "hist", LineKind::Histogram),
    ("parabolic_sar", "value", LineKind::Dots),
    ("zigzag", "value", LineKind::Pivots),
];

/// Wie die Linie `label` des Indikators `name` gezeichnet wird.
pub fn line_kind_for(name: &str, label: &str) -> LineKind {
    LINE_KINDS
        .iter()
        .find(|(n, l, _)| (*n == "*" || *n == name) && *l == label)
        .map_or(LineKind::Line, |(_, _, kind)| *kind)
}

/// Linienbezeichnungen eines Indikators. Supertrend zeigt nur die jeweils aktive Seite,
/// getrennt nach Trend; alle anderen die feste Reihenfolge [`LINE_ORDER`].
fn labels_for(name: &str) -> &'static [&'static str] {
    match name {
        "supertrend" => &["bullish", "bearish"],
        _ => LINE_ORDER,
    }
}

/// Wohin dieser Indikator gehört.
///
/// Nur [`IndicatorUnit::Price`] teilt die Skala der Kerzen. Jede andere Einheit —
/// und jeder Name, den Chartkit nicht kennt — bekommt ein eigenes Pane: ein
/// überflüssiges Pane kostet Platz, ein falsches Overlay zerstört die Preisskala.
pub fn placement_for(name: &str) -> IndicatorPlacement {
    match output_unit(name) {
        IndicatorUnit::Price => IndicatorPlacement::Overlay,
        _ => IndicatorPlacement::Pane,
    }
}

/// Ein Eintrag des Indikatorkatalogs — für Auswahllisten, die mehr zeigen als Namen.
///
/// Gruppe, Beschreibung und Parameter stammen aus `kestrel-chartkit`; der Platz
/// (Overlay oder Pane) aus [`placement_for`]. Es erscheinen genau die Namen von
/// [`IndicatorSeries::available`], in Chartkits Reihenfolge der Familien.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct CatalogEntry {
    pub name: String,
    pub family: String,
    pub description: String,
    /// `"overlay"` oder `"pane"`.
    pub placement: &'static str,
    /// Die Zahlenparameter, die [`IndicatorSeries::new`] über die Parameterliste annimmt.
    pub params: Vec<CatalogParam>,
}

/// Ein Zahlenparameter eines Katalogeintrags.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct CatalogParam {
    pub name: String,
    pub meaning: String,
    pub default: f64,
    pub min: f64,
    pub max: f64,
    /// Ganze Zahl (`Count`), sonst beliebige Zahl im Bereich.
    pub integer: bool,
}

/// Der Katalog aller Indikatoren, die über Bars gespeist werden, nach Familien.
pub fn catalog() -> Vec<CatalogEntry> {
    use kestrel_chartkit::indicator::definition::{families, ParamKind};

    let available: std::collections::HashSet<String> =
        IndicatorSeries::available().into_iter().collect();
    families()
        .flat_map(|(family, definitions)| definitions.iter().map(move |d| (family, *d)))
        .filter(|(_, d)| available.contains(d.name))
        .map(|(family, d)| CatalogEntry {
            name: d.name.to_string(),
            family: family.to_string(),
            description: d.description.to_string(),
            placement: match placement_for(d.name) {
                IndicatorPlacement::Overlay => "overlay",
                IndicatorPlacement::Pane => "pane",
            },
            params: d
                .params
                .iter()
                .filter_map(|p| {
                    let (default, min, max, integer) = match p.kind {
                        ParamKind::Count { default, min, max } => {
                            (default as f64, min as f64, max as f64, true)
                        }
                        ParamKind::Number { default, min, max } => (default, min, max, false),
                        _ => return None,
                    };
                    Some(CatalogParam {
                        name: p.name.to_string(),
                        meaning: p.meaning.to_string(),
                        default,
                        min,
                        max,
                        integer,
                    })
                })
                .collect(),
        })
        .collect()
}

/// Eine benannte Linie einer Indikatorausgabe.
#[derive(Debug, Clone, Default)]
pub struct IndicatorLine {
    pub label: &'static str,
    pub kind: LineKind,
    pub points: Vec<(Seconds, f64)>,
    /// Indizes in `points`, an denen ein neuer Pfad beginnt — der Punkt davor wird nicht
    /// mit ihm verbunden (Supertrend beim Trendwechsel).
    pub breaks: Vec<usize>,
}

/// Eine laufende Indikator-Instanz mit ihren bisherigen Ausgaben.
pub struct IndicatorSeries {
    name: String,
    params: HashMap<String, f64>,
    inner: Box<dyn Indicator>,
    /// Alle Linien der Ausgabe in fester Reihenfolge ([`LINE_ORDER`]). Sie alle zu
    /// zeichnen ist der Unterschied zwischen einem MACD und einer einzelnen Linie,
    /// die so tut, als wäre sie einer.
    lines: Vec<IndicatorLine>,
    /// Artefakte der zuletzt meldenden Bar — Zonen, Pivots, Profile.
    ///
    /// Bewusst nur die letzte Meldung, nicht gesammelt: Seit Chartkit 0.2.0 tragen
    /// Artefakte ihre eigene Zeitspanne (`from_ts`/`to_ts`), die jüngste Meldung
    /// beschreibt den Sachverhalt also bereits vollständig. Anzusammeln hieße, jede
    /// Bar dieselbe Zone erneut zu speichern.
    artifacts: Vec<Artifact>,
    /// Wie viele Kerzen bereits eingespeist wurden.
    fed: usize,
    /// Zeitstempel der zuletzt eingespeisten Kerze — erkennt Serienwechsel.
    last_time: Option<Seconds>,
    /// Supertrend: Trend der Vorgängerbar; ZigZag: Richtung des letzten Eckpunkts.
    last_marker: Option<f64>,
    /// ZigZag: Chartkit meldet einen Eckpunkt erst `depth` Kerzen später. Zeiten der
    /// letzten `depth + 1` Kerzen, damit der Eckpunkt dort steht, wo er liegt.
    pivot_lag: usize,
    recent_times: VecDeque<Seconds>,
}

impl IndicatorSeries {
    /// Baut eine Instanz über den Chartkit-Katalog.
    ///
    /// Unbekannte Namen und ungültige Parameter sind Fehler, keine stillen Defaults —
    /// ein Chart, der einen falsch benannten Indikator einfach weglässt, lügt.
    pub fn new(name: &str, params: HashMap<String, f64>) -> Result<Self, String> {
        let inner = build_checked(name, &params).map_err(|e| format!("{e:?}"))?;
        let pivot_lag = if name == "zigzag" {
            zigzag_depth(&params)
        } else {
            0
        };
        Ok(Self {
            name: name.to_string(),
            params,
            inner,
            lines: labels_for(name)
                .iter()
                .map(|label| IndicatorLine {
                    label,
                    kind: line_kind_for(name, label),
                    points: Vec::new(),
                    breaks: Vec::new(),
                })
                .collect(),
            artifacts: Vec::new(),
            fed: 0,
            last_time: None,
            last_marker: None,
            pivot_lag,
            recent_times: VecDeque::new(),
        })
    }

    /// Namen aller verfügbaren Indikatoren.
    pub fn available() -> Vec<String> {
        catalog_of(IndicatorInput::Bars)
            .iter()
            .map(|e| e.name.to_string())
            .collect()
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn params(&self) -> &HashMap<String, f64> {
        &self.params
    }

    /// Die Hauptlinie.
    pub fn values(&self) -> &[(Seconds, f64)] {
        &self.lines[0].points
    }

    /// Alle Linien, die tatsächlich Werte haben.
    pub fn lines(&self) -> impl Iterator<Item = &IndicatorLine> {
        self.lines.iter().filter(|l| !l.points.is_empty())
    }

    /// Wohin dieser Indikator gehört.
    pub fn placement(&self) -> IndicatorPlacement {
        placement_for(&self.name)
    }

    /// Die Werte, an denen dieser Indikator Referenzlinien bekommt, aufsteigend:
    /// Schwellen aus Chartkits Parameterspezifikation (RSI `overbought`/`oversold`) mit
    /// den **aktuellen** Parametern der Instanz, und die Mitte bei Oszillatoren, die um
    /// eine Mittellinie schwanken (MACD um 0).
    pub fn reference_levels(&self) -> Vec<f64> {
        let spec = definition(&self.name);
        let mut levels: Vec<f64> = threshold_params(&self.name)
            .iter()
            .filter_map(|param| {
                self.params.get(*param).copied().or_else(|| {
                    spec?
                        .params
                        .iter()
                        .find(|p| p.name == *param)
                        .and_then(|p| p.f64_default())
                })
            })
            .collect();
        if let OutputRange::Centered { center } = output_range(&self.name) {
            levels.push(center);
        }
        levels.retain(|v| v.is_finite());
        levels.sort_by(|a, b| a.total_cmp(b));
        levels.dedup();
        levels
    }

    /// Artefakte der zuletzt meldenden Bar.
    pub fn artifacts(&self) -> &[Artifact] {
        &self.artifacts
    }

    /// Verwirft den Zustand und beginnt von vorn.
    pub fn reset(&mut self) {
        self.inner.reset();
        for line in &mut self.lines {
            line.points.clear();
            line.breaks.clear();
        }
        self.artifacts.clear();
        self.fed = 0;
        self.last_time = None;
        self.last_marker = None;
        self.recent_times.clear();
    }

    /// Speist alle noch nicht verarbeiteten Kerzen ein.
    ///
    /// Wächst die Serie nur am Ende, kostet das genau die neuen Bars. Wurde sie
    /// ersetzt oder gekürzt (Timeframe-Wechsel, neues Instrument, Replay-Sprung),
    /// wird zurückgesetzt und neu aufgebaut — inkrementeller Zustand darf nicht über
    /// einen Serienbruch hinweg weiterlaufen.
    pub fn feed(&mut self, candles: &[Candle]) {
        if candles.len() < self.fed {
            self.reset();
        } else if let (Some(last), true) = (self.last_time, self.fed > 0) {
            if candles.get(self.fed - 1).map(|c| c.time) != Some(last) {
                self.reset();
            }
        }

        for candle in &candles[self.fed..] {
            let bar = Bar::new(
                candle.time.get(),
                candle.o,
                candle.h,
                candle.l,
                candle.c,
                candle.v,
            );
            if self.pivot_lag > 0 {
                self.recent_times.push_back(candle.time);
                if self.recent_times.len() > self.pivot_lag + 1 {
                    self.recent_times.pop_front();
                }
            }
            if let Some(out) = self.inner.on_bar(&bar) {
                match self.name.as_str() {
                    "supertrend" => self.push_supertrend(candle.time, &out),
                    "zigzag" => self.push_zigzag(&out),
                    _ => {
                        for line in &mut self.lines {
                            let value = match line.label {
                                "value" => Some(out.value),
                                "secondary" => out.secondary,
                                "signal" => out.signal.or_else(|| out.extra.get("signal").copied()),
                                key if SERIES_EXTRA_KEYS.contains(&key) => {
                                    out.extra.get(key).copied()
                                }
                                _ => None,
                            };
                            if let Some(v) = value {
                                if v.is_finite() {
                                    line.points.push((candle.time, v));
                                }
                            }
                        }
                    }
                }

                if !out.artifacts.is_empty() {
                    self.artifacts.clone_from(&out.artifacts);
                }
            }
            self.last_time = Some(candle.time);
        }
        self.fed = candles.len();
    }

    /// Supertrend: nur die aktive Seite, im Trend getrennt. Beim Wechsel beginnt auf der
    /// neuen Seite ein neuer Pfad, die alte endet — kein senkrechter Verbinder.
    fn push_supertrend(&mut self, time: Seconds, out: &kestrel_chartkit::IndicatorOutput) {
        let Some(trend) = out.extra.get("trend").copied() else {
            return;
        };
        if !out.value.is_finite() {
            return;
        }
        let flipped = self.last_marker != Some(trend);
        self.last_marker = Some(trend);
        let side = if trend > 0.0 { "bullish" } else { "bearish" };
        if let Some(line) = self.lines.iter_mut().find(|l| l.label == side) {
            if flipped && !line.points.is_empty() {
                line.breaks.push(line.points.len());
            }
            line.points.push((time, out.value));
        }
    }

    /// ZigZag: nur Eckpunkte als Stützstellen. Eine neue Richtung ist ein neuer Eckpunkt,
    /// ein anderer Preis bei gleicher Richtung verschiebt den letzten. Der Zeitpunkt ist
    /// die Kerze des Eckpunkts, `depth` Kerzen vor der meldenden.
    fn push_zigzag(&mut self, out: &kestrel_chartkit::IndicatorOutput) {
        let direction = out.extra.get("direction").copied().unwrap_or(0.0);
        if direction == 0.0 || !out.value.is_finite() {
            return;
        }
        let Some(&time) = self.recent_times.front() else {
            return;
        };
        let Some(line) = self.lines.iter_mut().find(|l| l.label == "value") else {
            return;
        };
        let new_leg = self.last_marker != Some(direction);
        self.last_marker = Some(direction);
        match line.points.last_mut() {
            Some(last) if !new_leg => {
                if last.1 != out.value {
                    *last = (time, out.value);
                }
            }
            _ => line.points.push((time, out.value)),
        }
    }
}

/// `depth` des ZigZag aus den Parametern der Instanz; Chartkits Voreinstellung 12, Minimum 2.
fn zigzag_depth(params: &HashMap<String, f64>) -> usize {
    params.get("depth").map_or(12.0, |d| *d).max(2.0) as usize
}

impl std::fmt::Debug for IndicatorSeries {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IndicatorSeries")
            .field("name", &self.name)
            .field("fed", &self.fed)
            .field("values", &self.lines[0].points.len())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{CandleGenerator, GeneratorConfig};

    fn candles(n: usize) -> Vec<Candle> {
        CandleGenerator::new(GeneratorConfig::crypto().with_seed(42)).generate(n)
    }

    #[test]
    fn unknown_indicator_is_an_error() {
        assert!(IndicatorSeries::new("gibtsnicht", HashMap::new()).is_err());
    }

    #[test]
    fn catalog_is_not_empty() {
        let names = IndicatorSeries::available();
        assert!(
            names.len() > 50,
            "Chartkit 0.12.0 liefert 105, gefunden {}",
            names.len()
        );
        assert!(names.iter().any(|n| n == "rsi"));
    }

    #[test]
    fn rsi_produces_values_after_warmup() {
        let mut series = IndicatorSeries::new("rsi", HashMap::new()).unwrap();
        series.feed(&candles(100));
        assert!(!series.values().is_empty());
        assert!(series
            .values()
            .iter()
            .all(|(_, v)| (0.0..=100.0).contains(v)));
    }

    #[test]
    fn feeding_incrementally_matches_feeding_at_once() {
        let all = candles(120);

        let mut at_once = IndicatorSeries::new("rsi", HashMap::new()).unwrap();
        at_once.feed(&all);

        let mut stepwise = IndicatorSeries::new("rsi", HashMap::new()).unwrap();
        for n in 1..=all.len() {
            stepwise.feed(&all[..n]);
        }

        assert_eq!(at_once.values(), stepwise.values());
    }

    #[test]
    fn macd_delivers_more_than_one_line() {
        let mut series = IndicatorSeries::new("macd", HashMap::new()).unwrap();
        series.feed(&candles(120));
        assert!(
            series.lines().count() >= 2,
            "MACD hat Signallinie und/oder Histogramm, nicht nur einen Wert"
        );
    }

    #[test]
    fn placement_separates_price_units_from_own_scales() {
        assert_eq!(placement_for("bollinger"), IndicatorPlacement::Overlay);
        assert_eq!(placement_for("supertrend"), IndicatorPlacement::Overlay);
        assert_eq!(placement_for("rsi"), IndicatorPlacement::Pane);
        assert_eq!(placement_for("macd"), IndicatorPlacement::Pane);
        assert_eq!(
            placement_for("gibtsnicht"),
            IndicatorPlacement::Pane,
            "unbekannt gilt als Pane — ein falsches Overlay verzerrt die Preisskala"
        );
    }

    /// Kerzen um einen Kurs, den kein Oszillator zufällig trifft.
    ///
    /// 4321 statt 100: ein RSI läuft zwischen 0 und 100 und wäre bei einem
    /// Instrument, das um 50 notiert, nicht von einem Preis zu unterscheiden.
    fn probe_candles(n: usize, base: f64) -> Vec<Candle> {
        (0..n)
            .map(|i| {
                let time = 1_600_000_000 + i as i64 * 3600;
                let o = base + (i as f64 * 0.11).sin() * base * 0.03;
                let c = o + (i as f64 * 0.37).cos() * base * 0.004;
                Candle::new(
                    Seconds::new(time),
                    o,
                    o.max(c) + base * 0.002,
                    o.min(c) - base * 0.002,
                    c,
                    1000.0 + (i % 17) as f64 * 40.0,
                )
            })
            .collect()
    }

    /// Der Wächter über Chartkits Einheiten-Deklaration — aus Looms Sicht.
    ///
    /// Chartkit prüft selbst, dass `output_unit` zu dem passt, was seine
    /// Indikatoren rechnen. Was Chartkit nicht wissen kann: welche dieser Reihen
    /// Loom überhaupt **zeichnet**. Genau dort entsteht der Schaden — eine als
    /// Overlay gezeichnete Linie außerhalb des Kursbandes zerrt die Preisskala
    /// auseinander.
    ///
    /// Gemessen wird deshalb über die gezeichneten Linien (siehe
    /// [`SERIES_EXTRA_KEYS`]), nicht über alles, was `IndicatorOutput` hergibt:
    /// liegen sie überwiegend im Kursband der Eingabe, muss der Katalog
    /// `Price` melden.
    ///
    /// Die Schwelle liegt in einer breiten Lücke: der höchste Anteil unter den
    /// Pane-Indikatoren ist `trend_relationship` mit 0,50 (eine Preislinie neben
    /// einer Verhältniszahl), der niedrigste unter den Overlays liegt deutlich
    /// darüber.
    #[test]
    fn the_catalog_units_match_what_loom_draws() {
        const BASE: f64 = 4321.0;
        const PRICE_UNIT_THRESHOLD: f64 = 0.6;

        let candles = probe_candles(400, BASE);
        let low = candles.iter().map(|c| c.l).fold(f64::MAX, f64::min);
        let high = candles.iter().map(|c| c.h).fold(f64::MIN, f64::max);

        let mut missing = Vec::new();
        let mut surplus = Vec::new();

        for name in IndicatorSeries::available() {
            let mut series = IndicatorSeries::new(&name, HashMap::new())
                .unwrap_or_else(|e| panic!("{name} baut nicht mit Standardparametern: {e}"));
            series.feed(&candles);

            let values: Vec<f64> = series
                .lines()
                .flat_map(|line| line.points.iter().map(|(_, v)| *v))
                .filter(|v| v.is_finite())
                .collect();
            assert!(
                !values.is_empty(),
                "{name} liefert nach 400 Kerzen keinen einzigen Wert"
            );

            let inside = values
                .iter()
                .filter(|v| **v >= low * 0.5 && **v <= high * 1.5)
                .count();
            let price_unit = inside as f64 / values.len() as f64 > PRICE_UNIT_THRESHOLD;
            let declared = placement_for(&name) == IndicatorPlacement::Overlay;

            match (price_unit, declared) {
                (true, false) => missing.push(name),
                (false, true) => surplus.push(name),
                _ => {}
            }
        }

        assert!(
            missing.is_empty(),
            "zeichnen Linien im Kursband, aber Chartkit meldet für sie keine \
             Preiseinheit — sie landen in einem eigenen Pane statt auf dem \
             Preischart: {missing:?}"
        );
        assert!(
            surplus.is_empty(),
            "Chartkit meldet Preiseinheit, die gezeichneten Linien liegen aber \
             außerhalb des Kursbandes — als Overlay verzerren sie die \
             Preisskala: {surplus:?}"
        );
    }

    #[test]
    fn artifacts_arrive_with_their_own_time_span() {
        let mut series = IndicatorSeries::new("extended_volume_profile", HashMap::new()).unwrap();
        series.feed(&candles(300));

        assert!(
            !series.artifacts().is_empty(),
            "das Volumenprofil meldet Zonen und Profile"
        );

        let spans: Vec<Option<(i64, i64)>> = series
            .artifacts()
            .iter()
            .map(|a| match a {
                Artifact::Zone(z) => z.span(),
                Artifact::Profile(p) => p.span(),
                _ => None,
            })
            .collect();
        assert!(
            spans.iter().all(|s| s.is_some()),
            "seit Chartkit 0.2.0 tragen sie ihre Zeitgrenzen selbst: {spans:?}"
        );
    }

    #[test]
    fn a_replaced_series_resets_the_state() {
        let mut series = IndicatorSeries::new("rsi", HashMap::new()).unwrap();
        series.feed(&candles(100));
        let before = series.values().len();

        // Andere Serie gleicher Länge: der Zustand darf nicht weiterlaufen.
        let other = CandleGenerator::new(GeneratorConfig::crypto().with_seed(7)).generate(100);
        series.feed(&other);

        assert_eq!(
            series.values().len(),
            before,
            "neu aufgebaut, nicht angehängt"
        );
        assert_eq!(
            series.values().last().map(|(t, _)| *t),
            other.last().map(|c| c.time)
        );
    }

    #[test]
    fn the_catalog_lists_every_available_indicator_once() {
        let names: Vec<String> = catalog().into_iter().map(|e| e.name).collect();
        let mut available = IndicatorSeries::available();
        let mut listed = names.clone();
        available.sort();
        listed.sort();
        assert_eq!(listed, available);
    }

    #[test]
    fn catalog_entries_carry_family_placement_and_params() {
        let entries = catalog();
        let rsi = entries.iter().find(|e| e.name == "rsi").expect("rsi");
        assert_eq!(rsi.placement, "pane");
        assert!(!rsi.family.is_empty() && !rsi.description.is_empty());
        let period = rsi
            .params
            .iter()
            .find(|p| p.name == "rsi_len")
            .expect("rsi_len");
        assert!(period.integer && period.min <= period.default && period.default <= period.max);
        let bb = entries
            .iter()
            .find(|e| e.name == "bollinger")
            .expect("bollinger");
        assert_eq!(bb.placement, "overlay");
    }

    #[test]
    fn the_hist_line_is_a_histogram_and_the_unknown_stays_a_line() {
        assert_eq!(line_kind_for("macd", "hist"), LineKind::Histogram);
        assert_eq!(line_kind_for("macd", "signal"), LineKind::Line);
        assert_eq!(line_kind_for("parabolic_sar", "value"), LineKind::Dots);
        assert_eq!(line_kind_for("zigzag", "value"), LineKind::Pivots);
        assert_eq!(line_kind_for("gibtsnicht", "value"), LineKind::Line);

        let mut series = IndicatorSeries::new("macd", HashMap::new()).unwrap();
        series.feed(&candles(120));
        let hist = series.lines().find(|l| l.label == "hist").expect("hist");
        assert_eq!(hist.kind, LineKind::Histogram);
    }

    #[test]
    fn reference_levels_follow_the_parameters_of_the_instance() {
        let rsi = IndicatorSeries::new("rsi", HashMap::new()).unwrap();
        assert_eq!(
            rsi.reference_levels(),
            vec![30.0, 70.0],
            "Chartkit-Vorgaben"
        );

        let params = HashMap::from([("overbought".to_string(), 80.0)]);
        let tuned = IndicatorSeries::new("rsi", params).unwrap();
        assert_eq!(tuned.reference_levels(), vec![30.0, 80.0]);

        let macd = IndicatorSeries::new("macd", HashMap::new()).unwrap();
        assert_eq!(macd.reference_levels(), vec![0.0], "Mittellinie des MACD");

        let sma = IndicatorSeries::new("sma", HashMap::new()).unwrap();
        assert!(sma.reference_levels().is_empty());
    }

    #[test]
    fn supertrend_keeps_only_the_active_side_and_breaks_at_flips() {
        let mut series = IndicatorSeries::new("supertrend", HashMap::new()).unwrap();
        let all = candles(400);
        series.feed(&all);

        let bullish = series
            .lines()
            .find(|l| l.label == "bullish")
            .expect("bullish");
        let bearish = series
            .lines()
            .find(|l| l.label == "bearish")
            .expect("bearish");
        assert!(!bullish.points.is_empty() && !bearish.points.is_empty());
        assert!(
            !bullish.breaks.is_empty() || !bearish.breaks.is_empty(),
            "400 Kerzen enthalten Trendwechsel"
        );
        let bull_times: std::collections::HashSet<_> = bullish.points.iter().map(|p| p.0).collect();
        assert!(
            bearish.points.iter().all(|p| !bull_times.contains(&p.0)),
            "je Kerze genau eine Seite"
        );
        // Innerhalb eines Pfads folgen die Punkte lückenlos auf aufeinanderfolgenden Kerzen.
        let index_of = |t: Seconds| all.iter().position(|c| c.time == t).unwrap();
        for line in [bullish, bearish] {
            for (i, pair) in line.points.windows(2).enumerate() {
                let adjacent = index_of(pair[1].0) == index_of(pair[0].0) + 1;
                assert_eq!(adjacent, !line.breaks.contains(&(i + 1)));
            }
        }
    }

    #[test]
    fn zigzag_has_only_pivots_as_vertices_at_the_pivot_bar() {
        let all = candles(400);
        let mut series = IndicatorSeries::new("zigzag", HashMap::new()).unwrap();
        series.feed(&all);
        let line = series.lines().next().expect("value");
        assert_eq!(line.kind, LineKind::Pivots);
        assert!(
            line.points.len() >= 3 && line.points.len() < 60,
            "{}",
            line.points.len()
        );
        for (time, price) in &line.points {
            let c = all
                .iter()
                .find(|c| c.time == *time)
                .expect("Eckpunkt liegt auf einer Kerze");
            assert!(
                *price == c.h || *price == c.l,
                "der Eckpunkt ist das Hoch oder Tief seiner Kerze"
            );
        }
        assert!(line.points.windows(2).all(|w| w[0].0 < w[1].0));
    }
}
