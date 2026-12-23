use std::fmt;
use std::hash::Hash;
use std::hash::Hasher;

/// An SVG compiled into the binary, identified by its path under `assets/`.
#[derive(Clone, Copy)]
pub struct SvgIcon {
    pub(crate) path: &'static str,
    pub(crate) svg: &'static [u8],
}

impl SvgIcon {
    /// The icon's path under `assets/`, which identifies it.
    pub const fn path(self) -> &'static str {
        self.path
    }

    pub const fn svg(self) -> &'static [u8] {
        self.svg
    }
}

// Identity is the path; comparing the bytes would be slower for the same answer.
impl PartialEq for SvgIcon {
    fn eq(&self, other: &Self) -> bool {
        self.path == other.path
    }
}

impl Eq for SvgIcon {}

impl Hash for SvgIcon {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.path.hash(state);
    }
}

impl fmt::Debug for SvgIcon {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.path)
    }
}
