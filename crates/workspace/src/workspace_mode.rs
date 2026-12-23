/// What fills the window below the title bar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WorkspaceMode {
    /// Docks and center panes.
    #[default]
    Editor,
    /// Only the git history pane (git graph and commit tabs).
    GitHistory,
    /// Only terminal panes.
    Terminal,
}

impl WorkspaceMode {
    /// Buffers outside the project (commit revisions) stay in the history pane.
    pub fn opens_in_history_pane(self, is_project_file: bool) -> bool {
        self == WorkspaceMode::GitHistory && !is_project_file
    }

    /// Whether this mode shows the docks. Dock actions are ignored in modes
    /// without them, rather than acting on hidden docks or switching modes.
    pub const fn has_docks(self) -> bool {
        matches!(self, WorkspaceMode::Editor)
    }

    /// Whether the finder searches files and symbols here; they belong to
    /// Editor mode, so in the other modes it only lists commands.
    pub const fn has_finder(self) -> bool {
        matches!(self, WorkspaceMode::Editor)
    }
}

#[cfg(test)]
mod tests {
    use actions::mode::Editor;
    use actions::mode::GitHistory;

    use super::*;

    #[test]
    fn mode_action_names() {
        use gpui::Action as _;

        // The built-in keymap binds `cmd-1` / `cmd-2` by these names.
        assert_eq!(Editor.name(), "mode::Editor");
        assert_eq!(GitHistory.name(), "mode::GitHistory");
    }

    #[test]
    fn opens_in_history_pane() {
        assert!(WorkspaceMode::GitHistory.opens_in_history_pane(false));
        assert!(!WorkspaceMode::GitHistory.opens_in_history_pane(true));
        assert!(!WorkspaceMode::Editor.opens_in_history_pane(false));
        assert!(!WorkspaceMode::Editor.opens_in_history_pane(true));
    }

    #[test]
    fn has_finder() {
        assert!(WorkspaceMode::Editor.has_finder());
        assert!(!WorkspaceMode::GitHistory.has_finder());
        assert!(!WorkspaceMode::Terminal.has_finder());
    }

    #[test]
    fn has_docks() {
        assert!(WorkspaceMode::Editor.has_docks());
        assert!(!WorkspaceMode::GitHistory.has_docks());
    }
}
