//! Zeichenwerkzeuge mit der Maus: setzen, ziehen, löschen, Rückgängig.
//!
//! Der `EventHandler` reicht Zeigerereignisse hierher; was ein Klick bedeutet,
//! entscheidet der Zustand — ein bereitliegendes Werkzeug setzt, sonst greift ein
//! Anker oder eine Zeichnung, sonst gehört der Klick dem Chart (Pan).

use super::chart_renderer::PRICE_AXIS_WIDTH_PX;
use super::{ChartState, MagnetMode, Seconds};
use crate::primitives::Color;
use crate::rendering::Renderer;
use crate::tools::{ActiveEdit, EditDrag, ToolKind, ToolManager, ToolNode};

/// Wie nah der Zeiger an einem Anker sein muss, um ihn zu greifen.
pub const HANDLE_RADIUS_PX: f64 = 7.0;
/// Reichweite des Magneten zu einem OHLC-Punkt.
const SNAP_THRESHOLD_PX: f64 = 20.0;
/// Bewegung, ab der ein Klick auf eine Zeichnung ein Ziehen wird.
const DRAG_THRESHOLD_PX: f64 = 3.0;
/// Zwei Klicks einer Zweipunkt-Zeichnung, die näher als das liegen, zählen als einer.
const MIN_SPAN_PX: f64 = 3.0;

impl ChartState {
    /// Liegt der Punkt auf dem Preischart (nicht auf Achsen, Panes oder Zeitleiste)?
    pub(super) fn in_main_area(&self, x: f64, y: f64) -> bool {
        let vp = &self.viewport;
        let bottom = f64::from(vp.dimensions.height) - vp.pane_inset;
        x >= 0.0
            && x <= f64::from(vp.dimensions.width) - PRICE_AXIS_WIDTH_PX
            && y >= 0.0
            && y <= bottom
    }

    /// Rastet `(time, price)` auf den nächsten OHLC-Punkt, wenn der Magnet an ist.
    pub fn snap_point(&self, time: Seconds, price: f64) -> (Seconds, f64) {
        if self.magnet_mode == MagnetMode::Off || self.candles().is_empty() {
            return (time, price);
        }
        // Nur die Kerzen in Reichweite: je Mausbewegung über alle zu laufen
        // wäre bei langen Reihen verschwendet.
        let vp = &self.viewport;
        let px = vp.time_to_x(time);
        let count = self.candles().len();
        let first = vp.x_to_bar(px - SNAP_THRESHOLD_PX).floor().max(0.0) as usize;
        let last = (vp.x_to_bar(px + SNAP_THRESHOLD_PX).ceil().max(0.0) as usize + 1).min(count);
        if first >= last {
            return (time, price);
        }
        self.tool_manager.snap_to_candle(
            time,
            price,
            &self.candles()[first..last],
            SNAP_THRESHOLD_PX,
            vp,
        )
    }

    /// Zeit und Preis unter dem Zeiger, mit Magnet.
    fn pointer_node(&self, x: f64, y: f64) -> ToolNode {
        let time = self.viewport.x_to_time(x);
        let price = self.viewport.y_to_price(y);
        let (time, price) = self.snap_point(time, price);
        ToolNode::new(time, price)
    }

    // --- Verlauf ---

    fn snapshot_tools(&self) -> String {
        self.tool_manager.to_json().unwrap_or_default()
    }

    /// Merkt den Stand der Zeichnungen als Rückgängig-Schritt; jede Änderung ruft das
    /// vor dem Ändern. Zählt zugleich die Änderung für `tool_input.revision`.
    pub fn push_tool_undo(&mut self) {
        let snapshot = self.snapshot_tools();
        self.tool_input.push_undo(snapshot);
        self.tool_input.bump();
    }

    fn restore_tools(&mut self, json: &str) {
        if let Ok(manager) = ToolManager::from_json(json) {
            self.tool_manager = manager;
        }
        let manager = &self.tool_manager;
        self.selected_tools
            .retain(|id| manager.get_tool(id).is_some());
        self.tool_input.edit = None;
        self.tool_input.hover_handle = None;
        self.tool_input.bump();
        self.mark_dirty();
    }

    /// Macht die letzte Änderung der Zeichnungen rückgängig.
    pub fn undo_tools(&mut self) -> bool {
        let current = self.snapshot_tools();
        let Some(snapshot) = self.tool_input.pop_undo(current) else {
            return false;
        };
        self.restore_tools(&snapshot);
        true
    }

    /// Stellt die zuletzt rückgängig gemachte Änderung wieder her.
    pub fn redo_tools(&mut self) -> bool {
        let current = self.snapshot_tools();
        let Some(snapshot) = self.tool_input.pop_redo(current) else {
            return false;
        };
        self.restore_tools(&snapshot);
        true
    }

    // --- Setzen ---

    /// Legt ein Werkzeug bereit (`Some`) oder nimmt es weg (`None`). Ein angefangenes
    /// Setzen wird verworfen; die Auswahl auch, damit keine Anker neben der Vorschau stehen.
    pub fn arm_tool(&mut self, kind: Option<ToolKind>) {
        self.tool_input.reset_placement();
        self.tool_input.armed = kind;
        self.tool_input.edit = None;
        self.tool_input.hover_handle = None;
        if kind.is_some() {
            self.selected_tools.clear();
        }
        self.mark_dirty();
    }

    /// Verwirft ein laufendes Setzen oder, wenn keins läuft, die Auswahl.
    /// Gibt `true`, wenn sich etwas geändert hat.
    pub fn cancel_tool_input(&mut self) -> bool {
        let input = &self.tool_input;
        let placing =
            input.armed.is_some() || !input.anchors.is_empty() || input.pending_text.is_some();
        if placing {
            self.tool_input.reset_placement();
        } else if !self.selected_tools.is_empty() {
            self.selected_tools.clear();
        } else {
            return false;
        }
        self.mark_dirty();
        true
    }

    fn finish_placement(&mut self, kind: ToolKind) {
        if kind == ToolKind::Text {
            // Den Text kann der Kern nicht erfragen: der Anker wartet, bis die
            // Einbindung die Beschriftung liefert (`commit_pending_text`).
            self.tool_input.pending_text = self.tool_input.anchors.first().cloned();
            self.tool_input.anchors.clear();
            self.tool_input.preview = None;
            return;
        }
        let points = std::mem::take(&mut self.tool_input.anchors);
        let id = self.tool_manager.generate_id(kind.id_prefix());
        if let Some(tool) = kind.build(id.clone(), &points) {
            self.push_tool_undo();
            self.tool_manager.add_tool(tool);
            self.selected_tools = vec![id];
        }
        self.tool_input.reset_placement();
    }

    /// Ein Klick bei bereitliegendem Werkzeug. Gibt `true`, wenn er verbraucht ist.
    fn place_click(&mut self, x: f64, y: f64, kind: ToolKind) -> bool {
        // Wartet ein Text auf seine Beschriftung, bleibt der Chart ruhig.
        if self.tool_input.pending_text.is_some() || !self.in_main_area(x, y) {
            return true;
        }
        let node = self.pointer_node(x, y);
        if let (2, Some(first)) = (kind.clicks(), self.tool_input.anchors.first()) {
            let dx = self.viewport.time_to_x(first.time) - self.viewport.time_to_x(node.time);
            let dy = self.viewport.price_to_y(first.price) - self.viewport.price_to_y(node.price);
            if dx.hypot(dy) < MIN_SPAN_PX {
                return true;
            }
        }
        self.tool_input.anchors.push(node);
        if self.tool_input.anchors.len() >= kind.clicks() {
            self.finish_placement(kind);
        }
        self.mark_dirty();
        true
    }

    /// Setzt den wartenden Textanker mit `text` als Beschriftung. Gibt die ID der
    /// neuen Zeichnung; bei leerem Text oder ohne wartenden Anker `None` und das
    /// Werkzeug ist weggenommen.
    pub fn commit_pending_text(&mut self, text: &str) -> Option<String> {
        let anchor = self.tool_input.pending_text.take();
        let text = text.trim();
        let anchor = match anchor {
            Some(anchor) if !text.is_empty() => anchor,
            _ => {
                self.tool_input.reset_placement();
                self.mark_dirty();
                return None;
            }
        };
        let id = self.tool_manager.generate_id(ToolKind::Text.id_prefix());
        self.push_tool_undo();
        self.tool_manager
            .add_tool(ToolKind::build_text(id.clone(), anchor, text));
        self.selected_tools = vec![id.clone()];
        self.tool_input.reset_placement();
        self.mark_dirty();
        Some(id)
    }

    // --- Ändern ---

    /// Der Anker einer ausgewählten Zeichnung unter `(x, y)`: Werkzeug-ID und Knotenindex.
    fn handle_at(&self, x: f64, y: f64) -> Option<(String, usize)> {
        let vp = &self.viewport;
        self.tool_manager
            .tools()
            .iter()
            .rev()
            .filter(|tool| self.selected_tools.iter().any(|id| id == tool.id()))
            .find_map(|tool| {
                tool.nodes()
                    .iter()
                    .position(|node| {
                        let nx = vp.time_to_x(node.time);
                        let ny = vp.price_to_y(node.price);
                        (nx - x).hypot(ny - y) <= HANDLE_RADIUS_PX
                    })
                    .map(|index| (tool.id().to_string(), index))
            })
    }

    /// Ein Klick ohne bereitliegendes Werkzeug: greift einen Anker oder eine
    /// Zeichnung, sonst hebt er die Auswahl auf und gehört dem Chart.
    fn edit_click(&mut self, x: f64, y: f64) -> bool {
        if !self.in_main_area(x, y) {
            return false;
        }
        let snapshot = self.snapshot_tools();
        let origin = (x, y);

        if let Some((id, index)) = self.handle_at(x, y) {
            self.tool_input.hover_handle = Some((id.clone(), index));
            self.tool_input.edit = Some(ActiveEdit {
                drag: EditDrag::Handle { id, index },
                snapshot,
                origin,
                moved: false,
            });
            self.mark_dirty();
            return true;
        }

        let hit = self
            .tool_manager
            .hit_test(x, y, &self.viewport)
            .map(str::to_string);
        if let Some(id) = hit {
            if !self.selected_tools.contains(&id) {
                self.selected_tools = vec![id];
            }
            let last = (
                self.viewport.x_to_time(x).get(),
                self.viewport.y_to_price(y),
            );
            self.tool_input.edit = Some(ActiveEdit {
                drag: EditDrag::Body { last },
                snapshot,
                origin,
                moved: false,
            });
            self.mark_dirty();
            return true;
        }

        if !self.selected_tools.is_empty() {
            self.selected_tools.clear();
            self.tool_input.hover_handle = None;
            self.mark_dirty();
        }
        false
    }

    /// Linke Maustaste gedrückt. Gibt `true`, wenn das Werkzeug-System den Klick
    /// verbraucht hat — dann beginnt kein Pan.
    pub fn tool_press(&mut self, x: f64, y: f64) -> bool {
        match self.tool_input.armed {
            Some(kind) => self.place_click(x, y, kind),
            None => self.edit_click(x, y),
        }
    }

    /// Zeiger bewegt. Gibt `true`, solange eine Zeichnung gezogen wird.
    pub fn tool_move(&mut self, x: f64, y: f64) -> bool {
        if let Some(mut edit) = self.tool_input.edit.take() {
            if !edit.moved {
                if (x - edit.origin.0).hypot(y - edit.origin.1) < DRAG_THRESHOLD_PX {
                    self.tool_input.edit = Some(edit);
                    return true;
                }
                edit.moved = true;
                // Erst die erste echte Bewegung ist eine Änderung — ein Klick nicht.
                self.tool_input.push_undo(edit.snapshot.clone());
            }
            self.apply_edit(&mut edit.drag, x, y);
            self.tool_input.edit = Some(edit);
            self.mark_dirty();
            return true;
        }

        if self.tool_input.armed.is_some() {
            self.tool_input.preview = self.in_main_area(x, y).then(|| self.pointer_node(x, y));
            self.mark_dirty();
        } else if !self.selected_tools.is_empty() {
            let hover = self.handle_at(x, y);
            if hover != self.tool_input.hover_handle {
                self.tool_input.hover_handle = hover;
                self.mark_dirty();
            }
        }
        false
    }

    fn apply_edit(&mut self, drag: &mut EditDrag, x: f64, y: f64) {
        match drag {
            EditDrag::Handle { id, index } => {
                let node = self.pointer_node(x, y);
                if let Some(target) = self
                    .tool_manager
                    .get_tool_mut(id)
                    .and_then(|tool| tool.nodes_mut().get_mut(*index))
                {
                    *target = node;
                }
            }
            EditDrag::Body { last } => {
                let time = self.viewport.x_to_time(x).get();
                let price = self.viewport.y_to_price(y);
                let (dt, dp) = (time - last.0, price - last.1);
                self.tool_manager.move_many(&self.selected_tools, dt, dp);
                *last = (time, price);
            }
        }
    }

    /// Maustaste losgelassen oder Zeiger verlassen: ein Ziehen endet. Zählt die
    /// Änderung, wenn sich wirklich etwas bewegt hat.
    pub fn tool_release(&mut self) {
        if let Some(edit) = self.tool_input.edit.take() {
            if edit.moved {
                self.tool_input.bump();
            }
            self.mark_dirty();
        }
    }

    /// Zeiger hat den Chart verlassen: Vorschau und Hover weg.
    pub fn tool_pointer_left(&mut self) {
        self.tool_release();
        self.tool_input.preview = None;
        self.tool_input.hover_handle = None;
        self.mark_dirty();
    }

    /// Löscht die ausgewählten Zeichnungen als einen Rückgängig-Schritt.
    pub fn delete_selection(&mut self) -> bool {
        if self.selected_tools.is_empty() {
            return false;
        }
        self.push_tool_undo();
        let ids = std::mem::take(&mut self.selected_tools);
        self.tool_manager.remove_many(&ids);
        self.tool_input.hover_handle = None;
        self.mark_dirty();
        true
    }

    /// Cursor-Form, die die Werkzeug-Eingabe an dieser Stelle verlangt.
    pub fn tool_cursor(&self, x: f64, y: f64) -> Option<&'static str> {
        if self.tool_input.edit.as_ref().is_some_and(|e| e.moved) {
            return Some("grabbing");
        }
        if !self.in_main_area(x, y) {
            return None;
        }
        if self.tool_input.armed.is_some() {
            return Some("crosshair");
        }
        if self.handle_at(x, y).is_some() {
            return Some("grab");
        }
        self.tool_manager
            .hit_test(x, y, &self.viewport)
            .map(|_| "move")
    }
}

/// Vorschau des Werkzeugs, das gerade gesetzt wird: die schon gesetzten Punkte,
/// der Punkt unter dem Zeiger und — sobald er das Werkzeug vollendete — die
/// Zeichnung selbst, halbdurchsichtig.
pub(crate) fn render_tool_preview(state: &ChartState, renderer: &mut dyn Renderer) {
    let input = &state.tool_input;
    let Some(kind) = input.armed else {
        return;
    };
    let vp = &state.viewport;
    let accent = Color::rgba(88, 166, 255, 0.95);
    let dot = |renderer: &mut dyn Renderer, node: &ToolNode| {
        renderer.draw_circle(
            vp.time_to_x(node.time),
            vp.price_to_y(node.price),
            3.5,
            accent,
        );
    };

    for node in input.anchors.iter().chain(input.pending_text.iter()) {
        dot(renderer, node);
    }
    let Some(point) = &input.preview else {
        return;
    };
    if input.pending_text.is_some() {
        return;
    }

    if kind != ToolKind::Text && input.anchors.len() + 1 == kind.clicks() {
        let mut points = input.anchors.clone();
        points.push(point.clone());
        if let Some(mut tool) = kind.build("preview".to_string(), &points) {
            tool.set_color(tool.color().with_alpha(0.6));
            tool.render(renderer, vp);
        }
    }
    dot(renderer, point);
}
