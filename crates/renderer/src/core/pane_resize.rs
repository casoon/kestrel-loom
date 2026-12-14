//! Trennlinien zwischen den Panes: Trefferprüfung, Ziehen, Zurücksetzen.
//!
//! Die Höhen liegen als Anteil der Chart-Höhe an den `IndicatorPane`s (nur die mit
//! eigenem Pane zählen, Overlays kosten keine Höhe). Der Preischart nimmt den Rest,
//! mindestens [`MAIN_MIN_SHARE`]. Die Geometrie hier ist dieselbe wie in
//! `render_indicator_panes`: `pane_h = max(Höhe · Anteil, PANE_MIN_HEIGHT_PX)`.

use super::chart_renderer::IndicatorPane;

/// Kleinste Höhe eines Indikator-Panes in Pixeln — dieselbe Untergrenze, die der
/// Renderer ohnehin anlegt.
pub const PANE_MIN_HEIGHT_PX: f64 = 56.0;
/// Höhenanteil, den ein neues Pane und das Zurücksetzen vergeben.
pub const DEFAULT_PANE_FRACTION: f64 = 0.28;
/// Mehr als das nehmen alle Indikator-Panes zusammen nicht ein; der Rest gehört
/// dem Preischart.
pub const MAX_PANES_SHARE: f64 = 0.62;
/// Anteil, den der Preischart mindestens behält.
pub const MAIN_MIN_SHARE: f64 = 1.0 - MAX_PANES_SHARE;
/// Wie weit neben der Trennlinie sie noch getroffen wird.
const SEPARATOR_HIT_PX: f64 = 4.0;

/// Skaliert die Anteile herunter, wenn die Panes zusammen mehr als
/// [`MAX_PANES_SHARE`] einnähmen.
pub fn normalize_pane_heights(panes: &mut [IndicatorPane]) {
    let total: f64 = panes
        .iter()
        .filter(|pane| pane.has_own_pane())
        .map(|pane| pane.height_fraction)
        .sum();
    if total <= MAX_PANES_SHARE {
        return;
    }
    for pane in panes.iter_mut().filter(|pane| pane.has_own_pane()) {
        pane.height_fraction = pane.height_fraction / total * MAX_PANES_SHARE;
    }
}

/// Setzt alle Panes mit eigener Höhe auf die Standardhöhe zurück.
pub fn reset_pane_heights(panes: &mut [IndicatorPane]) {
    for pane in panes.iter_mut().filter(|pane| pane.has_own_pane()) {
        pane.height_fraction = DEFAULT_PANE_FRACTION;
    }
    normalize_pane_heights(panes);
}

/// Oberkanten der Trennlinien in Pixeln: Index 0 liegt zwischen Preischart und
/// erstem Pane, Index `k` zwischen Pane `k − 1` und Pane `k`.
pub fn separator_positions(panes: &[IndicatorPane], height: f64) -> Vec<f64> {
    let own: Vec<&IndicatorPane> = panes.iter().filter(|pane| pane.has_own_pane()).collect();
    if own.is_empty() {
        return Vec::new();
    }
    let total: f64 = own.iter().map(|pane| pane.height_fraction).sum();
    let mut top = height * (1.0 - total).max(MAIN_MIN_SHARE);
    let mut positions = Vec::with_capacity(own.len());
    for pane in own {
        positions.push(top);
        top += (height * pane.height_fraction).max(PANE_MIN_HEIGHT_PX);
    }
    positions
}

/// Die Trennlinie unter `y`, falls es eine gibt.
pub fn separator_at(panes: &[IndicatorPane], height: f64, y: f64) -> Option<usize> {
    separator_positions(panes, height)
        .into_iter()
        .position(|pos| (y - pos).abs() <= SEPARATOR_HIT_PX)
}

/// Ein laufendes Ziehen einer Trennlinie.
#[derive(Debug, Clone)]
pub struct PaneDrag {
    pub separator: usize,
    pub start_y: f64,
    /// Anteile der Panes mit eigener Höhe beim Aufsetzen.
    pub start: Vec<f64>,
}

impl PaneDrag {
    pub fn begin(panes: &[IndicatorPane], separator: usize, y: f64) -> Self {
        Self {
            separator,
            start_y: y,
            start: panes
                .iter()
                .filter(|pane| pane.has_own_pane())
                .map(|pane| pane.height_fraction)
                .collect(),
        }
    }

    /// Setzt die Anteile für einen Zeiger bei `y`. Rechnet immer vom Beginn des
    /// Ziehens aus, damit Klemmen am Rand keinen Versatz hinterlässt.
    pub fn apply(&self, panes: &mut [IndicatorPane], height: f64, y: f64) {
        if height <= 0.0 {
            return;
        }
        let delta = (y - self.start_y) / height;
        let min = PANE_MIN_HEIGHT_PX / height;
        let mut fractions = self.start.clone();
        let k = self.separator;
        if k >= fractions.len() {
            return;
        }

        if k == 0 {
            // Preischart gegen erstes Pane: nach unten ziehen verkleinert das Pane.
            let others: f64 = fractions.iter().skip(1).sum();
            let lo = min.min(self.start[0]);
            let hi = (MAX_PANES_SHARE - others).max(self.start[0]);
            fractions[0] = (self.start[0] - delta).clamp(lo, hi);
        } else {
            // Zwei Panes tauschen Höhe; die Summe bleibt.
            let (above, below) = (self.start[k - 1], self.start[k]);
            let lo = min.min(above) - above;
            let hi = below - min.min(below);
            let moved = delta.clamp(lo, hi.max(lo));
            fractions[k - 1] = above + moved;
            fractions[k] = below - moved;
        }

        for (pane, fraction) in panes
            .iter_mut()
            .filter(|pane| pane.has_own_pane())
            .zip(fractions)
        {
            pane.height_fraction = fraction;
        }
    }
}
