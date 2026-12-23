use selector::LanguageSelector;
use workspace::WorkspaceActions;

mod active_buffer_language;
mod selector;

pub use active_buffer_language::ActiveBufferLanguage;

pub fn init(workspace_actions: &mut WorkspaceActions) {
    LanguageSelector::register(workspace_actions);
}
