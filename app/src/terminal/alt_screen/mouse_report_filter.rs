use crate::terminal::TerminalModel;
use crate::terminal::model::grid::grid_handler::TermMode;
use crate::terminal::model::index::Point;
use crate::terminal::model::mouse::{MouseButton, MouseState};

#[cfg(test)]
#[path = "mouse_report_filter_tests.rs"]
mod tests;

/// Mouse motion tracking requested by the program running in the terminal.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MouseTrackingModes {
    /// Button-event tracking (DECSET 1002): motion is reported only while a button is held.
    pub drag: bool,
    /// Any-event tracking (DECSET 1003): every motion is reported.
    pub any_motion: bool,
}

impl MouseTrackingModes {
    pub fn from_model(model: &TerminalModel) -> Self {
        Self {
            drag: model.is_term_mode_set(TermMode::MOUSE_DRAG),
            any_motion: model.is_term_mode_set(TermMode::MOUSE_MOTION),
        }
    }
}

/// Decides which mouse events are forwarded to the PTY as mouse reports.
///
/// The OS delivers many motion events per terminal cell. Programs like full-screen TUIs redraw on
/// every report, and that redraw output competes with the UI thread for the terminal model lock,
/// so motion is only reported when the program asked for it and the cell actually changed.
#[derive(Debug, Default)]
pub struct MouseReportFilter {
    last_motion_point: Option<Point>,
}

impl MouseReportFilter {
    pub fn should_report(&mut self, mouse_state: &MouseState, modes: MouseTrackingModes) -> bool {
        match mouse_state.button() {
            MouseButton::LeftDrag => {
                (modes.drag || modes.any_motion)
                    && self.is_new_motion_point(mouse_state.maybe_point())
            }
            MouseButton::Move => {
                modes.any_motion && self.is_new_motion_point(mouse_state.maybe_point())
            }
            MouseButton::Left | MouseButton::Right | MouseButton::Wheel => {
                self.last_motion_point = None;
                true
            }
        }
    }

    fn is_new_motion_point(&mut self, point: Option<Point>) -> bool {
        if point.is_some() && point == self.last_motion_point {
            return false;
        }
        self.last_motion_point = point;
        true
    }
}
