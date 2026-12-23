//! Tells the user what a terminal's program reported (`OSC 7501`) while they look elsewhere:
//! a toast in the active window, a system notification otherwise (`spec/ui-layout.md`).

use std::mem;
use std::time::Duration;
use std::time::Instant;

use gpui::AnyWindowHandle;
use gpui::App;
use gpui::Context;
use gpui::Entity;
use gpui::EntityId;
use gpui::Global;
use gpui::WeakEntity;
use gpui::Window;
use icons::SvgIcon;
use rustc_hash::FxHashMap;
use ui::Color;
use vte::program_status::BlockedKind;
use vte::program_status::ProgramState;
use vte::program_status::ProgramStatus;
use workspace::Toast;
use workspace::WorkspaceMode;
use workspace::item::Item as _;
use workspace::item::ItemAttention;
use workspace::notifications::NotificationId;

use crate::terminal_view::TerminalView;
use crate::terminal_view::terminal_panel::TerminalPanel;

/// Work shorter than this finishes without a notification.
const MIN_BUSY: Duration = Duration::from_secs(2);
const MAX_DETAIL_CHARS: usize = 200;

/// What the user was last told, so a repeated report stays quiet.
#[derive(Clone, PartialEq, Eq, Debug)]
struct Notice {
    state: ProgramState,
    kind: Option<BlockedKind>,
    msg: Option<String>,
}

impl Notice {
    /// `None` for a state that does not call for the user.
    fn of(status: &ProgramStatus) -> Option<Notice> {
        attention(status.state)?;
        Some(Notice { state: status.state, kind: status.kind, msg: status.msg.clone() })
    }
}

#[derive(Default)]
pub(crate) struct ProgramStatusNotifier {
    last_notice: Option<Notice>,
    /// Since when the program has been on the work it still does.
    busy_since: Option<Instant>,
    toast_shown: bool,
    system_notification_shown: bool,
}

/// The terminals behind the system notifications on screen, by notification id.
#[derive(Default)]
struct SystemNotificationTargets(FxHashMap<String, (AnyWindowHandle, WeakEntity<TerminalView>)>);

impl Global for SystemNotificationTargets {}

pub(crate) fn init(cx: &App) {
    cx.on_system_notification_clicked(|id, cx| {
        let Some((window, view)) =
            cx.try_global::<SystemNotificationTargets>().and_then(|targets| targets.0.get(id).cloned())
        else {
            return;
        };
        cx.activate(true);
        window
            .update(cx, |_, window, cx| {
                window.activate_window();
                if let Some(view) = view.upgrade() {
                    reveal_terminal(&view, window, cx);
                }
            })
            .ok();
    });
}

fn notice_id(view: EntityId) -> String {
    format!("terminal-status-{view}")
}

/// Withdraws the system notification of a terminal view that is gone.
pub(crate) fn view_released(view: EntityId, cx: &mut App) {
    let id = notice_id(view);
    if cx.default_global::<SystemNotificationTargets>().0.remove(&id).is_some() {
        cx.dismiss_system_notification(&id);
    }
}

impl TerminalView {
    pub(crate) fn program_status_changed(&mut self, window: &Window, cx: &mut Context<Self>) {
        let status = self.terminal.read(cx).program_status().cloned();
        let now = Instant::now();
        let notifier = &mut self.status_notifier;
        let busy_for = notifier.busy_since.map(|since| now.duration_since(since));
        let is_busy =
            status.as_ref().is_some_and(|status| matches!(status.state, ProgramState::Working | ProgramState::Blocked));
        notifier.busy_since = is_busy.then(|| notifier.busy_since.unwrap_or(now));
        let notice = status.as_ref().and_then(Notice::of);
        let previous = mem::replace(&mut notifier.last_notice, notice.clone());

        let Some((notice, status)) = notice.zip(status) else {
            self.withdraw_program_status_notice(cx);
            return;
        };
        let window_active = window.is_window_active();
        let looking_at = window_active && self.focus_handle.contains_focused(window, cx);
        if looking_at || !should_notify(&notice, previous.as_ref(), busy_for) {
            return;
        }

        let (title, body) = notice_text(&status, &self.tab_content_text(0, cx));
        let id = notice_id(cx.entity_id());
        if window_active {
            let view = cx.weak_entity();
            let mut toast = Toast::new(NotificationId::named(id.into()), format!("{title} · {body}")).on_click(
                "Show Terminal",
                move |window, cx| {
                    if let Some(view) = view.upgrade() {
                        reveal_terminal(&view, window, cx);
                    }
                },
            );
            // What waits for the user stays until they come or the program moves on.
            if notice.state == ProgramState::Done {
                toast = toast.autohide();
            }
            self.status_notifier.toast_shown = true;
            self.workspace.update(cx, |workspace, cx| workspace.show_toast(toast, cx)).ok();
        } else {
            self.status_notifier.system_notification_shown = true;
            let target = (window.window_handle(), cx.weak_entity());
            cx.default_global::<SystemNotificationTargets>().0.insert(id.clone(), target);
            cx.show_system_notification(&id, &title, &body);
        }
    }

    fn withdraw_program_status_notice(&mut self, cx: &mut Context<Self>) {
        let id = notice_id(cx.entity_id());
        if mem::take(&mut self.status_notifier.system_notification_shown) {
            cx.default_global::<SystemNotificationTargets>().0.remove(&id);
            cx.dismiss_system_notification(&id);
        }
        if mem::take(&mut self.status_notifier.toast_shown) {
            let id = NotificationId::named(id.into());
            self.workspace.update(cx, |workspace, cx| workspace.dismiss_toast(&id, cx)).ok();
        }
    }
}

/// Shows `view`'s tab and focuses it, in terminal mode or in the terminal panel.
fn reveal_terminal(view: &Entity<TerminalView>, window: &mut Window, cx: &mut App) {
    let Some(workspace) = view.read(cx).workspace.upgrade() else {
        return;
    };
    workspace.update(cx, |workspace, cx| {
        let Some(pane) = workspace.pane_for(view) else {
            return;
        };
        if workspace.terminal_panes().contains(&&pane) {
            workspace.set_mode(WorkspaceMode::Terminal, window, cx);
        } else {
            workspace.set_mode(WorkspaceMode::Editor, window, cx);
            workspace.focus_panel::<TerminalPanel>(window, cx);
        }
        if let Some(index) = pane.read(cx).index_for_item(view) {
            pane.update(cx, |pane, cx| pane.activate_item(index, true, true, window, cx));
        }
    });
}

/// A repeated report stays quiet, and so does work that finished right after it started.
fn should_notify(notice: &Notice, previous: Option<&Notice>, busy_for: Option<Duration>) -> bool {
    let finished_at_once = notice.state == ProgramState::Done && busy_for.is_some_and(|busy_for| busy_for < MIN_BUSY);
    previous != Some(notice) && !finished_at_once
}

pub(crate) const fn attention(state: ProgramState) -> Option<ItemAttention> {
    match state {
        ProgramState::Idle | ProgramState::Working => None,
        ProgramState::Done => Some(ItemAttention::Finished),
        ProgramState::Blocked | ProgramState::Error => Some(ItemAttention::NeedsUser),
    }
}

/// The tab icon of a terminal whose program calls for the user.
pub(crate) const fn tab_icon(state: ProgramState) -> Option<(SvgIcon, Color)> {
    match state {
        ProgramState::Idle | ProgramState::Working => None,
        ProgramState::Done => Some((icons::CHECK, Color::Success)),
        ProgramState::Blocked => Some((icons::WARNING, Color::Warning)),
        ProgramState::Error => Some((icons::X_CIRCLE, Color::Error)),
    }
}

/// One line for the tab's tooltip.
pub(crate) fn tooltip_line(status: &ProgramStatus) -> String {
    let mut line = match status.state {
        ProgramState::Idle => "Idle",
        ProgramState::Working => "Working",
        ProgramState::Done => "Done",
        ProgramState::Blocked => "Blocked",
        ProgramState::Error => "Failed",
    }
    .to_owned();
    if let Some(progress) = status.progress {
        line.push(' ');
        line.push_str(&progress.to_string());
        line.push('%');
    }
    if let Some(detail) = detail(status) {
        line.push_str(": ");
        line.push_str(&detail);
    }
    line
}

/// The title and body of a notification, which always names the terminal it came from.
fn notice_text(status: &ProgramStatus, terminal_title: &str) -> (String, String) {
    let what = match (status.state, status.kind) {
        (ProgramState::Idle, _) => "is idle",
        (ProgramState::Working, _) => "is working",
        (ProgramState::Done, _) => "finished",
        (ProgramState::Error, _) => "failed",
        (ProgramState::Blocked, Some(BlockedKind::Permission)) => "needs your approval",
        (ProgramState::Blocked, Some(BlockedKind::Question)) => "has a question",
        (ProgramState::Blocked, Some(BlockedKind::Auth)) => "needs you to sign in",
        (ProgramState::Blocked, None) => "is waiting for you",
    };
    let title = format!("{} {what}", status.app.as_deref().unwrap_or("Terminal"));
    let terminal_title = disarm(terminal_title);
    let body = match detail(status) {
        Some(detail) => format!("{detail} · {terminal_title}"),
        None => terminal_title,
    };
    (title, body)
}

/// The record's own label and message, shortened.
fn detail(status: &ProgramStatus) -> Option<String> {
    let detail = match (&status.title, &status.msg) {
        (Some(title), Some(msg)) => format!("{title}: {msg}"),
        (Some(text), None) | (None, Some(text)) => text.clone(),
        (None, None) => return None,
    };
    let detail = disarm(&detail);
    if detail.chars().count() <= MAX_DETAIL_CHARS {
        return Some(detail);
    }
    let mut shortened = detail.chars().take(MAX_DETAIL_CHARS).collect::<String>();
    shortened.push('…');
    Some(shortened)
}

/// Drops direction overrides and invisible formatting: this text shows outside the grid.
fn disarm(text: &str) -> String {
    text.chars()
        .filter(|character| {
            !matches!(character, '\u{061C}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{FEFF}')
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(state: ProgramState) -> ProgramStatus {
        ProgramStatus { state, kind: None, progress: None, app: None, title: None, msg: None }
    }

    fn notice(state: ProgramState, msg: Option<&str>) -> Notice {
        Notice { state, kind: None, msg: msg.map(str::to_owned) }
    }

    #[test]
    fn notice_of_only_covers_states_that_call_for_the_user() {
        assert_eq!(Notice::of(&status(ProgramState::Idle)), None);
        assert_eq!(Notice::of(&status(ProgramState::Working)), None);
        assert_eq!(Notice::of(&status(ProgramState::Done)), Some(notice(ProgramState::Done, None)));
        assert_eq!(Notice::of(&status(ProgramState::Error)), Some(notice(ProgramState::Error, None)));

        let mut blocked = status(ProgramState::Blocked);
        blocked.kind = Some(BlockedKind::Auth);
        blocked.msg = Some("Password".to_owned());
        blocked.progress = Some(3);
        assert_eq!(
            Notice::of(&blocked),
            Some(Notice {
                state: ProgramState::Blocked,
                kind: Some(BlockedKind::Auth),
                msg: Some("Password".to_owned())
            })
        );
    }

    #[test]
    fn should_notify_skips_repeats_and_work_that_finished_at_once() {
        let done = notice(ProgramState::Done, None);
        let blocked = notice(ProgramState::Blocked, None);
        let long = Some(MIN_BUSY);
        let short = Some(MIN_BUSY / 2);

        assert!(should_notify(&done, None, None));
        assert!(should_notify(&done, None, long));
        assert!(!should_notify(&done, None, short));
        assert!(!should_notify(&done, Some(&done), long));
        assert!(should_notify(&done, Some(&notice(ProgramState::Done, Some("again"))), None));
        assert!(should_notify(&done, Some(&blocked), long));
        assert!(should_notify(&blocked, None, short));
        assert!(should_notify(&notice(ProgramState::Error, None), None, short));
        assert!(!should_notify(&blocked, Some(&blocked), long));
    }

    #[test]
    fn attention_and_tab_icon_follow_the_state() {
        assert_eq!(attention(ProgramState::Idle), None);
        assert_eq!(attention(ProgramState::Working), None);
        assert_eq!(attention(ProgramState::Done), Some(ItemAttention::Finished));
        assert_eq!(attention(ProgramState::Blocked), Some(ItemAttention::NeedsUser));
        assert_eq!(attention(ProgramState::Error), Some(ItemAttention::NeedsUser));

        assert!(tab_icon(ProgramState::Idle).is_none());
        assert!(tab_icon(ProgramState::Working).is_none());
        assert_eq!(tab_icon(ProgramState::Done).map(|(_, color)| color), Some(Color::Success));
        assert_eq!(tab_icon(ProgramState::Blocked).map(|(_, color)| color), Some(Color::Warning));
        assert_eq!(tab_icon(ProgramState::Error).map(|(_, color)| color), Some(Color::Error));
    }

    #[test]
    fn notice_text_names_the_program_and_the_terminal() {
        assert_eq!(
            notice_text(&status(ProgramState::Done), "~/projects"),
            ("Terminal finished".to_owned(), "~/projects".to_owned())
        );

        let mut blocked = status(ProgramState::Blocked);
        blocked.app = Some("codex".to_owned());
        blocked.msg = Some("Run tests?".to_owned());
        assert_eq!(
            notice_text(&blocked, "zsh"),
            ("codex is waiting for you".to_owned(), "Run tests? · zsh".to_owned())
        );
        for (kind, title) in [
            (BlockedKind::Permission, "codex needs your approval"),
            (BlockedKind::Question, "codex has a question"),
            (BlockedKind::Auth, "codex needs you to sign in"),
        ] {
            blocked.kind = Some(kind);
            assert_eq!(notice_text(&blocked, "zsh").0, title);
        }

        let mut failed = status(ProgramState::Error);
        failed.title = Some("EU West".to_owned());
        failed.msg = Some("timeout".to_owned());
        assert_eq!(
            notice_text(&failed, "a\u{202E}b"),
            ("Terminal failed".to_owned(), "EU West: timeout · ab".to_owned())
        );
    }

    #[test]
    fn detail_joins_shortens_and_disarms() {
        assert_eq!(detail(&status(ProgramState::Done)), None);

        let mut done = status(ProgramState::Done);
        done.title = Some("Build".to_owned());
        assert_eq!(detail(&done).as_deref(), Some("Build"));
        done.msg = Some("o\u{200B}k\u{2066}".to_owned());
        assert_eq!(detail(&done).as_deref(), Some("Build: ok"));

        done.title = None;
        done.msg = Some("é".repeat(MAX_DETAIL_CHARS));
        assert_eq!(detail(&done), Some("é".repeat(MAX_DETAIL_CHARS)));
        done.msg = Some("é".repeat(MAX_DETAIL_CHARS + 1));
        assert_eq!(detail(&done), Some(format!("{}…", "é".repeat(MAX_DETAIL_CHARS))));
    }

    #[test]
    fn tooltip_line_shows_state_progress_and_detail() {
        assert_eq!(tooltip_line(&status(ProgramState::Idle)), "Idle");
        assert_eq!(tooltip_line(&status(ProgramState::Done)), "Done");
        assert_eq!(tooltip_line(&status(ProgramState::Blocked)), "Blocked");

        let mut working = status(ProgramState::Working);
        working.progress = Some(40);
        assert_eq!(tooltip_line(&working), "Working 40%");
        working.msg = Some("Pushing image".to_owned());
        assert_eq!(tooltip_line(&working), "Working 40%: Pushing image");

        let mut failed = status(ProgramState::Error);
        failed.msg = Some("rsync failed".to_owned());
        assert_eq!(tooltip_line(&failed), "Failed: rsync failed");
    }

    #[test]
    fn disarm_keeps_visible_text() {
        assert_eq!(disarm("a\u{061C}\u{200E}\u{202A}\u{2069}\u{FEFF}b 完成 é"), "ab 完成 é");
    }

    #[test]
    fn notice_id_is_per_view() {
        let id = EntityId::from(7);
        assert_eq!(notice_id(id), format!("terminal-status-{}", id.as_u64()));
        assert_ne!(notice_id(id), notice_id(EntityId::from(8)));
    }
}
