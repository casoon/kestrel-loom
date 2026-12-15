//! Replay: die Daten Kerze für Kerze nachspielen, ohne Blick in die Zukunft.
//!
//! Während ein Replay läuft, kennt der Chart nur die Kerzen bis zum Replay-Punkt; die
//! ganze Serie liegt in der [`ReplaySession`] daneben. Indikatoren, Marker, Preisachse
//! und Zeitleiste sehen damit zwangsläufig nur die sichtbare Vergangenheit — es gibt
//! keinen Weg, an dem sie die Zukunft läsen. Die Indikatoren selbst rechnen Bar für Bar
//! ([`crate::core::IndicatorSeries::feed`]); `step` füttert also genau die eine neue Bar,
//! und `back` kürzt die Serie, was die Indikatoren von vorn aufbauen lässt.
//!
//! Der Ablauf (Start, Schritt, Zurück, Ende) liegt in `ChartState`; ein Takt für
//! „abspielen" gehört der Einbettung, der Kern kennt keine Uhr.

use super::types::Candle;
use super::viewport::{BarRange, PriceRange};

/// Was ein laufendes Replay beiseitelegt: die ganze Serie und die Ansicht davor.
#[derive(Debug, Clone)]
pub(super) struct ReplaySession {
    /// Die vollständige Serie.
    pub(super) full: Vec<Candle>,
    /// Bar-Ausschnitt vor dem Start — `stop` stellt ihn wieder her.
    pub(super) bars: BarRange,
    /// Preisbereich vor dem Start.
    pub(super) price: PriceRange,
}

/// Zustand des Replays für die Einbettung.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ReplayInfo {
    pub active: bool,
    /// Index der neuesten sichtbaren Bar in der ganzen Serie; ohne Replay 0.
    pub index: usize,
    /// Zeit der neuesten sichtbaren Bar; ohne Replay oder Daten `None`.
    pub time: Option<i64>,
    /// Zahl der Bars der ganzen Serie (auch der noch verborgenen).
    pub total: usize,
}
