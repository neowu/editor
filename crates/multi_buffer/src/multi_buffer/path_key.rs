use std::sync::Arc;

use gpui::App;
use gpui::Entity;
use language::Buffer;
use path::rel_path::RelPath;

#[derive(PartialEq, Eq, Ord, PartialOrd, Clone, Hash, Debug)]
pub struct PathKey {
    // Used by the derived PartialOrd & Ord
    sort_prefix: Option<u64>,
    path: Arc<RelPath>,
}

impl PathKey {
    pub(crate) fn min() -> Self {
        Self { sort_prefix: None, path: RelPath::empty_arc() }
    }

    pub(crate) fn sorted(sort_prefix: u64) -> Self {
        Self { sort_prefix: Some(sort_prefix), path: RelPath::empty_arc() }
    }
    pub const fn with_sort_prefix(sort_prefix: u64, path: Arc<RelPath>) -> Self {
        Self { sort_prefix: Some(sort_prefix), path }
    }

    pub fn for_buffer(buffer: &Entity<Buffer>, cx: &App) -> Self {
        let buffer = buffer.read(cx);
        if let Some(file) = buffer.file() {
            Self::with_sort_prefix(file.worktree_id(cx).to_usize() as u64, Arc::clone(file.path()))
        } else {
            Self {
                sort_prefix: None,
                path: RelPath::from_unix_str(&buffer.buffer_id().to_string())
                    .expect("buffer id is a valid path")
                    .into_arc(),
            }
        }
    }
}
