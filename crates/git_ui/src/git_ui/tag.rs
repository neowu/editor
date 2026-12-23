use actions::menu::Cancel;
use actions::menu::Confirm;
use editor::Editor;
use exception::Exception;
use git::Oid;
use gpui::App;
use gpui::AppContext as _;
use gpui::Context;
use gpui::DismissEvent;
use gpui::Entity;
use gpui::EventEmitter;
use gpui::FocusHandle;
use gpui::Focusable;
use gpui::SharedString;
use gpui::WeakEntity;
use gpui::Window;
use notifications::status_toast::StatusToast;
use project::git_store::Repository;
use workspace::ModalView;
use workspace::Workspace;
use workspace::notifications::DetachAndPromptErr as _;

pub(crate) struct CreateTagModal {
    commit: Oid,
    at_head: bool,
    pub(crate) editor: Entity<Editor>,
    repo: Entity<Repository>,
    workspace: WeakEntity<Workspace>,
}

impl CreateTagModal {
    fn new(
        commit: Oid,
        at_head: bool,
        repo: Entity<Repository>,
        workspace: WeakEntity<Workspace>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let editor = cx.new(|cx| {
            let mut editor = Editor::single_line(window, cx);
            editor.set_placeholder_text("Tag name", cx);
            editor
        });
        Self { commit, at_head, editor, repo, workspace }
    }

    pub(crate) fn tag_target_commit_label(&self) -> String {
        let short_sha = self.commit.display_short();

        if self.at_head {
            return format!("{short_sha} (HEAD)");
        }

        short_sha
    }

    pub(crate) fn cancel(&mut self, _: &Cancel, _window: &mut Window, cx: &mut Context<Self>) {
        cx.emit(DismissEvent);
    }

    pub(crate) fn confirm(&mut self, _: &Confirm, window: &mut Window, cx: &mut Context<Self>) {
        let tag_name = self.editor.read(cx).text(cx).trim().to_owned();
        if tag_name.is_empty() {
            return;
        }

        let repo = self.repo.clone();
        let commit = self.commit.to_string();
        let workspace = self.workspace.clone();
        let success_message = format!("Created tag \"{tag_name}\" at {}", self.tag_target_commit_label());
        cx.spawn(async move |_, cx| {
            repo.update(cx, |repo, _| repo.create_tag(&tag_name, commit)).await??;

            if let Err(error) = workspace.update(cx, |workspace, cx| {
                let toast = StatusToast::new(success_message, cx, |this, _| this);
                workspace.toggle_status_toast(toast, cx);
            }) {
                log::error!("{error:#}");
            }
            Ok(())
        })
        .detach_and_prompt_err("Failed to create tag", window, cx, |error| Some(error.to_string()));
        cx.emit(DismissEvent);
    }
}

impl EventEmitter<DismissEvent> for CreateTagModal {}

impl ModalView for CreateTagModal {}

impl Focusable for CreateTagModal {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.editor.focus_handle(cx)
    }
}

pub(crate) fn create_tag_at_head(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
    let Some(repo) = workspace.project().read(cx).active_repository(cx) else {
        return;
    };
    let Some(commit) = repo.read(cx).head_commit.as_ref().and_then(|commit| Oid::try_from(commit.sha.as_ref()).ok())
    else {
        return;
    };
    create_tag_at_commit(commit, true, repo, workspace, window, cx);
}

pub(crate) fn create_tag_at_commit(
    commit: Oid,
    at_head: bool,
    repo: Entity<Repository>,
    workspace: &mut Workspace,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let workspace_handle = cx.weak_entity();
    workspace.toggle_modal(window, cx, |window, cx| {
        CreateTagModal::new(commit, at_head, repo, workspace_handle, window, cx)
    });
}

/// Deletes a local tag, e.g. to create it again on another commit. The toast
/// names the commit it was on, should it be wanted back.
pub(crate) fn delete_tag(
    tag_name: SharedString,
    repo: Entity<Repository>,
    workspace: WeakEntity<Workspace>,
    window: &Window,
    cx: &App,
) {
    window
        .spawn(cx, async move |cx| {
            repo.update(cx, |repo, _| repo.delete_tag(tag_name.to_string())).await??;

            if let Err(error) = workspace.update(cx, |workspace, cx| {
                let toast = StatusToast::new(format!("Deleted tag \"{tag_name}\""), cx, |this, _| this);
                workspace.toggle_status_toast(toast, cx);
            }) {
                log::error!("{error:#}");
            }
            Ok::<_, Exception>(())
        })
        .detach_and_prompt_err("Failed to delete tag", window, cx, |error| Some(error.to_string()));
}
