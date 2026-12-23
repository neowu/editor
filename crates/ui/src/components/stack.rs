use gpui::Div;
use gpui::div;

use crate::traits::styled_ext::StyledExt as _;

/// Horizontally stacks elements. Sets `flex()`, `flex_row()`, `items_center()`.
pub fn h_flex() -> Div {
    div().h_flex()
}

/// Vertically stacks elements. Sets `flex()`, `flex_col()`.
pub fn v_flex() -> Div {
    div().v_flex()
}
