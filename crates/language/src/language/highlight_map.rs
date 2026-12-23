use std::num::NonZeroU32;
use std::str;
use std::sync::Arc;

#[derive(Clone, Debug)]
pub(crate) struct HighlightMap(Arc<[Option<HighlightId>]>);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct CaptureId(pub(crate) u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HighlightId(NonZeroU32);

impl HighlightId {
    pub const TABSTOP_INSERT_ID: HighlightId = HighlightId(NonZeroU32::new(u32::MAX - 1).unwrap());
    pub const TABSTOP_REPLACE_ID: HighlightId = HighlightId(NonZeroU32::new(u32::MAX - 2).unwrap());

    fn new(capture_id: u32) -> Self {
        Self(NonZeroU32::new(capture_id + 1).unwrap_or(NonZeroU32::MAX))
    }
}

impl From<HighlightId> for usize {
    fn from(value: HighlightId) -> Self {
        value.0.get() as usize - 1
    }
}

impl HighlightMap {
    #[inline]
    fn from_ids(highlight_ids: impl IntoIterator<Item = Option<HighlightId>>) -> Self {
        Self(highlight_ids.into_iter().collect())
    }

    #[inline]
    pub(crate) fn get(&self, capture_id: CaptureId) -> Option<HighlightId> {
        self.0.get(capture_id.0 as usize).copied().flatten()
    }
}

impl Default for HighlightMap {
    fn default() -> Self {
        Self(Arc::new([]))
    }
}

/// The highlight the theme gives a capture name.
pub fn highlight_id_for_name(name: &str) -> Option<HighlightId> {
    theme::theme().syntax().highlight_id(name).map(HighlightId::new)
}

/// Maps captures to the theme's highlight ids, which are the same in both appearances.
pub(crate) fn build_highlight_map(capture_names: &[&str]) -> HighlightMap {
    let theme = theme::theme().syntax();
    HighlightMap::from_ids(
        capture_names.iter().map(|capture_name| theme.highlight_id(capture_name).map(HighlightId::new)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_highlight_map_resolves_captures_against_the_theme() {
        let map = build_highlight_map(&["keyword", "string.escape.unicode", "no_such_capture"]);
        let id = |capture| map.get(CaptureId(capture));
        assert!(id(0).is_some());
        assert_eq!(id(0), highlight_id_for_name("keyword"));
        // Falls back to the closest parent capture the theme styles.
        assert_eq!(id(1), highlight_id_for_name("string.escape"));
        assert_ne!(id(1), highlight_id_for_name("string"));
        assert_eq!(id(2), None);
        assert_eq!(id(3), None);
    }
}
