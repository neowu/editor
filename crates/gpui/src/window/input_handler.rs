use std::fmt::Debug;
use std::ops::Range;

use crate::app::App;
use crate::app::AsyncWindowContext;
use crate::geometry::Bounds;
use crate::geometry::Pixels;
use crate::geometry::Point;
use crate::geometry::px;
use crate::keystroke::Keystroke;
use crate::window::Window;
use crate::window::focus::FocusId;

pub struct PlatformInputHandler {
    cx: AsyncWindowContext,
    handler: Box<dyn InputHandler>,
    focus_id: FocusId,
}

/// Text from an input method arrives without a key down that carries a character, so the pointer is
/// hidden here. Empty text is a cancelled or cleared composition.
fn hide_pointer_for_text_input(text: &str, cx: &App) {
    if text_input_hides_pointer(text) {
        cx.platform.hide_cursor_until_mouse_moves();
    }
}

const fn text_input_hides_pointer(text: &str) -> bool {
    !text.is_empty()
}

impl PlatformInputHandler {
    pub(crate) fn new(cx: AsyncWindowContext, handler: Box<dyn InputHandler>, focus_id: FocusId) -> Self {
        Self { cx, handler, focus_id }
    }

    pub fn selected_text_range(&mut self, ignore_disabled_input: bool) -> Option<UTF16Selection> {
        self.cx.update(|window, cx| self.handler.selected_text_range(ignore_disabled_input, window, cx)).ok().flatten()
    }

    pub fn marked_text_range(&mut self) -> Option<Range<usize>> {
        self.cx.update(|window, cx| self.handler.marked_text_range(window, cx)).ok().flatten()
    }

    pub fn text_for_range(&mut self, range_utf16: Range<usize>, adjusted: &mut Option<Range<usize>>) -> Option<String> {
        self.cx.update(|window, cx| self.handler.text_for_range(range_utf16, adjusted, window, cx)).ok().flatten()
    }

    pub fn replace_text_in_range(&mut self, replacement_range: Option<Range<usize>>, text: &str) {
        self.cx
            .update(|window, cx| {
                hide_pointer_for_text_input(text, cx);
                self.handler.replace_text_in_range(replacement_range, text, window, cx);
            })
            .ok();
    }

    pub fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range: Option<Range<usize>>,
    ) {
        self.cx
            .update(|window, cx| {
                hide_pointer_for_text_input(new_text, cx);
                self.handler.replace_and_mark_text_in_range(range_utf16, new_text, new_selected_range, window, cx);
            })
            .ok();
    }

    pub fn unmark_text(&mut self) {
        self.cx.update(|window, cx| self.handler.unmark_text(window, cx)).ok();
    }

    pub fn bounds_for_range(&mut self, range_utf16: Range<usize>) -> Option<Bounds<Pixels>> {
        self.cx.update(|window, cx| self.handler.bounds_for_range(range_utf16, window, cx)).ok().flatten()
    }

    #[allow(dead_code)]
    pub fn apple_press_and_hold_enabled(&mut self) -> bool {
        self.handler.apple_press_and_hold_enabled()
    }

    pub(crate) fn dispatch_input(&mut self, input: &str, window: &mut Window, cx: &mut App) {
        self.handler.replace_text_in_range(None, input, window, cx);
    }

    fn compute_ime_candidate_bounds(
        marked_range: Option<Range<usize>>,
        selection: &UTF16Selection,
        mut bounds_for_range: impl FnMut(Range<usize>) -> Option<Bounds<Pixels>>,
    ) -> Option<Bounds<Pixels>> {
        if let Some(marked_range) = marked_range {
            // Default to the start of the marked (composing) range.
            let mut line_start = marked_range.start;

            // A change in Y while walking back from the caret means we crossed into the previous
            // visual line, so the line start is one position after it.
            let caret = selection.range.end;
            if let Some(caret_bounds) = bounds_for_range(caret..caret) {
                for i in (marked_range.start..caret).rev() {
                    if let Some(b) = bounds_for_range(i..i)
                        && (b.origin.y - caret_bounds.origin.y).abs() > px(0.1)
                    {
                        line_start = i + 1;
                        break;
                    }
                }
            }
            bounds_for_range(line_start..line_start)
        } else {
            // No active composition — use the selection endpoint.
            let offset = if selection.reversed { selection.range.start } else { selection.range.end };
            bounds_for_range(offset..offset)
        }
    }

    pub(crate) fn selected_bounds(&mut self, window: &mut Window, cx: &mut App) -> Option<Bounds<Pixels>> {
        let marked_range = self.handler.marked_text_range(window, cx);
        let selection = self.handler.selected_text_range(true, window, cx)?;
        Self::compute_ime_candidate_bounds(marked_range, &selection, |range| {
            self.handler.bounds_for_range(range, window, cx)
        })
    }

    #[allow(unused)]
    pub fn character_index_for_point(&mut self, point: Point<Pixels>) -> Option<usize> {
        self.cx.update(|window, cx| self.handler.character_index_for_point(point, window, cx)).ok().flatten()
    }

    #[allow(dead_code)]
    pub(crate) fn accepts_text_input(&mut self, window: &mut Window, cx: &mut App) -> bool {
        self.handler.accepts_text_input(window, cx)
    }

    /// `false` while a multi-stroke binding is pending, whatever the handler prefers, because the
    /// next printable key may complete a binding whose prefix already bypassed the IME.
    pub fn query_prefers_ime_for_printable_keys(&mut self) -> bool {
        self.prefers_ime(None)
    }

    /// Like [`Self::query_prefers_ime_for_printable_keys`], but a complete binding for `keystroke`
    /// in the focused context goes before the IME.
    pub fn query_prefers_ime_for_keystroke(&mut self, keystroke: &Keystroke) -> bool {
        self.prefers_ime(Some(keystroke))
    }

    fn prefers_ime(&mut self, keystroke: Option<&Keystroke>) -> bool {
        self.cx
            .update(|window, cx| {
                // The next printable key may complete a chord whose prefix bypassed the IME.
                // lint: expect(module_cycle)
                if window.has_pending_keystrokes() || !self.handler.prefers_ime_for_printable_keys(window, cx) {
                    return false;
                }
                let Some(keystroke) = keystroke else {
                    return true;
                };
                // Focus may have moved since the paint that installed this handler; don't let the
                // IME commit the character into the field that lost focus.
                if !self.focus_id.is_focused(window) {
                    return false;
                }
                // lint: expect(module_cycle)
                !window.has_binding_for_keystroke(keystroke, cx)
            })
            .unwrap_or(false)
    }
}

/// A struct representing a selection in a text buffer, in UTF16 characters.
/// This is different from a range because the head may be before the tail.
#[derive(Debug)]
pub struct UTF16Selection {
    /// The range of text in the document this selection corresponds to
    /// in UTF16 characters.
    pub range: Range<usize>,
    /// Whether the head of this selection is at the start (true), or end (false)
    /// of the range.
    pub reversed: bool,
}

/// Text input from the platform IME; a 1:1 exposure of `NSTextInputClient`. Ranges are in UTF-16
/// characters.
pub trait InputHandler: 'static {
    fn selected_text_range(
        &mut self,
        ignore_disabled_input: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<UTF16Selection>;

    fn marked_text_range(&mut self, window: &mut Window, cx: &mut App) -> Option<Range<usize>>;

    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        adjusted_range: &mut Option<Range<usize>>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<String>;

    fn replace_text_in_range(
        &mut self,
        replacement_range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut App,
    );

    /// Replaces the range and marks the new text as IME 'composing' (`setMarkedText`).
    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut App,
    );

    /// Remove the IME 'composing' state from the document.
    fn unmark_text(&mut self, window: &mut Window, cx: &mut App);

    /// Screen-coordinate bounds of the range, used to position the IME candidate window.
    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Bounds<Pixels>>;

    fn character_index_for_point(&mut self, point: Point<Pixels>, window: &mut Window, cx: &mut App) -> Option<usize>;

    /// Lets an input context opt into raw key repeats; setting ApplePressAndHoldEnabled in
    /// NSUserDefaults (as iTerm does) didn't work.
    #[allow(dead_code)]
    fn apple_press_and_hold_enabled(&mut self) -> bool {
        true
    }

    /// Returns whether this handler is accepting text input to be inserted.
    fn accepts_text_input(&mut self, _window: &mut Window, _cx: &mut App) -> bool {
        true
    }

    /// Route printable keys to a non-ASCII IME before keybinding matching, so bindings like `jj`
    /// don't steal keys it should compose. `true` only where character input is expected.
    fn prefers_ime_for_printable_keys(&mut self, _window: &mut Window, _cx: &mut App) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn text_input_hides_pointer_unless_empty() {
        assert!(super::text_input_hides_pointer("a"));
        assert!(super::text_input_hides_pointer("你"));
        assert!(!super::text_input_hides_pointer(""));
    }
}
