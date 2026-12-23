use git::status::FileStatus;
use gpui::App;
use gpui::IntoElement;
use gpui::RenderOnce;
use gpui::Window;
use ui::Color;
use ui::Icon;

pub(crate) fn git_status_icon(status: FileStatus) -> impl IntoElement {
    GitStatusIcon::new(status)
}

/// A visual representation of a file's Git status.
#[derive(IntoElement)]
struct GitStatusIcon {
    status: FileStatus,
}

impl GitStatusIcon {
    const fn new(status: FileStatus) -> Self {
        Self { status }
    }
}

impl RenderOnce for GitStatusIcon {
    fn render(self, _window: &mut Window, _: &mut App) -> impl IntoElement {
        let status = self.status;

        let (icon_name, color) = if status.is_conflicted() {
            (icons::WARNING, theme::theme().colors().version_control_conflict)
        } else if status.is_deleted() {
            (icons::SQUARE_MINUS, theme::theme().colors().version_control_deleted)
        } else if status.is_modified() {
            (icons::SQUARE_DOT, theme::theme().colors().version_control_modified)
        } else {
            (icons::SQUARE_PLUS, theme::theme().colors().version_control_added)
        };

        Icon::new(icon_name).color(Color::Custom(color))
    }
}
