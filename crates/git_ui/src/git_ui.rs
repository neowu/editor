use std::time::Duration;

use actions::editor::DiffClipboardWithSelectionData;
use actions::git::Worktree;
use actions::menu::Cancel;
use actions::menu::Confirm;
use editor::Editor;
use exception::Exception;
use exception::exception;
use git::RepoPath;
use git::repository::CommitDetails;
use git::repository::LogSource;
use git::repository::RebaseAction;
use git_ui_core::worktree_picker::WorktreePicker;
use git_ui_core::worktree_service;
use gpui::App;
use gpui::AppContext as _;
use gpui::ClipboardItem;
use gpui::Context;
use gpui::DismissEvent;
use gpui::Entity;
use gpui::EventEmitter;
use gpui::FluentBuilder as _;
use gpui::FocusHandle;
use gpui::Focusable;
use gpui::InteractiveElement as _;
use gpui::IntoElement;
use gpui::ParentElement as _;
use gpui::Render;
use gpui::SharedString;
use gpui::Styled as _;
use gpui::Task;
use gpui::WeakEntity;
use gpui::Window;
use gpui::div;
use gpui::rems;
use project::git_store::Repository;
use project::git_store::RepositoryId;
use project_diff::ProjectDiff;
use tag::CreateTagModal;
use tag::create_tag_at_head;
use time::OffsetDateTime;
use ui::Color;
use ui::Headline;
use ui::HeadlineSize;
use ui::Icon;
use ui::IconSize;
use ui::Label;
use ui::LabelCommon as _;
use ui::LabelSize;
use ui::StyledExt as _;
use ui::h_flex;
use ui::v_flex;
use workspace::Item as _;
use workspace::ModalView;
use workspace::OpenMode;
use workspace::Toast;
use workspace::Workspace;
use workspace::WorkspaceActions;
use workspace::notifications::DetachAndPromptErr as _;
use workspace::notifications::NotificationId;
use workspace::notifications::NotifyTaskExt as _;

use crate::git_ui::commit_details_panel::CommitRange;
use crate::git_ui::commit_view::CommitView;
use crate::git_ui::file_list::GitStatusEntry;
use crate::git_ui::git_panel::GitPanel;
use crate::git_ui::solo_diff_view::SoloDiffView;
use crate::git_ui::text_diff_view::TextDiffView;

mod blame_ui;
pub mod branch_diff;
mod branch_picker;
mod commit_context_menu;
mod commit_details_panel;
mod commit_tooltip;
pub mod commit_view;
mod conflict_view;
mod diff_multibuffer;
mod file_list;
mod git_graph;
pub mod git_panel;
mod git_panel_view_options;
mod git_picker;
pub mod multi_diff_view;
pub mod project_diff;
mod remote_button;
mod remote_output;
mod revision_semantics;
pub mod solo_diff_view;
mod stash_picker;
mod status_icon;
mod tag;
mod text_diff_view;

pub fn init(workspace_actions: &mut WorkspaceActions, cx: &mut App) {
    editor::set_blame_renderer(blame_ui::GitBlameRenderer, cx);
    commit_view::init(workspace_actions);
    git_graph::init(workspace_actions, cx);

    git_ui_core::set_branch_picker_builder(
        |workspace, repository, window, cx| {
            let picker =
                git_picker::popover(workspace, repository, git_picker::GitPickerTab::Branches, rems(34.), window, cx);
            cx.new(|cx| git_ui_core::GitPickerPopover::new(picker, cx))
        },
        cx,
    );

    git_ui_core::set_file_history_opener(
        |workspace, project_path, window, cx| {
            let Some((repo_id, log_source)) =
                git_graph::resolve_file_history_target_from_project_path(workspace, project_path, cx)
            else {
                return;
            };
            let git_store = workspace.project().read(cx).git_store().clone();
            git_graph::open_or_reuse_graph(workspace, repo_id, git_store, log_source, None, window, cx);
        },
        cx,
    );

    cx.observe_new(|editor: &mut Editor, _, cx| {
        conflict_view::register_editor(editor, editor.buffer().clone(), cx);
    })
    .detach();

    ProjectDiff::register(workspace_actions, cx);
    branch_diff::BranchDiff::register(workspace_actions, cx);
    git_panel::register(workspace_actions);
    git_picker::register(workspace_actions);

    workspace_actions.register_action(|workspace, action: &actions::git::CreateWorktree, window, cx| {
        worktree_service::handle_create_worktree(workspace, action, window, None, cx);
    });
    workspace_actions.register_action(|workspace, action: &actions::git::SwitchWorktree, window, cx| {
        worktree_service::handle_switch_worktree(workspace, action, window, None, cx);
    });

    workspace_actions.register_action(|workspace, _: &Worktree, window, cx| {
        let focused_dock = workspace.focused_dock_position(window, cx);
        let project = workspace.project().clone();
        let workspace_handle = workspace.weak_handle();
        workspace.toggle_modal(window, cx, |window, cx| {
            WorktreePicker::new_modal(project, workspace_handle, focused_dock, window, cx)
        });
    });

    workspace_actions.register_action(|workspace, action: &actions::git::OpenWorktreeInNewWindow, window, cx| {
        let path = action.path.clone();
        let task = workspace.open_workspace_for_paths(OpenMode::NewWindow, vec![path], window, cx);
        cx.spawn(async move |_, _| {
            if let Err(error) = task.await {
                log::error!("{error:#}");
            }
        })
        .detach();
    });

    workspace_actions.register_action(|workspace, _: &actions::git::Fetch, window, cx| {
        let Some(panel) = workspace.panel::<GitPanel>(cx) else {
            return;
        };
        panel.update(cx, |panel, cx| {
            panel.fetch(window, cx);
        });
    });
    workspace_actions.register_action(|workspace, _: &actions::git::Push, window, cx| {
        let Some(panel) = workspace.panel::<GitPanel>(cx) else {
            return;
        };
        panel.update(cx, |panel, cx| {
            panel.push(false, window, cx);
        });
    });
    workspace_actions.register_action(|workspace, _: &actions::git::PushWithTags, window, cx| {
        let Some(panel) = workspace.panel::<GitPanel>(cx) else {
            return;
        };
        panel.update(cx, |panel, cx| {
            panel.push(true, window, cx);
        });
    });
    workspace_actions.register_action(|workspace, _: &actions::git::Pull, window, cx| {
        let Some(panel) = workspace.panel::<GitPanel>(cx) else {
            return;
        };
        panel.update(cx, |panel, cx| {
            panel.pull(window, cx);
        });
    });

    workspace_actions.register_action(|workspace, _: &actions::git::RebaseContinue, window, cx| {
        let Some(panel) = workspace.panel::<GitPanel>(cx) else {
            return;
        };
        panel.update(cx, |panel, cx| panel.rebase(RebaseAction::Continue, window, cx));
    });
    workspace_actions.register_action(|workspace, _: &actions::git::RebaseAbort, window, cx| {
        let Some(panel) = workspace.panel::<GitPanel>(cx) else {
            return;
        };
        panel.update(cx, |panel, cx| panel.rebase(RebaseAction::Abort, window, cx));
    });

    workspace_actions.register_action(|workspace, action: &actions::git::StashAll, window, cx| {
        let Some(panel) = workspace.panel::<GitPanel>(cx) else {
            return;
        };
        panel.update(cx, |panel, cx| {
            panel.stash_all(action, window, cx);
        });
    });
    workspace_actions.register_action(|workspace, action: &actions::git::StashTracked, window, cx| {
        let Some(panel) = workspace.panel::<GitPanel>(cx) else {
            return;
        };
        panel.update(cx, |panel, cx| {
            panel.stash_tracked(action, window, cx);
        });
    });
    workspace_actions.register_action(|workspace, action: &actions::git::StashPop, window, cx| {
        let Some(panel) = workspace.panel::<GitPanel>(cx) else {
            return;
        };
        panel.update(cx, |panel, cx| {
            panel.stash_pop(action, window, cx);
        });
    });
    workspace_actions.register_action(|workspace, action: &actions::git::StashApply, window, cx| {
        let Some(panel) = workspace.panel::<GitPanel>(cx) else {
            return;
        };
        panel.update(cx, |panel, cx| {
            panel.stash_apply(action, window, cx);
        });
    });
    workspace_actions.register_action(|workspace, action: &actions::git::StageAll, window, cx| {
        let Some(panel) = workspace.panel::<GitPanel>(cx) else {
            return;
        };
        panel.update(cx, |panel, cx| {
            panel.stage_all(action, window, cx);
        });
    });
    workspace_actions.register_action(|workspace, action: &actions::git::UnstageAll, window, cx| {
        let Some(panel) = workspace.panel::<GitPanel>(cx) else {
            return;
        };
        panel.update(cx, |panel, cx| {
            panel.unstage_all(action, window, cx);
        });
    });
    workspace_actions.register_action(|workspace, _: &actions::git::Uncommit, window, cx| {
        let Some(panel) = workspace.panel::<GitPanel>(cx) else {
            return;
        };
        panel.update(cx, |panel, cx| {
            panel.uncommit(window, cx);
        });
    });
    workspace_actions.register_action(|workspace, _: &actions::git::OpenModifiedFiles, window, cx| {
        open_modified_files(workspace, window, cx);
    });
    // Whether the active file has changes is resolved by the handler, not per frame.
    workspace_actions.register_action_if(
        git_graph::has_active_repository,
        |workspace, _: &actions::git::OpenFileDiff, window, cx| {
            if let Some((entry, repository)) = file_diff_entry(workspace, cx) {
                open_file_diff(entry, repository, workspace.weak_handle(), window, cx);
            } else {
                cx.propagate();
            }
        },
    );
    workspace_actions.register_action(|workspace, _: &actions::git::RenameBranch, window, cx| {
        rename_current_branch(workspace, window, cx);
    });
    workspace_actions.register_action(|workspace, _: &actions::git::CreateTagAtHead, window, cx| {
        create_tag_at_head(workspace, window, cx);
    });
    workspace_actions.register_action(|workspace, _: &actions::git::CopyBranchName, _, cx| {
        copy_branch_name(workspace, cx);
    });
    workspace_actions.register_action(show_ref_picker);
    workspace_actions.register_action(|workspace, action: &DiffClipboardWithSelectionData, window, cx| {
        if let Some(task) = TextDiffView::open(action, workspace, window, cx) {
            task.detach();
        }
    });
}

fn open_file_diff(
    entry: GitStatusEntry,
    repository: Entity<Repository>,
    workspace: WeakEntity<Workspace>,
    window: &Window,
    cx: &mut App,
) {
    window.defer(cx, move |window, cx| {
        SoloDiffView::open_or_focus(entry, repository, workspace.clone(), window, cx)
            .detach_and_notify_err(workspace, window, cx);
    });
}

/// Shows `entry` in the project diff, or focuses the diff when it is already there.
/// Returns whether the diff took the focus.
fn show_in_project_diff(
    workspace: &Entity<Workspace>,
    repository: &Entity<Repository>,
    entry: &GitStatusEntry,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    if let Some(project_diff) = workspace.read(cx).active_item_as::<ProjectDiff>(cx)
        && let Some(project_path) = project_diff.read(cx).active_project_path(cx)
        && Some(&entry.repo_path) == repository.read(cx).project_path_to_repo_path(&project_path, cx).as_ref()
    {
        project_diff.focus_handle(cx).focus(window, cx);
        project_diff.update(cx, |project_diff, cx| project_diff.autoscroll(cx));
        return true;
    }
    workspace.update(cx, |workspace, cx| ProjectDiff::deploy_at(workspace, Some(entry.clone()), window, cx));
    false
}

/// Does nothing when no project diff is open.
fn move_project_diff_to_entry(
    workspace: &Entity<Workspace>,
    entry: &GitStatusEntry,
    window: &mut Window,
    cx: &mut App,
) {
    if let Some(project_diff) = workspace.read(cx).item_of_type::<ProjectDiff>(cx) {
        project_diff.update(cx, |project_diff, cx| project_diff.move_to_entry(entry, window, cx));
    }
}

fn open_file_history(
    workspace: &mut Workspace,
    repository_id: RepositoryId,
    repo_path: RepoPath,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let git_store = workspace.project().read(cx).git_store().clone();
    git_graph::open_or_reuse_graph(workspace, repository_id, git_store, LogSource::Path(repo_path), None, window, cx);
}

/// Opens the diff of commit `sha`, or of `range` ending at it, scrolled to `repo_path`.
fn open_in_commit_diff(
    sha: String,
    range: Option<CommitRange>,
    repository: &Entity<Repository>,
    workspace: WeakEntity<Workspace>,
    repo_path: RepoPath,
    window: &Window,
    cx: &App,
) {
    let repository = repository.downgrade();
    if let Some(range) = range {
        CommitView::open_range(sha, range, repository, workspace, Some((repo_path, false)), None, window, cx);
    } else {
        CommitView::open_at_file(sha, repository, workspace, repo_path, false, None, window, cx);
    }
}

fn file_diff_entry(workspace: &Workspace, cx: &App) -> Option<(GitStatusEntry, Entity<Repository>)> {
    let project_path = workspace.active_item(cx)?.project_path(cx)?;

    workspace.project().read(cx).repositories(cx).values().find_map(|repository| {
        let repo_path = repository.read(cx).project_path_to_repo_path(&project_path, cx)?;
        let status_entry = repository.read(cx).status_for_path(&repo_path)?;
        Some((
            GitStatusEntry {
                repo_path,
                status: status_entry.status,
                staging: status_entry.status.staging(),
                diff_stat: status_entry.diff_stat,
            },
            repository.clone(),
        ))
    })
}

fn open_modified_files(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
    let Some(panel) = workspace.panel::<GitPanel>(cx) else {
        return;
    };
    let modified_paths: Vec<_> = panel.update(cx, |panel, cx| {
        let Some(repo) = panel.active_repository.as_ref() else {
            return Vec::new();
        };
        let repo = repo.read(cx);
        repo.cached_status()
            .filter_map(|entry| {
                if entry.status.is_modified() { repo.repo_path_to_project_path(&entry.repo_path, cx) } else { None }
            })
            .collect()
    });
    for path in modified_paths {
        workspace.open_path(path, None, true, window, cx).detach();
    }
}

struct RenameBranchModal {
    current_branch: SharedString,
    editor: Entity<Editor>,
    repo: Entity<Repository>,
}

impl RenameBranchModal {
    fn new(current_branch: String, repo: Entity<Repository>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let editor = cx.new(|cx| {
            let mut editor = Editor::single_line(window, cx);
            editor.set_text(current_branch.clone(), window, cx);
            editor
        });
        Self { current_branch: current_branch.into(), editor, repo }
    }

    fn cancel(&mut self, _: &Cancel, _window: &mut Window, cx: &mut Context<Self>) {
        cx.emit(DismissEvent);
    }

    fn confirm(&mut self, _: &Confirm, window: &mut Window, cx: &mut Context<Self>) {
        let new_name = branch_picker::normalize_branch_name(&self.editor.read(cx).text(cx));
        if new_name.is_empty() || new_name == self.current_branch.as_ref() {
            cx.emit(DismissEvent);
            return;
        }

        let repo = self.repo.clone();
        let current_branch = self.current_branch.to_string();
        cx.spawn(async move |_, cx| {
            match repo.update(cx, |repo, _| repo.rename_branch(current_branch, new_name.clone())).await {
                Ok(Ok(())) => Ok(()),
                Ok(Err(error)) => Err(error),
                Err(_) => Err(exception!("Operation was canceled")),
            }
        })
        .detach_and_prompt_err("Failed to rename branch", window, cx, |_| None);
        cx.emit(DismissEvent);
    }
}

impl EventEmitter<DismissEvent> for RenameBranchModal {}
impl ModalView for RenameBranchModal {}
impl Focusable for RenameBranchModal {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.editor.focus_handle(cx)
    }
}

static RENAME_BRANCH_MODAL_ACTIONS: std::sync::LazyLock<gpui::ActionTable<RenameBranchModal>> =
    std::sync::LazyLock::new(|| {
        let mut t = gpui::ActionTable::<RenameBranchModal>::default();
        t.add(RenameBranchModal::cancel);
        t.add(RenameBranchModal::confirm);
        t
    });

impl Render for RenameBranchModal {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .key_context("RenameBranchModal")
            .action_table(&cx.entity(), &RENAME_BRANCH_MODAL_ACTIONS)
            .elevation_2()
            .w(rems(34.))
            .child(
                h_flex()
                    .px_3()
                    .pt_2()
                    .pb_1()
                    .w_full()
                    .gap_1p5()
                    .child(Icon::new(icons::GIT_BRANCH).size(IconSize::XSmall))
                    .child(
                        Headline::new(format!("Rename Branch ({})", self.current_branch)).size(HeadlineSize::XSmall),
                    ),
            )
            .child(div().px_3().pb_3().w_full().child(self.editor.clone()))
    }
}

static CREATE_TAG_MODAL_ACTIONS: std::sync::LazyLock<gpui::ActionTable<CreateTagModal>> =
    std::sync::LazyLock::new(|| {
        let mut t = gpui::ActionTable::<CreateTagModal>::default();
        t.add(CreateTagModal::cancel);
        t.add(CreateTagModal::confirm);
        t
    });

impl Render for CreateTagModal {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = format!("Create Tag at {}", self.tag_target_commit_label());
        v_flex()
            .key_context("CreateTagModal")
            .action_table(&cx.entity(), &CREATE_TAG_MODAL_ACTIONS)
            .elevation_2()
            .w(rems(34.))
            .child(
                h_flex()
                    .px_3()
                    .pt_2()
                    .pb_1()
                    .w_full()
                    .gap_1p5()
                    .child(Icon::new(icons::GIT_COMMIT).size(IconSize::XSmall))
                    .child(Headline::new(title).size(HeadlineSize::XSmall)),
            )
            .child(div().px_3().pb_3().w_full().child(self.editor.clone()))
    }
}

fn rename_current_branch(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
    let Some(panel) = workspace.panel::<GitPanel>(cx) else {
        return;
    };
    let current_branch: Option<String> = panel.update(cx, |panel, cx| {
        let repo = panel.active_repository.as_ref()?;
        let repo = repo.read(cx);
        repo.branch.as_ref().map(|branch| branch.name().to_owned())
    });

    let Some(current_branch_name) = current_branch else {
        return;
    };

    let repo = panel.read(cx).active_repository.clone();
    let Some(repo) = repo else {
        return;
    };

    workspace.toggle_modal(window, cx, |window, cx| RenameBranchModal::new(current_branch_name, repo, window, cx));
}

fn copy_branch_name(workspace: &Workspace, cx: &mut Context<Workspace>) {
    let Some(panel) = workspace.panel::<GitPanel>(cx) else {
        return;
    };
    let branch_name = panel.update(cx, |panel, cx| {
        let repo = panel.active_repository.as_ref()?;
        let repo = repo.read(cx);
        repo.branch.as_ref().map(|branch| branch.name().to_owned())
    });
    if let Some(name) = branch_name {
        cx.write_to_clipboard(ClipboardItem::new_string(name));
    }
}

struct RefPickerModal {
    editor: Entity<Editor>,
    repo: Entity<Repository>,
    workspace: WeakEntity<Workspace>,
    commit_details: Option<CommitDetails>,
    lookup_task: Option<Task<()>>,
}

impl RefPickerModal {
    fn new(
        repo: Entity<Repository>,
        workspace: WeakEntity<Workspace>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let editor = cx.new(|cx| {
            let mut editor = Editor::single_line(window, cx);
            editor.set_placeholder_text("Enter git ref...", cx);
            editor
        });

        cx.subscribe_in(&editor, window, |this, _editor, event: &editor::EditorEvent, window, cx| {
            if matches!(event, editor::EditorEvent::BufferEdited(_)) {
                this.lookup_commit_details(window, cx);
            }
        })
        .detach();

        Self { editor, repo, workspace, commit_details: None, lookup_task: None }
    }

    fn lookup_commit_details(&mut self, window: &Window, cx: &mut Context<Self>) {
        let git_ref = self.editor.read(cx).text(cx);
        let git_ref = git_ref.trim().to_owned();

        if git_ref.is_empty() {
            self.commit_details = None;
            cx.notify();
            return;
        }

        let repo = self.repo.clone();
        self.lookup_task = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(300)).await;

            let show_result = repo.update(cx, |repo, _| repo.show(git_ref.clone())).await.ok();

            if let Some(show_future) = show_result {
                if let Ok(details) = show_future {
                    this.update(cx, |this, cx| {
                        this.commit_details = Some(details);
                        cx.notify();
                    })
                    .ok();
                } else {
                    this.update(cx, |this, cx| {
                        this.commit_details = None;
                        cx.notify();
                    })
                    .ok();
                }
            }
        }));
    }

    fn cancel(&mut self, _: &Cancel, _window: &mut Window, cx: &mut Context<Self>) {
        cx.emit(DismissEvent);
    }

    fn confirm(&mut self, _: &Confirm, window: &mut Window, cx: &mut Context<Self>) {
        let git_ref = self.editor.read(cx).text(cx);
        let git_ref = git_ref.trim();

        if git_ref.is_empty() {
            cx.emit(DismissEvent);
            return;
        }

        let git_ref_string = git_ref.to_owned();

        let repo = self.repo.clone();
        let workspace = self.workspace.clone();

        window
            .spawn(cx, async move |cx| -> Result<(), Exception> {
                let show_future = repo.update(cx, |repo, _| repo.show(git_ref_string.clone()));
                let show_result = show_future.await;

                match show_result {
                    Ok(Ok(details)) => {
                        workspace.update_in(cx, |workspace, window, cx| {
                            CommitView::open(
                                details.sha.to_string(),
                                repo.downgrade(),
                                workspace.weak_handle(),
                                None,
                                None,
                                window,
                                cx,
                            );
                        })?;
                    }
                    Ok(Err(_)) | Err(_) => {
                        workspace.update(cx, |workspace, cx| {
                            let error = exception!("View commit failed");
                            Self::show_git_error_toast(&git_ref_string, &error, workspace, cx);
                        })?;
                    }
                }

                Ok(())
            })
            .detach();
        cx.emit(DismissEvent);
    }

    fn show_git_error_toast(_git_ref: &str, error: &Exception, workspace: &mut Workspace, cx: &mut Context<Workspace>) {
        let toast = Toast::new(NotificationId::unique::<()>(), error.to_string());
        workspace.show_toast(toast, cx);
    }
}

impl EventEmitter<DismissEvent> for RefPickerModal {}
impl ModalView for RefPickerModal {}
impl Focusable for RefPickerModal {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.editor.focus_handle(cx)
    }
}

static REF_PICKER_MODAL_ACTIONS: std::sync::LazyLock<gpui::ActionTable<RefPickerModal>> =
    std::sync::LazyLock::new(|| {
        let mut t = gpui::ActionTable::<RefPickerModal>::default();
        t.add(RefPickerModal::cancel);
        t.add(RefPickerModal::confirm);
        t
    });

impl Render for RefPickerModal {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let has_commit_details = self.commit_details.is_some();
        let commit_preview = self.commit_details.as_ref().map(|details| {
            let commit_time = OffsetDateTime::from_unix_timestamp(details.commit_timestamp)
                .unwrap_or_else(|_| OffsetDateTime::now_utc());
            let local_offset = time::UtcOffset::current_local_offset().unwrap_or(time::UtcOffset::UTC);
            let formatted_time = time_format::format_localized_timestamp(
                commit_time,
                OffsetDateTime::now_utc(),
                local_offset,
                time_format::TimestampFormat::Relative,
            );

            let subject = details.message.lines().next().unwrap_or("").to_owned();
            let author_and_subject = format!("{} • {}", details.author_name, subject);

            h_flex()
                .w_full()
                .gap_6()
                .justify_between()
                .overflow_x_hidden()
                .child(
                    div()
                        .max_w_96()
                        .child(Label::new(author_and_subject).size(LabelSize::Small).truncate().color(Color::Muted)),
                )
                .child(Label::new(formatted_time).size(LabelSize::Small).color(Color::Muted))
        });

        v_flex()
            .key_context("RefPickerModal")
            .action_table(&cx.entity(), &REF_PICKER_MODAL_ACTIONS)
            .elevation_2()
            .w(rems(34.))
            .child(
                h_flex()
                    .px_3()
                    .pt_2()
                    .pb_1()
                    .w_full()
                    .gap_1p5()
                    .child(Icon::new(icons::HASH).size(IconSize::XSmall))
                    .child(Headline::new("View Commit").size(HeadlineSize::XSmall)),
            )
            .child(div().px_3().w_full().child(self.editor.clone()))
            .when_some(commit_preview, |el, preview| el.child(div().px_3().pb_3().w_full().child(preview)))
            .when(!has_commit_details, |el| el.child(div().pb_3()))
    }
}

fn show_ref_picker(
    workspace: &mut Workspace,
    _: &actions::git::ViewCommit,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let Some(repo) = workspace.project().read(cx).active_repository(cx) else {
        return;
    };

    let workspace_handle = cx.weak_entity();
    workspace.toggle_modal(window, cx, |window, cx| RefPickerModal::new(repo, workspace_handle, window, cx));
}

// View this component preview using `workspace: open component-preview`
