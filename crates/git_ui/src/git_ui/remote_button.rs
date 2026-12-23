use git::repository::Branch;
use git::repository::Upstream;
use git::repository::UpstreamTracking;
use git::repository::UpstreamTrackingStatus;
use gpui::Action;
use gpui::Anchor;
use gpui::AnyView;
use gpui::App;
use gpui::ElementId;
use gpui::Entity;
use gpui::FluentBuilder as _;
use gpui::FocusHandle;
use gpui::IntoElement;
use gpui::ParentElement as _;
use gpui::SharedString;
use gpui::Styled as _;
use gpui::Window;
use gpui::px;
use gpui::rems;
use icons::SvgIcon;
use ui::ButtonCommon as _;
use ui::ButtonLike;
use ui::ButtonSize;
use ui::ButtonStyle;
use ui::Clickable as _;
use ui::Color;
use ui::CommonAnimationExt as _;
use ui::ContextMenu;
use ui::Disableable as _;
use ui::ElevationIndex;
use ui::FixedWidth as _;
use ui::Icon;
use ui::IconSize;
use ui::Label;
use ui::LabelCommon as _;
use ui::LabelSize;
use ui::LineHeightStyle;
use ui::PopoverMenu;
use ui::PopoverMenuHandle;
use ui::SelectableButton as _;
use ui::SplitButton;
use ui::TintColor;
use ui::Tooltip;
use ui::h_flex;
use ui::rems_from_px;

/// What the remote button does for a branch, by how it stands against its
/// upstream.
pub(crate) struct PrimaryRemoteAction {
    pub(crate) label: &'static str,
    /// Shown when there are no ahead / behind counts to show instead.
    pub(crate) icon: Option<SvgIcon>,
    pub(crate) ahead: u32,
    pub(crate) behind: u32,
    pub(crate) action: Box<dyn Action>,
    pub(crate) tooltip: &'static str,
    pub(crate) command: &'static str,
}

pub(crate) fn primary_remote_action(branch: &Branch, show_fetch_button: bool) -> Option<PrimaryRemoteAction> {
    let action = |label, icon, ahead, behind, action: Box<dyn Action>, tooltip, command| {
        Some(PrimaryRemoteAction { label, icon, ahead, behind, action, tooltip, command })
    };
    match branch.upstream.as_ref() {
        Some(Upstream { tracking: UpstreamTracking::Tracked(UpstreamTrackingStatus { ahead, behind }), .. }) => {
            match (*ahead, *behind) {
                (0, 0) if show_fetch_button => action(
                    "Fetch",
                    Some(icons::ARROW_CIRCLE),
                    0,
                    0,
                    Box::new(actions::git::Fetch),
                    "Fetch updates from remote",
                    "git fetch",
                ),
                (0, 0) => None,
                (ahead, 0) => action(
                    "Push",
                    None,
                    ahead,
                    0,
                    Box::new(actions::git::Push),
                    "Push committed changes to remote",
                    "git push",
                ),
                (ahead, behind) => action(
                    "Pull",
                    None,
                    ahead,
                    behind,
                    Box::new(actions::git::Pull),
                    "Pull",
                    "git pull --rebase --autostash",
                ),
            }
        }
        Some(Upstream { tracking: UpstreamTracking::Gone, .. }) => action(
            "Republish",
            Some(icons::EXPAND_UP),
            0,
            0,
            Box::new(actions::git::Push),
            "Re-publish branch to remote",
            "git push --set-upstream",
        ),
        None => action(
            "Publish",
            Some(icons::EXPAND_UP),
            0,
            0,
            Box::new(actions::git::Push),
            "Publish branch to remote",
            "git push --set-upstream",
        ),
    }
}

pub(crate) const fn remote_operation_tooltip(operation: RemoteOperationKind) -> &'static str {
    match operation {
        RemoteOperationKind::Fetch => "Fetch in Progress…",
        RemoteOperationKind::Pull => "Pull in Progress…",
        RemoteOperationKind::Push => "Push in Progress…",
        RemoteOperationKind::Rebase => "Rebase in Progress…",
    }
}

pub(crate) fn git_action_tooltip(
    label: impl Into<SharedString>,
    action: &dyn Action,
    command: impl Into<SharedString>,
    focus_handle: Option<FocusHandle>,
    cx: &mut App,
) -> AnyView {
    let label = label.into();
    let command = command.into();

    if let Some(handle) = focus_handle {
        Tooltip::with_meta_in(label, Some(action), command, &handle, cx)
    } else {
        Tooltip::with_meta(label, Some(action), command, cx)
    }
}

/// The remote button's dropdown.
pub(crate) fn remote_action_menu(
    keybinding_target: Option<FocusHandle>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<ContextMenu> {
    ContextMenu::build(window, cx, |context_menu, _, _| {
        context_menu
            .when_some(keybinding_target, ContextMenu::context)
            .action("Fetch", actions::git::Fetch.boxed_clone())
            .action("Pull", actions::git::Pull.boxed_clone())
            .separator()
            .action("Push", actions::git::Push.boxed_clone())
            .action("Push with Tags", actions::git::PushWithTags.boxed_clone())
    })
}

fn render_count(count: u32) -> impl IntoElement {
    h_flex()
        .ml_neg_px()
        .h(rems(0.875))
        .overflow_hidden()
        .px_0p5()
        .child(Label::new(count.to_string()).size(LabelSize::XSmall).line_height_style(LineHeightStyle::UiLabel))
}

pub(crate) fn render_remote_button(
    id: impl Into<SharedString>,
    branch: &Branch,
    keybinding_target: Option<FocusHandle>,
    show_fetch_button: bool,
    in_progress_operation: Option<RemoteOperationKind>,
    menu_handle: PopoverMenuHandle<ContextMenu>,
) -> Option<impl IntoElement> {
    let id = id.into();
    let PrimaryRemoteAction { label, icon, ahead, behind, action, tooltip, command } =
        primary_remote_action(branch, show_fetch_button)?;

    let is_in_progress = in_progress_operation.is_some();
    let menu_open = menu_handle.is_deployed();

    let left = ButtonLike::new_rounded_left(format!("split-button-left-{id}"))
        .layer(ElevationIndex::ModalSurface)
        .size(ButtonSize::Compact)
        .disabled(is_in_progress)
        .when(icon.is_none(), |this| {
            this.child(
                h_flex()
                    .ml_neg_0p5()
                    .when(behind > 0, |this| {
                        this.child(Icon::new(icons::ARROW_DOWN).size(IconSize::XSmall)).child(render_count(behind))
                    })
                    .when(ahead > 0, |this| {
                        this.child(Icon::new(icons::ARROW_UP).size(IconSize::XSmall)).child(render_count(ahead))
                    }),
            )
        })
        .when_some(icon, |this, icon| {
            if is_in_progress {
                this.child(
                    Icon::new(icons::LOAD_CIRCLE)
                        .size(IconSize::XSmall)
                        .color(Color::Disabled)
                        .with_rotate_animation(2),
                )
            } else {
                this.child(Icon::new(icon).size(IconSize::XSmall))
            }
        })
        .child(
            Label::new(label).size(LabelSize::Small).when(is_in_progress, |this| this.color(Color::Disabled)).mr_0p5(),
        )
        .on_click({
            let action = action.boxed_clone();
            move |_, window, cx| window.dispatch_action(action.boxed_clone(), cx)
        })
        .tooltip({
            let keybinding_target = keybinding_target.clone();
            move |_window, cx| match in_progress_operation {
                Some(operation) => Tooltip::simple(remote_operation_tooltip(operation), cx),
                None => git_action_tooltip(tooltip, &*action, command, keybinding_target.clone(), cx),
            }
        });

    let right = PopoverMenu::new(format!("split-button-right-{id}"))
        .trigger(render_split_button_chevron_trigger("split-button-right", menu_open))
        .with_handle(menu_handle)
        .menu(move |window, cx| Some(remote_action_menu(keybinding_target.clone(), window, cx)))
        .anchor(Anchor::TopRight)
        .offset(gpui::Point { x: px(0.), y: px(2.) })
        .into_any_element();

    Some(SplitButton::new(left, right))
}

pub(crate) fn render_split_button_chevron_trigger(id: impl Into<ElementId>, menu_open: bool) -> ButtonLike {
    let chevron_button_size = rems_from_px(20_f32);
    let chevron_icon = if menu_open { icons::CHEVRON_UP } else { icons::CHEVRON_DOWN };

    ButtonLike::new_rounded_right(id)
        .layer(ElevationIndex::ModalSurface)
        .selected_style(ButtonStyle::Tinted(TintColor::Accent))
        .width(chevron_button_size)
        .height(chevron_button_size.into())
        .child(Icon::new(chevron_icon).size(IconSize::XSmall))
}

// We only allow a single remote operation at a time to avoid concurrent
// credential prompts and competing ref/working-tree updates.
#[derive(Clone, Copy)]
pub(crate) enum RemoteOperationKind {
    Fetch,
    Pull,
    Rebase,
    Push,
}

#[cfg(test)]
mod tests {
    use git::repository::Branch;
    use git::repository::Upstream;
    use git::repository::UpstreamTracking;
    use git::repository::UpstreamTrackingStatus;

    use super::primary_remote_action;

    #[test]
    fn primary_remote_action_works() {
        let branch = |tracking: Option<UpstreamTracking>| Branch {
            is_head: true,
            ref_name: "refs/heads/main".into(),
            upstream: tracking.map(|tracking| Upstream { ref_name: "refs/remotes/origin/main".into(), tracking }),
            most_recent_commit: None,
        };
        let tracked = |ahead, behind| branch(Some(UpstreamTracking::Tracked(UpstreamTrackingStatus { ahead, behind })));
        let summary = |branch: &Branch, show_fetch_button| {
            primary_remote_action(branch, show_fetch_button)
                .map(|action| (action.label, action.ahead, action.behind, action.command))
        };

        assert_eq!(summary(&tracked(0, 0), true), Some(("Fetch", 0, 0, "git fetch")));
        assert_eq!(summary(&tracked(0, 0), false), None);
        assert_eq!(summary(&tracked(2, 0), false), Some(("Push", 2, 0, "git push")));
        assert_eq!(summary(&tracked(2, 1), false), Some(("Pull", 2, 1, "git pull --rebase --autostash")));
        assert_eq!(summary(&tracked(0, 1), false), Some(("Pull", 0, 1, "git pull --rebase --autostash")));
        assert_eq!(
            summary(&branch(Some(UpstreamTracking::Gone)), false),
            Some(("Republish", 0, 0, "git push --set-upstream"))
        );
        assert_eq!(summary(&branch(None), false), Some(("Publish", 0, 0, "git push --set-upstream")));
    }
}
