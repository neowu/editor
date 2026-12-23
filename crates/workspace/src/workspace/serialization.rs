use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;

use exception::Exception;
use exception::exception;
use gpui::App;
use gpui::AppContext;
use gpui::AsyncApp;
use gpui::AsyncWindowContext;
use gpui::Context;
use gpui::Entity;
use gpui::Task;
use gpui::WeakEntity;
use gpui::Window;
use gpui::WindowHandle;
use project::Project;
use project::ProjectPath;
use rustc_hash::FxHashMap;
use rustc_hash::FxHashSet;

use super::Event;
use super::Workspace;
use super::open::OpenMode;
use super::pane::Pane;
use super::persistence;
use super::restored_active_pane;
use crate::workspace::item::ItemHandle;
use crate::workspace::item_registry::SerializableItemRegistry;
use crate::workspace::mode::TerminalLayout;
use crate::workspace::pane_group::Member;
use crate::workspace::pane_group::PaneAxis;
use crate::workspace::pane_group::PaneGroup;
use crate::workspace::persistence::ProjectsStore;
use crate::workspace::persistence::model::SerializedItem;
use crate::workspace::persistence::model::SerializedPane;
use crate::workspace::persistence::model::SerializedPaneGroup;
use crate::workspace::persistence::model::SerializedWorkspace;
use crate::workspace::persistence::model::SessionWorkspace;
use crate::workspace::persistence::recent_project_workspaces;

impl Workspace {
    /// Await the task to ensure the write completes before the process exits.
    fn flush_serialization(&mut self, window: &Window, cx: &Context<Self>) -> Task<()> {
        self.scheduled_serialize.take();
        self.serialize_task.take();
        self.serialize_workspace_internal(window, cx)
    }

    pub fn root_paths(&self, cx: &App) -> Vec<Arc<Path>> {
        let project = self.project().read(cx);
        project.visible_worktrees(cx).map(|worktree| worktree.read(cx).abs_path()).collect::<Vec<_>>()
    }

    /// The first root that is a folder. A file opened on its own, or a path that doesn't exist
    /// (yet), is a root too but can't hold `.ed`.
    fn state_root(&self, cx: &App) -> Option<Arc<Path>> {
        self.project().read(cx).visible_worktrees(cx).find_map(|worktree| worktree.read(cx).root_dir())
    }

    /// Writes this workspace's state to `.ed/workspace.json` in its first root
    /// folder. Workspaces without root folders aren't persisted.
    pub(super) fn serialize_workspace_internal(&mut self, window: &Window, cx: &Context<Self>) -> Task<()> {
        if self.restoring {
            return Task::ready(());
        }
        let Some(root) = self.state_root(cx) else {
            return Task::ready(());
        };

        let serialized_workspace = SerializedWorkspace {
            center_group: build_serialized_pane_group(&self.center.root, self, window, cx),
            docks: self.capture_dock_state(window, cx),
            recent_navigation_history: self.persisted_recent_navigation_history.clone(),
            terminal: self.terminal_layout_to_save(cx),
            border_color: self.border_color,
        };
        let json = match serde_json::to_string_pretty(&serialized_workspace) {
            Ok(json) => json,
            Err(error) => {
                log::error!("{error:#}");
                return Task::ready(());
            }
        };
        if self.last_serialized_state.as_ref() == Some(&json) {
            return Task::ready(());
        }
        self.last_serialized_state = Some(json.clone());

        let write = persistence::write_workspace_state(&self.project, &root, json, cx);
        cx.background_spawn(async move {
            if let Err(error) =
                write.await.map_err(|error| exception!(source = error, "saving workspace state for {root:?}"))
            {
                log::error!("{error:#}");
            }
        })
    }

    pub(super) fn update_history(&self, cx: &App) {
        let Some(location) = self.project_location(cx) else {
            return;
        };
        if let Some(store) = ProjectsStore::try_global(cx) {
            store.record_recent(location);
            // A project is only flagged open once it is in the recents.
            persistence::sync_open_projects(false, cx);
        }
    }

    fn load_workspace(
        serialized_workspace: SerializedWorkspace,
        paths_to_open: Vec<Option<ProjectPath>>,
        window: &Window,
        cx: &Context<Workspace>,
    ) -> Task<Result<Vec<Option<Box<dyn ItemHandle>>>, Exception>> {
        cx.spawn_in(window, async move |workspace, cx| {
            let recent_navigation_history = serialized_workspace.recent_navigation_history.clone();
            let terminal_layout = serialized_workspace.terminal.clone();
            let border_color = serialized_workspace.border_color;
            workspace.update(cx, |workspace, cx| {
                workspace.border_color = border_color;
                cx.notify();
                workspace.persisted_recent_navigation_history = recent_navigation_history;
                if matches!(workspace.terminal_layout, TerminalLayout::Pending(_)) {
                    workspace.terminal_layout = TerminalLayout::Pending(terminal_layout);
                }
                workspace.restoring = true;
            })?;
            let project = workspace.read_with(cx, |workspace, _| workspace.project().clone())?;

            let mut center_group = None;
            let mut center_items = None;

            // Traverse the splits tree and add to things
            if let Some((group, active_pane, items)) =
                restore_pane_group(serialized_workspace.center_group, &project, workspace.clone(), cx).await
            {
                center_items = Some(items);
                center_group = Some((group, active_pane));
            }

            let mut items_by_project_path = FxHashMap::default();
            cx.update(|_, cx| {
                for item in center_items.unwrap_or_default().into_iter().flatten() {
                    if let Some(project_path) = item.project_path(cx) {
                        items_by_project_path.insert(project_path, item);
                    }
                }
            })?;

            let opened_items = paths_to_open
                .into_iter()
                .map(|path_to_open| {
                    let path_to_open = path_to_open?;
                    items_by_project_path.remove(&path_to_open)
                })
                .collect::<Vec<_>>();

            // Remove old panes from workspace panes list
            workspace.update_in(cx, |workspace, window, cx| {
                if let Some((center_group, active_pane)) = center_group {
                    workspace.remove_panes(workspace.center.root.clone(), window, cx);

                    // Swap workspace center group
                    workspace.center = PaneGroup::with_root(center_group);

                    // Only one pane stays zoomed, and it covers the others, so
                    // it is the one to activate.
                    let zoomed_pane =
                        workspace.center.panes().into_iter().find(|pane| pane.read(cx).is_zoomed()).cloned();
                    for pane in workspace.center.panes() {
                        if Some(pane) != zoomed_pane.as_ref() && pane.read(cx).is_zoomed() {
                            pane.update(cx, |pane, cx| pane.set_zoomed(false, cx));
                        }
                    }
                    if let Some(zoomed_pane) = &zoomed_pane {
                        workspace.zoomed = Some(zoomed_pane.downgrade().into());
                        workspace.zoomed_position = None;
                        cx.emit(Event::ZoomChanged);
                    }

                    if let Some(active_pane) = restored_active_pane(active_pane, zoomed_pane) {
                        workspace.set_active_pane(&active_pane, window, cx);
                        cx.focus_self(window);
                    } else {
                        workspace.set_active_pane(&workspace.center.first_pane(), window, cx);
                    }
                }

                let docks = serialized_workspace.docks;

                for (dock, serialized_dock) in &mut [
                    (&mut workspace.right_dock, docks.right),
                    (&mut workspace.left_dock, docks.left),
                    (&mut workspace.bottom_dock, docks.bottom),
                ] {
                    dock.update(cx, |dock, cx| {
                        dock.restore_serialized_state(serialized_dock.clone(), window, cx);
                    });
                }

                workspace.restoring = false;
                cx.notify();
            })?;

            workspace
                .update_in(cx, |workspace, window, cx| {
                    workspace.serialize_workspace(window, cx);

                    // Ensure that we mark the window as edited if we did load dirty items
                    workspace.update_window_edited(window, cx);
                })
                .ok();

            Ok(opened_items)
        })
    }
}

pub(super) fn open_items(
    serialized_workspace: Option<SerializedWorkspace>,
    mut project_paths_to_open: Vec<(PathBuf, Option<ProjectPath>)>,
    window: &Window,
    cx: &Context<Workspace>,
) -> impl 'static + Future<Output = Result<Vec<Option<Result<Box<dyn ItemHandle>, Exception>>>, Exception>> + use<> {
    let restored_items = serialized_workspace.map(|serialized_workspace| {
        Workspace::load_workspace(
            serialized_workspace,
            project_paths_to_open.iter().map(|(_, project_path)| project_path).cloned().collect(),
            window,
            cx,
        )
    });

    cx.spawn_in(window, async move |workspace, cx| {
        let mut opened_items = Vec::with_capacity(project_paths_to_open.len());

        if let Some(restored_items) = restored_items {
            let restored_items = restored_items.await?;

            let restored_project_paths = restored_items
                .iter()
                .filter_map(|item| cx.update(|_, cx| item.as_ref()?.project_path(cx)).ok().flatten())
                .collect::<FxHashSet<_>>();

            for restored_item in restored_items {
                opened_items.push(restored_item.map(Ok));
            }

            for (_, project_path) in &mut project_paths_to_open {
                if let Some(project_path_to_open) = project_path
                    && restored_project_paths.contains(project_path_to_open)
                {
                    *project_path = None;
                }
            }
        } else {
            for _ in 0..project_paths_to_open.len() {
                opened_items.push(None);
            }
        }
        assert!(opened_items.len() == project_paths_to_open.len());

        let tasks = project_paths_to_open.into_iter().enumerate().map(|(ix, (abs_path, project_path))| {
            let workspace = workspace.clone();
            cx.spawn(async move |cx| {
                let file_project_path = project_path?;
                let abs_path_task = workspace.update(cx, |workspace, cx| {
                    workspace
                        .project()
                        .update(cx, |project, cx| project.resolve_abs_path(abs_path.to_string_lossy().as_ref(), cx))
                });

                // Directories were already opened above with `find_or_create_worktree`.
                if let Ok(task) = abs_path_task
                    && task.await.is_none_or(|p| p.is_file())
                {
                    let open_task = match workspace.update_in(cx, |workspace, window, cx| {
                        workspace.open_path(file_project_path, None, true, window, cx)
                    }) {
                        Ok(open_task) => open_task,
                        Err(error) => {
                            log::error!("{error:#}");
                            return None;
                        }
                    };
                    return Some((ix, open_task.await));
                }
                None
            })
        });

        let tasks = tasks.collect::<Vec<_>>();

        let tasks = futures::future::join_all(tasks);
        for (ix, path_open_result) in tasks.await.into_iter().flatten() {
            opened_items[ix] = Some(path_open_result);
        }

        Ok(opened_items)
    })
}

/// The most recently opened project, if its folders still exist.
pub async fn last_opened_workspace_location(fs: &fs::Fs, cx: &AsyncApp) -> Option<SessionWorkspace> {
    let recent = cx.update(|cx| ProjectsStore::global(cx).recent());
    let workspace = recent_project_workspaces(recent, fs).await.into_iter().next()?;
    Some(SessionWorkspace { paths: workspace.paths })
}

pub async fn restore_workspace(
    session_workspace: SessionWorkspace,
    cx: &mut AsyncApp,
) -> Result<WindowHandle<Workspace>, Exception> {
    let window_handle = cx
        .update(|cx| {
            Workspace::new_local(
                session_workspace.paths.ordered_paths().cloned().collect(),
                None,
                None,
                OpenMode::NewWindow,
                cx,
            )
        })
        .await?
        .window;

    window_handle
        .update(cx, |_, window, _cx| {
            window.activate_window();
        })
        .ok();

    Ok(window_handle)
}

/// Adds the group's panes and their items. A pane whose items all fail to restore is dropped, and
/// a group left with one pane becomes that pane.
async fn restore_pane_group(
    group: SerializedPaneGroup,
    project: &Entity<Project>,
    workspace: WeakEntity<Workspace>,
    cx: &mut AsyncWindowContext,
) -> Option<(Member, Option<Entity<Pane>>, Vec<Option<Box<dyn ItemHandle>>>)> {
    match group {
        SerializedPaneGroup::Group { axis, children, flexes } => {
            let mut current_active_pane = None;
            let mut members = Vec::new();
            let mut items = Vec::new();
            for child in children {
                if let Some((new_member, active_pane, new_items)) =
                    Box::pin(restore_pane_group(child, project, workspace.clone(), cx)).await
                {
                    members.push(new_member);
                    items.extend(new_items);
                    current_active_pane = current_active_pane.or(active_pane);
                }
            }

            if members.is_empty() {
                return None;
            }

            if members.len() == 1 {
                return Some((members.remove(0), current_active_pane, items));
            }

            Some((Member::Axis(PaneAxis::load(axis, members, flexes)), current_active_pane, items))
        }
        SerializedPaneGroup::Pane(serialized_pane) => {
            let pane = match workspace.update_in(cx, |workspace, window, cx| workspace.add_pane(window, cx).downgrade())
            {
                Ok(pane) => pane,
                Err(error) => {
                    log::error!("{error:#}");
                    return None;
                }
            };
            let new_items = match restore_pane_items(&serialized_pane, project, &pane, &workspace, cx)
                .await
                .map_err(|error| exception!(source = error, "Could not deserialize pane"))
            {
                Ok(new_items) => new_items,
                Err(error) => {
                    log::error!("{error:#}");
                    return None;
                }
            };

            let has_items = match pane.read_with(cx, |pane, _| pane.items_len() != 0) {
                Ok(has_items) => has_items,
                Err(error) => {
                    log::error!("{error:#}");
                    return None;
                }
            };
            let pane = pane.upgrade()?;
            if has_items {
                if serialized_pane.zoomed {
                    pane.update(cx, |pane, cx| pane.set_zoomed(true, cx));
                }
                Some((Member::Pane(pane.clone()), serialized_pane.active.then_some(pane), new_items))
            } else {
                if let Err(error) = workspace
                    .update_in(cx, |workspace, window, cx| workspace.force_remove_pane(&pane, None, window, cx))
                {
                    log::error!("{error:#}");
                }
                None
            }
        }
    }
}

async fn restore_pane_items(
    serialized_pane: &SerializedPane,
    project: &Entity<Project>,
    pane: &WeakEntity<Pane>,
    workspace: &WeakEntity<Workspace>,
    cx: &mut AsyncWindowContext,
) -> Result<Vec<Option<Box<dyn ItemHandle>>>, Exception> {
    let mut item_tasks = Vec::new();
    let mut active_item_index = None;
    let mut preview_item_index = None;
    for (index, item) in serialized_pane.children.iter().enumerate() {
        let project = project.clone();
        item_tasks.push(pane.update_in(cx, |_, window, cx| {
            SerializableItemRegistry::deserialize(
                &item.kind,
                project,
                workspace.clone(),
                item.state.clone(),
                window,
                cx,
            )
        })?);
        if item.active {
            active_item_index = Some(index);
        }
        if item.preview {
            preview_item_index = Some(index);
        }
    }

    let mut items = Vec::new();
    for item_handle in futures::future::join_all(item_tasks).await {
        let item_handle = match item_handle {
            Ok(item_handle) => Some(item_handle),
            Err(error) => {
                log::error!("{error:#}");
                None
            }
        };
        items.push(item_handle.clone());

        if let Some(item_handle) = item_handle {
            pane.update_in(cx, |pane, window, cx| {
                pane.add_item(item_handle.clone(), true, true, None, window, cx);
            })?;
        }
    }

    if let Some(active_item) = active_item_index.and_then(|index| items.get(index)?.clone()) {
        pane.update_in(cx, |pane, window, cx| {
            if let Some(index) = pane.index_for_item(active_item.as_ref()) {
                pane.activate_item(index, false, false, window, cx);
            }
        })?;
    }

    if let Some(preview_item) = preview_item_index.and_then(|index| items.get(index)?.clone()) {
        pane.update(cx, |pane, _| pane.set_preview_item_id(Some(preview_item.item_id())))?;
    }

    // `None` items failed to deserialize and were never added; counting them would pin
    // unpinned tabs in their place.
    let pinned_count = items.iter().take(serialized_pane.pinned_count).filter(|item| item.is_some()).count();
    pane.update(cx, |pane, _| {
        pane.set_pinned_count(pinned_count);
    })?;

    Ok::<_, Exception>(items)
}

fn build_serialized_pane_group(
    pane_group: &Member,
    workspace: &Workspace,
    window: &Window,
    cx: &App,
) -> SerializedPaneGroup {
    match pane_group {
        Member::Axis(PaneAxis { axis, members, flexes, bounding_boxes: _ }) => SerializedPaneGroup::Group {
            axis: *axis,
            children: members
                .iter()
                .map(|member| build_serialized_pane_group(member, workspace, window, cx))
                .collect::<Vec<_>>(),
            flexes: Some(flexes.lock().clone()),
        },
        Member::Pane(pane_handle) => {
            SerializedPaneGroup::Pane(serialize_pane_handle(pane_handle, workspace, window, cx))
        }
    }
}

fn serialize_pane_handle(
    pane_handle: &Entity<Pane>,
    workspace: &Workspace,
    window: &Window,
    cx: &App,
) -> SerializedPane {
    let (items, active, pinned_count, zoomed) = {
        let pane = pane_handle.read(cx);
        let active_item_id = pane.active_item().map(|item| item.item_id());
        // Pinned tabs lead the pane, so shrink the count per dropped pinned item, or an unpinned
        // tab would come back pinned on the next restore.
        let pinned_region = 0..pane.pinned_count();
        let mut pinned_count = pane.pinned_count();
        let items = pane
            .items()
            .enumerate()
            .filter_map(|(index, handle)| {
                let in_state_dir = handle
                    .project_path(cx)
                    .is_some_and(|project_path| persistence::is_in_workspace_state_dir(&project_path.path));
                let serializable = handle.to_serializable_item_handle(cx).filter(|_| !in_state_dir);
                let serialized = serializable.and_then(|serializable| {
                    Some(SerializedItem {
                        kind: serializable.serialized_item_kind().to_owned(),
                        state: serializable.serialize(workspace, cx)?,
                        active: Some(handle.item_id()) == active_item_id,
                        preview: pane.is_active_preview_item(handle.item_id()),
                    })
                });
                if serialized.is_none() && pinned_region.contains(&index) {
                    pinned_count -= 1;
                }
                serialized
            })
            .collect::<Vec<_>>();

        (items, pane.has_focus(window, cx), pinned_count, pane.is_zoomed())
    };

    SerializedPane::new(items, active, pinned_count, zoomed)
}

pub(crate) async fn flush_windows_serialization(workspace_windows: &[WindowHandle<Workspace>], cx: &mut AsyncApp) {
    let flush_tasks = collect_flush_tasks(workspace_windows, cx);
    futures::future::join_all(flush_tasks).await;
}

pub(super) fn flush_windows_serialization_on_quit(cx: &mut App) -> impl Future<Output = ()> + use<> {
    let workspace_windows =
        cx.windows().into_iter().filter_map(|window| window.downcast::<Workspace>()).collect::<Vec<_>>();
    let flush_tasks = collect_flush_tasks(&workspace_windows, cx);
    async move {
        futures::future::join_all(flush_tasks).await;
    }
}

fn collect_flush_tasks(workspace_windows: &[WindowHandle<Workspace>], cx: &mut impl AppContext) -> Vec<Task<()>> {
    let mut flush_tasks = Vec::new();
    for window in workspace_windows {
        if let Err(error) = window
            .update(cx, |workspace, window, cx| {
                flush_tasks.push(workspace.flush_serialization(window, cx));
            })
            .map_err(|error| {
                exception!(source = error, "flushing pending serialization for window {:?}", window.window_id())
            })
        {
            log::error!("{error:#}");
        }
    }
    flush_tasks
}
