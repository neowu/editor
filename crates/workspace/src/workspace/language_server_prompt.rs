use std::time::Duration;

use actions::workspace::SuppressNotification;
use exception::Exception;
use exception::exception;
use gpui::App;
use gpui::AppContext as _;
use gpui::AsyncWindowContext;
use gpui::ClickEvent;
use gpui::Context;
use gpui::DismissEvent;
use gpui::Entity;
use gpui::EventEmitter;
use gpui::FocusHandle;
use gpui::Focusable;
use gpui::InteractiveElement as _;
use gpui::IntoElement;
use gpui::ParentElement as _;
use gpui::PromptLevel;
use gpui::Render;
use gpui::ScrollHandle;
use gpui::StatefulInteractiveElement as _;
use gpui::Styled as _;
use gpui::Task;
use gpui::Window;
use gpui::div;
use markdown::Markdown;
use markdown::MarkdownElement;
use ui::Button;
use ui::ButtonCommon as _;
use ui::ButtonSize;
use ui::Clickable as _;
use ui::Color;
use ui::CopyButton;
use ui::Icon;
use ui::IconButton;
use ui::IconSize;
use ui::Label;
use ui::StyledExt as _;
use ui::TextSize;
use ui::Tooltip;
use ui::h_flex;
use ui::v_flex;
use ui::vh;

use crate::workspace::Workspace;
use crate::workspace::notifications::Notification;
use crate::workspace::notifications::NotificationId;
use crate::workspace::notifications::SuppressEvent;
use crate::workspace::notifications::markdown_style;

/// Prompts without actions auto-dismiss after this delay.
const DISMISS_TIMEOUT: Duration = Duration::from_secs(5);

impl Workspace {
    /// Shows a language server prompt, unless a visible prompt already says the same thing. The
    /// visible prompt and its dismissal timer are left alone.
    pub(crate) fn show_language_server_prompt(
        &mut self,
        request: &project::LanguageServerPromptRequest,
        cx: &mut Context<Self>,
    ) {
        if self.notifications.iter().any(|(_, view)| {
            view.clone()
                .downcast::<LanguageServerPrompt>()
                .is_ok_and(|prompt| prompt.read(cx).request.as_ref().is_some_and(|visible| request.repeats(visible)))
        }) {
            return;
        }

        self.show_notification(&NotificationId::composite::<LanguageServerPrompt>(request.id), cx, |cx| {
            cx.new(|cx| LanguageServerPrompt::new(request.clone(), cx))
        });
    }
}

struct LanguageServerPrompt {
    focus_handle: FocusHandle,
    request: Option<project::LanguageServerPromptRequest>,
    scroll_handle: ScrollHandle,
    markdown: Entity<Markdown>,
    dismiss_task: Option<Task<()>>,
}

impl Focusable for LanguageServerPrompt {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Notification for LanguageServerPrompt {}

impl LanguageServerPrompt {
    fn new(request: project::LanguageServerPromptRequest, cx: &mut Context<Self>) -> Self {
        let markdown = cx.new(|cx| Markdown::new(request.message.clone().into(), None, None, cx));
        let dismiss_task = request.actions.is_empty().then(|| {
            cx.spawn(async move |prompt, cx| {
                cx.background_executor().timer(DISMISS_TIMEOUT).await;
                prompt.update(cx, LanguageServerPrompt::dismiss_notification).ok();
            })
        });

        Self {
            focus_handle: cx.focus_handle(),
            request: Some(request),
            scroll_handle: ScrollHandle::new(),
            markdown,
            dismiss_task,
        }
    }

    async fn select_option(this: Entity<Self>, ix: usize, cx: &mut AsyncWindowContext) {
        let result = async move {
            let potential_future = this.update(cx, |this, _| this.request.take().map(|request| request.respond(ix)));

            potential_future
                .ok_or_else(|| exception!("Response already sent"))?
                .await
                .ok_or_else(|| exception!("Stream already closed"))?;

            this.update(cx, |this, cx| {
                this.dismiss_notification(cx);
            });

            Ok::<_, Exception>(())
        }
        .await;
        if let Err(error) = result {
            log::error!("{error:#}");
        }
    }

    fn dismiss_notification(&mut self, cx: &mut Context<Self>) {
        self.dismiss_task = None;
        cx.emit(DismissEvent);
    }
}

impl Render for LanguageServerPrompt {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(request) = &self.request else {
            return div().id("language_server_prompt_notification");
        };

        let (icon, color) = match request.level {
            PromptLevel::Info => (icons::INFO, Color::Muted),
            PromptLevel::Warning => (icons::WARNING, Color::Warning),
            PromptLevel::Critical => (icons::X_CIRCLE, Color::Error),
        };

        let suppress = window.modifiers().shift;
        let (close_id, close_icon) = if suppress { ("suppress", icons::MINIMIZE) } else { ("close", icons::CLOSE) };

        div()
            .id("language_server_prompt_notification")
            .group("language_server_prompt_notification")
            .occlude()
            .w_full()
            .max_h(vh(0.8, window))
            .elevation_3()
            .overflow_y_scroll()
            .track_scroll(&self.scroll_handle)
            .on_modifiers_changed(cx.listener(|_, _, _, cx| cx.notify()))
            .child(
                v_flex()
                    .p_3()
                    .overflow_hidden()
                    .child(
                        h_flex()
                            .justify_between()
                            .child(
                                h_flex()
                                    .gap_2()
                                    .child(Icon::new(icon).color(color).size(IconSize::Small))
                                    .child(Label::new(request.lsp_name.clone())),
                            )
                            .child(
                                h_flex()
                                    .gap_1()
                                    .child(
                                        CopyButton::new("copy-description", request.message.clone())
                                            .tooltip_label("Copy Description"),
                                    )
                                    .child(
                                        IconButton::new(close_id, close_icon)
                                            .tooltip(move |_window, cx| {
                                                if suppress {
                                                    Tooltip::with_meta(
                                                        "Suppress",
                                                        Some(&SuppressNotification),
                                                        "Click to close",
                                                        cx,
                                                    )
                                                } else {
                                                    Tooltip::with_meta(
                                                        "Close",
                                                        Some(&actions::menu::Cancel),
                                                        "Suppress with shift-click",
                                                        cx,
                                                    )
                                                }
                                            })
                                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                                if suppress {
                                                    cx.emit(SuppressEvent);
                                                } else {
                                                    this.dismiss_notification(cx);
                                                }
                                            })),
                                    ),
                            ),
                    )
                    .child(
                        MarkdownElement::new(self.markdown.clone(), markdown_style(window))
                            .text_size(TextSize::Small.rems(cx))
                            .hide_code_block_copy_button()
                            .on_url_click(|link, window, cx| {
                                if let Some(workspace) = Workspace::for_window(window, cx) {
                                    workspace.update(cx, |workspace, cx| {
                                        workspace.open_url_or_file(&link, None, window, cx);
                                    });
                                } else {
                                    cx.open_url(&link);
                                }
                            }),
                    )
                    .children(request.actions.iter().enumerate().map(|(ix, action)| {
                        let this_handle = cx.entity();
                        Button::new(ix, action.title.clone()).size(ButtonSize::Large).on_click(move |_, window, cx| {
                            let this_handle = this_handle.clone();
                            window
                                .spawn(cx, async move |cx| {
                                    LanguageServerPrompt::select_option(this_handle, ix, cx).await;
                                })
                                .detach();
                        })
                    })),
            )
    }
}

impl EventEmitter<DismissEvent> for LanguageServerPrompt {}
impl EventEmitter<SuppressEvent> for LanguageServerPrompt {}
