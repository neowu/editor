/// What the host sets for a render. There are no font options, since the font comes from the
/// [`Theme`] and every width is monospace.
#[derive(Clone, Debug)]
pub struct Options {
    /// Font size in pixels.
    pub(crate) font_size: f64,
    /// The most UTF-16 units of source to accept. Mermaid's default `maxTextSize`.
    pub(crate) limit: usize,
    /// The most edges a flowchart may have. `A & B --> C & D` multiplies edges, so a few
    /// kilobytes of source can ask for millions.
    pub(crate) max_edges: usize,
    /// The most UTF-16 units of SVG to produce. A source within the limit can still describe
    /// megabytes of drawing, which would stall rasterizing.
    pub(crate) output_limit: usize,
    /// Space around a diagram. A treemap's `diagramPadding` config takes precedence.
    pub(crate) padding: f64,
}

impl Default for Options {
    fn default() -> Self {
        Self { font_size: 16.0, limit: 50_000, max_edges: 5_000, output_limit: 4_000_000, padding: 8.0 }
    }
}
