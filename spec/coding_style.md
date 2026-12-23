# Coding style

## Design

- Always value performance / efficiency / simplicity over strictly correctness / defensive design, let me know if there is any trade off to make.
- Fix bugs at the root with the structurally right design, not the smallest patch. Minimize accidental complexity, accept inherent complexity.
- When a bug comes from messy structure (re-entrancy, unclear ownership, stale state), fix the structure: run workspace-level operations at workspace level, scope ownership to the pending operation instead of self-references.
- Deferring (e.g. `window.defer`) to dodge re-entrancy is a hack, not a fix.
- Locks are sync (`parking_lot`) and never held across an `.await`: do the async work unlocked, then lock to apply. Work that must run in order is chained explicitly, not serialized by an async mutex. Async primitives are for waiting that is the point (the git object read `Semaphore`).
- Prefer strict code over defensive design. A state unreachable by design panics (plain indexing, `unwrap`/`expect`) instead of taking a fallback branch; no untestable dead fallback code.

## Modules

- Dependencies inside a crate point one way: the crate root uses the feature modules, and those use small shared modules (`git_ui::file_list`). Siblings do not use each other in a circle (`cargo lint` rule `module_cycle`).
- The crate root is the front door for other crates (private `mod`, `pub use` of what they need) and may use its children, but no child uses an item the root defines (`crate_root_use`): a shared type goes to the module that owns the concept, or to one of its own (`project::lsp_data`, `workspace::workspace_mode`).
- Still at the root, though the rule reports them: types their children implement or hold in turn (`Editor`, `Project`, `Workspace`, `MultiBuffer`, `ProjectPanel`, `SumTree`), and the few functions that connect views (`git_ui::open_file_history`).
- A private import names an item where it is defined; from outside a module, use that module's re-export (`direct_import`).
- To break a circle, in order of preference: move the shared item down into a module both can use; move the function to the module that uses it; merge modules that always change together; use an event or callback when the lower module should not know who reacts. Types that are truly mutually recursive (`gpui`'s `App` and `Window`) keep the circle with `// lint: expect(module_cycle)`.
- Visibility is as narrow as it can be: private, then `pub(super)`, `pub(crate)`, `pub`. A child already sees its ancestors' private items.
- Split by feature (`git_panel/staging.rs`), not by kind (a crate-wide `types.rs` or `utils.rs`).
- Split a crate, not a module, for faster builds or a boundary the compiler enforces.

## Errors

- `exception::Exception` is the error type for reporting; `anyhow` and `thiserror` are gone from the workspace. It is a stack of causes, each with a message and the location where it was raised. `{error}` is the messages of the stack, one per line, for anything shown to the user; `{error:#}` and `{error:?}` are the backtrace with locations, for the log.
- An `Exception` is only reported or passed up, never branched on: it has no code or kind. A failure a caller handles as part of its flow is a typed error in the signature of the function it calls, an enum named `*Exception` with a variant per handled case and `Other`, each holding the `Exception` (`fs::IoException`, `trash::RestoreException`, `lsp::RequestException`, `language::FindBinaryException`). Every layer between the failure and its handler returns the typed error; a function nobody branches on returns `Exception`.
- A typed error converts with `From` both ways (an `Exception` becomes `Other`), so `?` and `exception!(source = ...)` take it as they take an `Exception`. It does not implement `std::error::Error`: the blanket `From<T: Error>` would flatten its stack. It implements `Display` as its exception does where it is logged.
- An expected outcome that needs no report is a value, not an error (a git job dropped before it ran is `JobStatus::Skipped`).
- Explicit over magic: signatures spell out `Result<T, Exception>` (no alias), and `exception!` is the only way to raise one: `return Err(exception!("..."))`, no `bail!`/`ensure!`. The message is a format string with its arguments, as in `format!`, so a literal `{` is written `{{`; the option `source = ` comes before it. It carries no severity: the site that handles the error picks the log level.
- `Exception` is `Clone`, so a shared task, watch channel or asset carries it as is: no `Arc<Exception>`.

## Lint

- If a `cargo lint` rule looks wrong, report it instead of contorting code; the lint lives in neowu/core_rs_workspace `tool/lint` and gets improved.
- Closures and `async` blocks are capped at 200 lines (`max_closure_lines` in `xtask`), above the lint's default of 50 because gpui scope wrappers and spawned tasks hold whole function bodies. Lower it as long closures are moved; do not split one only to pass the limit when the result is an `_inner` function with the same body.
- Build a `String` with `util::write_str!` / `util::writeln_str!`, not `write!(..).expect()`/`.ok()` or `push_str(&format!(..))` (`format_push_string`); writing to a `String` cannot fail, so the macros carry that `expect` once. `write!` stays for `Formatter` and `io::Write`.
