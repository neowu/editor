//! A syntax lexer driven by grammar files (`grammars/*.toml`, format in `spec/lexer.md`): a stack
//! of modes, each an ordered rule list where the first match wins.

mod compile;
mod lex;
mod rules;
mod scan;
mod words;

pub use lex::Token;
pub use lex::captures;
pub use lex::grammar;
pub use rules::Bracket;
pub use rules::Class;
pub use rules::Grammar;
