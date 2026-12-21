//! Terminal emulation: grid, escape sequence handling, PTY event loop.

#![expect(clippy::cast_possible_wrap, reason = "grid lines and columns fit in i32")]

pub mod event;
pub mod event_loop;
pub mod grid;
pub mod index;
pub mod sync;
pub mod term;
pub mod tty;

pub use crate::grid::Grid;
pub use crate::term::Term;
