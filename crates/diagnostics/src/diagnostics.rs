use buffer_diagnostics::BufferDiagnosticsEditor;
use gpui::App;
use workspace::WorkspaceActions;

use crate::diagnostic_renderer::DiagnosticRenderer;

mod buffer_diagnostics;
mod diagnostic_excerpt;
mod diagnostic_renderer;
pub mod items;
mod project_diagnostics;

pub(crate) use project_diagnostics::ProjectDiagnosticsEditor;

pub fn init(workspace_actions: &mut WorkspaceActions, cx: &mut App) {
    editor::set_diagnostic_renderer(DiagnosticRenderer {}, cx);
    ProjectDiagnosticsEditor::register(workspace_actions);
    BufferDiagnosticsEditor::register(workspace_actions);
}
