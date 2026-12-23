use gpui::AnyElement;
use gpui::App;
use gpui::FluentBuilder as _;
use gpui::IntoElement;
use gpui::ParentElement;
use gpui::RenderOnce;
use gpui::Styled as _;
use gpui::Window;
use smallvec::SmallVec;

use crate::components::label::Label;
use crate::components::label::LabelCommon as _;
use crate::components::stack::v_flex;
use crate::styles::Color;
use crate::styles::DynamicSpacing;

/// Vertical list that shows "No items" when it has no children.
#[derive(IntoElement, Default)]
pub(crate) struct List {
    children: SmallVec<[AnyElement; 2]>,
}

impl List {
    pub(crate) fn new() -> Self {
        Self::default()
    }
}

impl ParentElement for List {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for List {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        v_flex().w_full().py(DynamicSpacing::Base04.rems()).map(|this| {
            if self.children.is_empty() {
                this.px_2().child(Label::new("No items").color(Color::Muted))
            } else {
                this.children(self.children)
            }
        })
    }
}
