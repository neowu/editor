use gpui::App;
use workspace::WorkspaceActions;

pub mod buffer_search;
pub mod project_search;
pub(crate) mod search_bar;
mod search_options;
pub mod search_status_button;

pub use buffer_search::BufferSearchBar;
pub use project_search::ProjectSearchView;
pub use search_options::SearchOptions;

pub fn init(workspace_actions: &mut WorkspaceActions, cx: &mut App) {
    buffer_search::init(workspace_actions);
    project_search::init(workspace_actions, cx);
    project_search::text_finder::init(workspace_actions);
}
