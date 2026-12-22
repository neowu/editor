# Module cycles

`cargo lint` rule `module_cycle`: sibling modules must not use each other in a circle. The sets below still do; each
was silenced by marking the cheapest uses to cut with `// lint: expect(module_cycle)`, 670 lines in total. To work on
one, remove its markers and run `cargo lint`, which then prints the shortest circle.

Most are one type whose `impl` is split across files that call each other (`Editor`, `GitPanel`, `Workspace`), or core
types that are mutually recursive (`App`, `Window`, `Context`, `Entity`). Each table lists the uses that were marked:
fixing a set means removing those uses, not necessarily all of the set's uses.

## `editor`

34 modules in two sets, 37 uses marked on 78 lines.

Modules: `clipboard`, `code_actions`, `code_context_menus`, `code_lens`, `completions`, `config`, `diagnostics`, `element`, `events`, `fold`, `git`, `hover_links`, `hover_popover`, `indent_guides`, `inlays`, `input`, `items`, `jsx_tag_auto_close`, `line_edits`, `linked_editing_ranges`, `lsp_actions`, `markdown_actions`, `mouse_context_menu`, `navigation`, `runnables`, `rust_analyzer_ext`, `scroll`, `selection`, `snapshot`, `snippets`, `text_transform`, `workspace_actions`; and separately `split`, `split_editor_view`.

`display_map` uses no sibling, and `actions`, `movement`, `selections_collection`, `highlights`, `lsp_data` and
`semantics_provider` sit below the set: data types and provider traits they share live there or in `editor.rs`, not in
the feature that first needed them. What is left is `Editor` methods in one feature file calling those in another
(`change_selections`, `take_rename`, navigation), and the view naming its element (`EditorElement`, `SplitEditorView`).
Cutting those needs the shared entry points in `editor.rs` or events in place of the direct calls.

| From | To | Lines | Items |
| --- | --- | --- | --- |
| `code_context_menus` | `code_actions` | 1 | `confirm_code_action` |
| `code_context_menus` | `completions` | 5 | `split_words`, `with_completions_menu_matching_id`, `confirm_completion` |
| `code_lens` | `navigation` | 2 | `navigation_entry`, `navigate_to_hover_links` |
| `code_lens` | `selection` | 1 | `change_selections` |
| `completions` | `input` | 1 | `invalidate_autoclose_regions` |
| `completions` | `selection` | 1 | `change_selections` |
| `completions` | `snippets` | 1 | `insert_snippet` |
| `config` | `element` | 2 | `MinimapRowCache` |
| `diagnostics` | `fold` | 1 | `unfold_ranges` |
| `diagnostics` | `selection` | 1 | `change_selections` |
| `events` | `element` | 2 | `EditorElement`, `mouse_moved` |
| `fold` | `indent_guides` | 1 | `dirty` |
| `fold` | `items` | 2 | `folds`, `update_restoration_data` |
| `fold` | `selection` | 1 | `invalidate_add_selection_goals_after_change` |
| `hover_links` | `inlays` | 2 | `highlight_inlays`, `update_inlay_link_and_hover_points` |
| `hover_links` | `navigation` | 5 | `navigation_entry`, `navigate_to_hover_links`, `semantics_position`, `go_to_singleton_buffer_point_silently`, `go_to_declaration_or_references` |
| `hover_links` | `selection` | 3 | `has_pending_selection`, `select` |
| `hover_popover` | `selection` | 1 | `change_selections` |
| `inlays` | `selection` | 1 | `has_pending_nonempty_selection` |
| `input` | `clipboard` | 1 | `cut_common` |
| `input` | `element` | 4 | `snapshot`, `text_hitbox`, `point_for_position` |
| `input` | `line_edits` | 3 | `delete`, `backspace` |
| `linked_editing_ranges` | `input` | 1 | `linked_editing_ranges_for` |
| `lsp_actions` | `element` | 2 | `EditorElement`, `new` |
| `runnables` | `code_actions` | 1 | `toggle_code_actions` |
| `scroll` | `element` | 7 | `em_advance`, `LineWithInvisibles`, `x_for_index` |
| `scroll` | `lsp_actions` | 2 | `take_rename` |
| `scroll` | `selection` | 1 | `change_selections` |
| `selection` | `input` | 1 | `invalidate_autoclose_regions` |
| `selection` | `items` | 2 | `selections`, `update_restoration_data` |
| `selection` | `lsp_actions` | 1 | `take_rename` |
| `selection` | `navigation` | 1 | `push_to_nav_history` |
| `snapshot` | `git` | 6 | `render_git_blame_gutter`, `BlameRenderer`, `GlobalBlameRenderer`, `0`, `max_author_length` |
| `snapshot` | `scroll` | 4 | `ScrollOffset`, `scroll_position`, `shared_scroll_anchor` |
| `split` | `split_editor_view` | 5 | `SplitEditorView`, `new`, `SplitEditorState` |
| `workspace_actions` | `navigation` | 1 | `open_locations_in_multibuffer` |
| `workspace_actions` | `selection` | 1 | `change_selections` |

## `gpui`

27 modules, 36 uses marked on 560 lines.

Modules: `action_table`, `app`, `asset_cache`, `assets`, `bounds_tree`, `element`, `elements`, `executor`, `frame_stats`, `geometry`, `global`, `interactive`, `key_dispatch`, `keymap`, `platform`, `scene`, `scroll_axis_lock`, `style`, `styled`, `svg_renderer`, `tab_stop`, `taffy`, `text_system`, `ui_snapshot`, `util`, `view`, `window`.

| From | To | Lines | Items |
| --- | --- | --- | --- |
| `action_table` | `window` | 8 | `Window` |
| `app` | `element` | 5 | `Render` |
| `app` | `key_dispatch` | 1 | `view_path_reversed` |
| `app` | `taffy` | 2 | `LayoutId` |
| `app` | `view` | 12 | `AnyView`, `downcast` |
| `app` | `window` | 202 | `Window`, `id`, `AnyWindowHandle`, `WindowId`, `handle`, `WindowHandle` and 47 more |
| `asset_cache` | `app` | 11 | `App`, `EntityId`, `background_executor`, `spawn`, `notify`, `update` |
| `executor` | `app` | 4 | `App`, `foreground_executor` |
| `executor` | `platform` | 11 | `PlatformDispatcher`, `RunnableVariant`, `is_main_thread`, `dispatch`, `dispatch_on_main_thread`, `dispatch_after` |
| `frame_stats` | `window` | 4 | `frame_stats`, `Window` |
| `geometry` | `app` | 5 | `App`, `main_display`, `find_display` |
| `geometry` | `platform` | 5 | `PlatformDisplay`, `DisplayId`, `bounds`, `visible_bounds` |
| `geometry` | `window` | 2 | `rem_size`, `Window` |
| `global` | `app` | 4 | `App`, `global` |
| `key_dispatch` | `window` | 17 | `FocusId`, `Window`, `DispatchPhase` |
| `platform` | `app` | 37 | `App`, `update`, `to_async`, `borrow_mut`, `AsyncWindowContext`, `app` and 2 more |
| `platform` | `elements` | 4 | `ImageSource`, `Image`, `use_data`, `get_data`, `remove_asset` |
| `platform` | `interactive` | 4 | `ExternalPaths`, `0`, `PlatformInput` |
| `platform` | `keymap` | 3 | `Keymap` |
| `platform` | `scene` | 3 | `Scene` |
| `platform` | `window` | 27 | `Window`, `AnyWindowHandle`, `DEFAULT_WINDOW_SIZE`, `DispatchEventResult`, `has_pending_keystrokes`, `WindowControlArea` |
| `scene` | `elements` | 5 | `Transformation`, `turned`, `into_matrix` |
| `scene` | `window` | 17 | `ContentMask`, `bounds`, `scale` |
| `style` | `styled` | 2 | `Styled` |
| `style` | `window` | 12 | `ContentMask`, `Window`, `paint_quad`, `quad`, `rem_size`, `bounds` and 2 more |
| `taffy` | `window` | 5 | `Window`, `scale_factor` |
| `text_system` | `app` | 12 | `App`, `text_system` |
| `text_system` | `platform` | 19 | `PlatformTextSystem`, `glyph_for_char`, `layout_line`, `add_fonts`, `all_font_names`, `font_id` and 6 more |
| `text_system` | `style` | 40 | `TextAlign`, `UnderlineStyle`, `StrikethroughStyle`, `thickness`, `color`, `Left` and 3 more |
| `text_system` | `ui_snapshot` | 4 | `record_ui_text`, `ui_snapshots_enabled` |
| `text_system` | `window` | 30 | `Window`, `paint_quad`, `fill`, `paint_underline`, `paint_strikethrough`, `paint_layer` and 4 more |
| `window` | `element` | 40 | `GlobalElementId`, `Render`, `paint`, `IntoElement`, `into_any_element`, `AnyElement` and 7 more |
| `window` | `elements` | 3 | `AnyImageCache` |
| `window` | `tab_stop` | 11 | `TabStopMap`, `next`, `prev`, `replay`, `paint_index`, `insertion_history` and 3 more |
| `window` | `ui_snapshot` | 4 | `UiElement`, `UiText` |
| `window` | `view` | 7 | `downcast`, `AnyView` |

## `gpui::app`

3 modules, 2 uses marked on 10 lines.

Modules: `async_context`, `context`, `entity_map`.

| From | To | Lines | Items |
| --- | --- | --- | --- |
| `context` | `async_context` | 4 | `AsyncWindowContext`, `AsyncApp` |
| `entity_map` | `context` | 6 | `Context`, `notify` |

## `workspace`

18 modules, 18 uses marked on 58 lines.

Modules: `dock`, `docks`, `invalid_item_view`, `item`, `item_registry`, `mode`, `navigation_history`, `notifications`, `open`, `pane`, `pane_group`, `pane_management`, `persistence`, `preview`, `searchable`, `status_bar`, `toolbar`, `window_header`.

`Item` and `Pane` name each other in their interfaces, and `Pane` calls `Workspace` methods that live in sibling
files (`split_pane`, `go_back`, `load_path`, preview). Cutting those needs pane events or actions in place of the
direct calls. Shared `Workspace` entry points that lower modules call belong in `workspace.rs`.

| From | To | Lines | Items |
| --- | --- | --- | --- |
| `dock` | `docks` | 1 | `dismiss_zoomed_items_to_reveal` |
| `invalid_item_view` | `item` | 2 | `Item` |
| `item` | `item_registry` | 2 | `SerializableItemRegistry`, `view_to_serializable_item_handle` |
| `item` | `pane` | 15 | `active_item`, `close_item_by_id`, `SaveIntent`, `Close`, `Event`, `ChangeItemTitle` and 5 more |
| `item` | `searchable` | 4 | `SearchableItemHandle` |
| `mode` | `navigation_history` | 1 | `content_pane_focused` |
| `mode` | `window_header` | 7 | `window_header_in_tab_bar`, `render_sidebar_header`, `render_sidebar_header_overlay`, `assign_tab_bar_chrome`, `render_zoomed_dock_header` |
| `notifications` | `open` | 1 | `open_url_or_file` |
| `pane` | `item_registry` | 2 | `WorkspaceItemBuilder` |
| `pane` | `navigation_history` | 4 | `navigate_tag_history`, `go_back`, `go_forward` |
| `pane` | `open` | 2 | `load_path`, `prompt_for_new_path` |
| `pane` | `pane_group` | 1 | `panes` |
| `pane` | `pane_management` | 2 | `split_pane` |
| `pane` | `preview` | 8 | `OpenPreview`, `OpenPreviewToTheSide`, `has_preview`, `open_preview`, `render_tab_bar_preview_button`, `preview` |
| `pane` | `status_bar` | 1 | `set_active_pane` |
| `pane_management` | `navigation_history` | 2 | `is_deleted_history_path`, `content_pane_focused` |
| `persistence` | `pane_management` | 2 | `add_pane`, `force_remove_pane` |
| `toolbar` | `pane` | 1 | `Pane` |
