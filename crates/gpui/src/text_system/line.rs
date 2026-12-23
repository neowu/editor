use std::ops::Deref;
use std::ops::DerefMut;
use std::sync::Arc;

use smallvec::SmallVec;

use crate::color::Hsla;
use crate::shared_string::SharedString;
use crate::text_system::StrikethroughStyle;
use crate::text_system::UnderlineStyle;
use crate::text_system::line_layout::LineLayout;
use crate::text_system::line_layout::WrappedLineLayout;

/// Set the text decoration for a run of text.
#[derive(Debug, Clone)]
pub(crate) struct DecorationRun {
    /// The length of the run in utf-8 bytes.
    pub(crate) len: u32,

    /// The color for this run.
    pub(crate) color: Hsla,

    /// The background color for this run.
    pub(crate) background_color: Option<Hsla>,

    /// The underline style for this run.
    pub(crate) underline: Option<UnderlineStyle>,

    /// The strikethrough style for this run.
    pub(crate) strikethrough: Option<StrikethroughStyle>,
}

/// A line of text that has been shaped and decorated.
#[derive(Clone, Default, Debug)]
pub struct ShapedLine {
    pub(crate) layout: Arc<LineLayout>,
    /// The text that was shaped for this line.
    pub text: SharedString,
    pub(crate) decoration_runs: SmallVec<[DecorationRun; 1]>,
}

impl Deref for ShapedLine {
    type Target = Arc<LineLayout>;

    fn deref(&self) -> &Self::Target {
        &self.layout
    }
}

impl DerefMut for ShapedLine {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.layout
    }
}

impl ShapedLine {
    /// The length of the line in utf-8 bytes.
    pub fn len(&self) -> usize {
        self.layout.len
    }

    /// Override the len, useful if you're rendering text a
    /// as text b (e.g. rendering invisibles).
    pub fn with_len(mut self, len: usize) -> Self {
        let layout = self.layout.as_ref();
        self.layout = Arc::new(LineLayout {
            font_size: layout.font_size,
            width: layout.width,
            ascent: layout.ascent,
            descent: layout.descent,
            runs: layout.runs.clone(),
            len,
        });
        self
    }
}

/// A line of text that has been shaped, decorated, and wrapped by the text layout system.
#[derive(Default, Debug)]
pub(crate) struct WrappedLine {
    pub(crate) layout: Arc<WrappedLineLayout>,
    /// The text that was shaped for this line.
    pub(crate) text: SharedString,
    pub(crate) decoration_runs: Vec<DecorationRun>,
}

impl Deref for WrappedLine {
    type Target = Arc<WrappedLineLayout>;

    fn deref(&self) -> &Self::Target {
        &self.layout
    }
}

impl DerefMut for WrappedLine {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.layout
    }
}

impl WrappedLine {
    /// The length of the underlying, unwrapped layout, in utf-8 bytes.
    pub(crate) fn len(&self) -> usize {
        self.layout.len()
    }
}

#[cfg(test)]
mod tests {
    use crate::Pixels;
    use crate::px;
    use crate::text_system::monospace_glyphs;

    #[test]
    fn monospace_glyphs_step_one_advance_per_character() {
        let (glyphs, width) = monospace_glyphs("aé b", px(3.));
        let positions: Vec<(usize, Pixels)> = glyphs.iter().map(|glyph| (glyph.index, glyph.position.x)).collect();
        assert_eq!(positions, vec![(0, px(0.)), (1, px(3.)), (3, px(6.)), (4, px(9.))]);
        assert_eq!(width, px(12.));
    }
}
