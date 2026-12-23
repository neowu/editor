//! Parser for implementing virtual terminal emulators.

use parser::Parser;
use parser::Perform;

pub mod ansi;
mod params;
mod parser;
mod plain_text;
pub mod program_status;

pub use params::ParamsIter;
pub use plain_text::strip_ansi_text;
