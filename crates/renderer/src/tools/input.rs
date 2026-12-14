//! Zustand der Werkzeug-Eingabe: welches Werkzeug bereitliegt, wie weit das Setzen
//! ist, was gerade gezogen wird — und der Verlauf für Rückgängig/Wiederholen.
//!
//! Nur Daten und kleine Hilfen. Die Abläufe (Klick setzt, Griff ziehen, Entf)
//! liegen in `core::tool_interaction`, weil sie Viewport, Kerzen und Auswahl des
//! `ChartState` brauchen.

use super::{
    ChartTool, Ellipse, FibonacciRetracement, HorizontalLine, Rectangle, TextLabel, ToolNode,
    TrendLine, VerticalLine,
};

/// So viele Schritte hält der Verlauf vor.
const HISTORY_LIMIT: usize = 50;

/// Ein Werkzeug, das sich mit der Maus setzen lässt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolKind {
    Trend,
    HLine,
    VLine,
    Rect,
    Fib,
    Ellipse,
    Text,
}

impl ToolKind {
    /// Aus dem Namen der Einbindung: `trend`, `hline`, `vline`, `rect`, `fib`,
    /// `ellipse`, `text`.
    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "trend" => Self::Trend,
            "hline" => Self::HLine,
            "vline" => Self::VLine,
            "rect" => Self::Rect,
            "fib" => Self::Fib,
            "ellipse" => Self::Ellipse,
            "text" => Self::Text,
            _ => return None,
        })
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Trend => "trend",
            Self::HLine => "hline",
            Self::VLine => "vline",
            Self::Rect => "rect",
            Self::Fib => "fib",
            Self::Ellipse => "ellipse",
            Self::Text => "text",
        }
    }

    /// Klicks, bis das Werkzeug fertig ist.
    pub fn clicks(self) -> usize {
        match self {
            Self::Trend | Self::Rect | Self::Fib | Self::Ellipse => 2,
            Self::HLine | Self::VLine | Self::Text => 1,
        }
    }

    /// Präfix der vergebenen ID (`trend-3`).
    pub fn id_prefix(self) -> &'static str {
        self.as_str()
    }

    /// Baut das Werkzeug aus den gesetzten Punkten. `None` für `Text` (braucht
    /// den Beschriftungstext) und bei zu wenigen Punkten.
    pub fn build(self, id: String, points: &[ToolNode]) -> Option<Box<dyn ChartTool>> {
        let first = points.first()?.clone();
        let second = points.get(1).cloned();
        Some(match self {
            Self::Trend => Box::new(TrendLine::with_nodes(id, first, second?)),
            Self::Rect => Box::new(Rectangle::with_corners(id, first, second?)),
            Self::Fib => Box::new(FibonacciRetracement::with_points(id, first, second?)),
            Self::Ellipse => Box::new(Ellipse::with_corners(id, first, second?)),
            Self::HLine => Box::new(HorizontalLine::with_price(id, first.time, first.price)),
            Self::VLine => Box::new(VerticalLine::with_time(id, first.time, first.price)),
            Self::Text => return None,
        })
    }

    /// Das Beschriftungs-Werkzeug an einem Punkt.
    pub fn build_text(id: String, at: ToolNode, text: &str) -> Box<dyn ChartTool> {
        Box::new(TextLabel::new(id, at, text))
    }
}

/// Eine laufende Änderung an bestehenden Zeichnungen.
#[derive(Debug, Clone)]
pub enum EditDrag {
    /// Ein Ankerpunkt wird gezogen.
    Handle { id: String, index: usize },
    /// Die Auswahl wird als Ganzes verschoben; `last` ist die letzte Zeigerlage
    /// in Zeit und Preis.
    Body { last: (i64, f64) },
}

/// Eine Änderung, die erst mit der ersten echten Bewegung zählt: ein Klick ohne
/// Ziehen soll weder einen Verlaufsschritt noch eine Änderungsmeldung auslösen.
#[derive(Debug, Clone)]
pub struct ActiveEdit {
    pub drag: EditDrag,
    /// Zustand vor der Änderung, für den Verlauf.
    pub snapshot: String,
    /// Zeigerlage beim Aufsetzen in Pixeln.
    pub origin: (f64, f64),
    pub moved: bool,
}

/// Alles, was die Werkzeug-Eingabe zwischen zwei Ereignissen festhält.
#[derive(Debug, Default)]
pub struct ToolInput {
    /// Das Werkzeug, das der nächste Klick setzt.
    pub armed: Option<ToolKind>,
    /// Schon gesetzte Punkte des laufenden Werkzeugs.
    pub anchors: Vec<ToolNode>,
    /// Der Punkt unter dem Zeiger (nach Magnet), für die Vorschau.
    pub preview: Option<ToolNode>,
    /// Ein gesetzter Textanker, der auf seine Beschriftung wartet.
    pub pending_text: Option<ToolNode>,
    /// Laufende Änderung an bestehenden Zeichnungen.
    pub edit: Option<ActiveEdit>,
    /// Der Anker, über dem der Zeiger steht: Werkzeug-ID und Knotenindex.
    pub hover_handle: Option<(String, usize)>,
    /// Zähler, der bei jeder Änderung der Zeichnungen wächst.
    pub revision: u32,
    undo: Vec<String>,
    redo: Vec<String>,
}

impl ToolInput {
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    /// Merkt einen Zustand als Rückgängig-Schritt und leert den Wiederholen-Stapel.
    pub fn push_undo(&mut self, snapshot: String) {
        self.undo.push(snapshot);
        if self.undo.len() > HISTORY_LIMIT {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    /// Tauscht den aktuellen gegen den letzten Rückgängig-Zustand.
    pub fn pop_undo(&mut self, current: String) -> Option<String> {
        let snapshot = self.undo.pop()?;
        self.redo.push(current);
        if self.redo.len() > HISTORY_LIMIT {
            self.redo.remove(0);
        }
        Some(snapshot)
    }

    /// Tauscht den aktuellen gegen den letzten Wiederholen-Zustand.
    pub fn pop_redo(&mut self, current: String) -> Option<String> {
        let snapshot = self.redo.pop()?;
        self.undo.push(current);
        if self.undo.len() > HISTORY_LIMIT {
            self.undo.remove(0);
        }
        Some(snapshot)
    }

    pub fn bump(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    /// Verwirft ein laufendes Setzen (nicht die Auswahl, nicht den Verlauf).
    pub fn reset_placement(&mut self) {
        self.armed = None;
        self.anchors.clear();
        self.preview = None;
        self.pending_text = None;
    }
}
