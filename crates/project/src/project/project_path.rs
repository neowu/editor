use std::fmt::Debug;
use std::hash::Hash;
use std::sync::Arc;

use gpui::App;
use language::WorktreeId;
use path::rel_path::RelPath;

#[derive(Clone, Debug, Eq, PartialEq, Hash, PartialOrd, Ord)]
pub struct ProjectPath {
    pub worktree_id: WorktreeId,
    pub path: Arc<RelPath>,
}

impl ProjectPath {
    pub fn from_file(value: &dyn language::File, cx: &App) -> Self {
        ProjectPath { worktree_id: value.worktree_id(cx), path: Arc::clone(value.path()) }
    }
}

impl<P: Into<Arc<RelPath>>> From<(WorktreeId, P)> for ProjectPath {
    fn from((worktree_id, path): (WorktreeId, P)) -> Self {
        Self { worktree_id, path: path.into() }
    }
}
