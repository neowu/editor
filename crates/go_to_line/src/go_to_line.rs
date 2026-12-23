use editor::Editor;
use gpui::ActionTable;
use modal::GoToLine;

mod caret_position;
pub mod cursor_position;
mod modal;

pub fn init(editor_actions: &mut ActionTable<Editor>) {
    editor_actions.add(GoToLine::toggle);
}
