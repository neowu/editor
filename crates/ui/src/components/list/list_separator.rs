use gpui::App;
use gpui::IntoElement;
use gpui::RenderOnce;
use gpui::Styled as _;
use gpui::Window;
use gpui::div;

use crate::styles::DynamicSpacing;

#[derive(IntoElement)]
pub(crate) struct ListSeparator;

impl RenderOnce for ListSeparator {
    fn render(self, _window: &mut Window, _: &mut App) -> impl IntoElement {
        div().h_px().w_full().my(DynamicSpacing::Base06.rems()).bg(theme::theme().colors().border_variant)
    }
}
