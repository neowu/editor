use gpui::App;
use gpui::IntoElement;
use gpui::ParentElement as _;
use gpui::RenderOnce;
use gpui::Styled as _;
use gpui::Window;
use gpui::div;

use crate::components::icon::Icon;
use crate::components::icon::icon_decoration::IconDecoration;

#[derive(IntoElement)]
pub struct DecoratedIcon {
    icon: Icon,
    decoration: Option<IconDecoration>,
}

impl DecoratedIcon {
    pub const fn new(icon: Icon, decoration: Option<IconDecoration>) -> Self {
        Self { icon, decoration }
    }
}

impl RenderOnce for DecoratedIcon {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        div().relative().size(self.icon.size).child(self.icon).children(self.decoration)
    }
}
