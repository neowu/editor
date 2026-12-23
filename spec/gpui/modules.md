# Module layers

Dependencies point down this list; a module uses the ones below it.

- `elements`, `view`, `element`: what a frame is built from.
- `window`: everything that exists per window or takes a `Window`. It owns its
  frame bookkeeping (`key_dispatch`, `action_table`, `tab_stop`,
  `ui_snapshot`, `frame_stats`), element ids, the IME bridge
  (`input_handler`) and painting. Painting a `Style` or a shaped line is an
  `impl` block here, not in `style` or `text_system`.
- `app`: `App`, its contexts, entities and globals.
- `platform`: the traits a platform crate implements for windows, menus and
  the clipboard.
- `keymap`, `interactive`, `scene`, `atlas`, `keystroke`, `style`, `taffy`,
  `text_system`, `executor`, `geometry`: know nothing of `App` or `Window`. A
  trait the platform implements for one of them lives with it
  (`PlatformTextSystem`, `PlatformDispatcher`). `style` still takes
  `CursorStyle` from `platform`.

## Kept circles

`App` holds the windows and a `Window` is only used with its `App`, so they
name each other in most signatures. Elements and views are drawn by a window
and hold callbacks that take one. `PlatformWindow` carries the window's input
handler and handle. These uses are marked `// lint: expect(module_cycle)`, as
are a few between the children of `app` and of `window`. A marker anywhere
else means an item is in the wrong place.
