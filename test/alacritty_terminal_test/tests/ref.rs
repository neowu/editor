//! Replays each recording in `assets/ref/<name>/` and compares the grid with `grid.json`.

use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use alacritty_terminal::event::Event;
use alacritty_terminal::event::EventListener;
use alacritty_terminal::grid::Grid;
use alacritty_terminal::grid::cell::Cell;
use alacritty_terminal::index::Column;
use alacritty_terminal::index::Dimensions;
use alacritty_terminal::index::Line;
use alacritty_terminal::term::Config;
use alacritty_terminal::term::Term;
use serde::Deserialize;
use vte::ansi::Processor;
use vte::ansi::StdSyncHandler;

macro_rules! ref_tests {
    ($($name:ident)*) => {
        $(
            #[test]
            fn $name() {
                let test_dir = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/ref"));
                let test_path = test_dir.join(stringify!($name));
                ref_test(&test_path);
            }
        )*
    };
}

ref_tests! {
    alt_reset
    clear_underline
    colored_reset
    colored_underline
    csi_rep
    decaln_reset
    deccolm_reset
    delete_chars_reset
    delete_lines
    erase_chars_reset
    fish_cc
    grid_reset
    history
    hyperlinks
    indexed_256_colors
    insert_blank_reset
    issue_855
    ll
    newline_with_cursor_beyond_scroll_region
    region_scroll_down
    row_reset
    saved_cursor
    saved_cursor_alt
    scroll_up_reset
    selective_erasure
    sgr
    tab_rendering
    tmux_git_log
    tmux_htop
    underline
    vim_24bitcolors_bce
    vim_large_window_scroll
    vim_simple_edit
    vttest_cursor_movement_1
    vttest_insert
    vttest_origin_mode_1
    vttest_origin_mode_2
    vttest_scroll
    vttest_tab_clear_set
    wrapline_alt_toggle
    zerowidth
    zsh_tab_completion
    erase_in_line
    scroll_in_region_up_preserves_history
    origin_goto
}

#[derive(Deserialize)]
struct TermSize {
    columns: usize,
    screen_lines: usize,
}

impl Dimensions for TermSize {
    fn total_lines(&self) -> usize {
        self.screen_lines
    }

    fn screen_lines(&self) -> usize {
        self.screen_lines
    }

    fn columns(&self) -> usize {
        self.columns
    }
}

#[derive(Deserialize)]
struct RefConfig {
    history_size: u32,
}

struct Mock;

impl EventListener for Mock {
    fn send_event(&self, _event: Event) {}
}

fn read_json<T: for<'de> Deserialize<'de>>(path: &Path) -> T {
    let text = fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

#[expect(clippy::use_debug, reason = "failure message lists the differing cells")]
fn ref_test(dir: &Path) {
    let recording = fs::read(dir.join("alacritty.recording")).expect("the recording is read");
    let size: TermSize = read_json(&dir.join("size.json"));
    let grid: Grid<Cell> = read_json(&dir.join("grid.json"));
    let ref_config: RefConfig = read_json(&dir.join("config.json"));

    let options = Config { scrolling_history: ref_config.history_size as usize, ..Default::default() };
    let mut terminal = Term::new(options, &size, Mock);
    Processor::<StdSyncHandler>::new().advance(&mut terminal, &recording);

    // Truncate invisible lines from the grid.
    let mut term_grid = terminal.grid().clone();
    term_grid.initialize_all();
    term_grid.truncate();

    if grid == term_grid {
        return;
    }
    let mut differences = String::new();
    for i in 0..grid.total_lines() {
        for j in 0..grid.columns() {
            let line = Line(i32::try_from(i).expect("the line fits in i32"));
            let cell = &term_grid[line][Column(j)];
            let original_cell = &grid[line][Column(j)];
            if original_cell != cell {
                let _ = writeln!(differences, "[{i}][{j}] {original_cell:?} => {cell:?}");
            }
        }
    }
    panic!("the grid doesn't match:\n{differences}");
}

/// A grid of cells survives a round trip through JSON.
#[test]
fn grid_serde() {
    let grid: Grid<Cell> = Grid::new(24, 80, 0);
    let serialized = serde_json::to_string(&grid).expect("the grid serializes");
    let deserialized = serde_json::from_str::<Grid<Cell>>(&serialized).expect("the grid deserializes");

    assert_eq!(deserialized, grid);
}
