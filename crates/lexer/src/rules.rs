use serde::Deserialize;

use crate::scan::ScanFn;
use crate::words::Words;

/// What kind of text a token is, whatever its highlight.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Class {
    #[default]
    Code,
    String,
    Comment,
    /// Prose in a markup language: Markdown text, the text between tags.
    Text,
}

/// A bracket and the index of its pair in the grammar's `brackets`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bracket {
    Open(u8),
    Close(u8),
}

pub struct Grammar {
    pub(crate) name: Box<str>,
    pub(crate) aliases: Vec<Box<str>>,
    /// The first mode is the one a source starts in.
    pub(crate) modes: Vec<Mode>,
    pub(crate) words: Vec<Words>,
}

pub(crate) struct Mode {
    pub(crate) class: Class,
    /// Capture of the text between rule matches.
    pub(crate) capture: Option<u8>,
    /// Counts brackets and pops when the one that opened it closes: the
    /// pushing token if that is a bracket, or else the first one after it.
    pub(crate) balanced: bool,
    pub(crate) rules: Vec<Rule>,
    /// For each byte, the index in `candidates` of the rules a token starting
    /// with it can match, or `NO_CANDIDATES`.
    pub(crate) dispatch: [u8; 256],
    pub(crate) candidates: Vec<Box<[Candidate]>>,
}

pub(crate) const NO_CANDIDATES: u8 = u8::MAX;

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Candidate {
    pub(crate) rule: usize,
    /// The literal to match, for a literal rule.
    pub(crate) literal: Box<[u8]>,
}

pub(crate) struct Rule {
    pub(crate) matcher: Matcher,
    /// The token must be followed by one of these, which are not part of it.
    pub(crate) peek: Vec<Box<[u8]>>,
    pub(crate) capture: Option<u8>,
    pub(crate) class: Class,
    /// Only whitespace comes before the token on its line.
    pub(crate) line_start: bool,
    /// The token runs to the end of the line.
    pub(crate) line: bool,
    /// The match only acts: nothing is consumed or reported.
    pub(crate) keep: bool,
    pub(crate) bracket: Option<Bracket>,
    pub(crate) action: Action,
    pub(crate) embed: Option<Embed>,
}

/// Text after a rule's token that another grammar lexes.
pub(crate) enum Embed {
    /// The named grammar, up to the first of `until` in any ASCII case, which is left to this grammar.
    Grammar { name: Box<str>, until: Box<[u8]> },
    /// A Markdown code fence: the token is the opening line, which names the
    /// grammar, and the closing line gets the rule's capture too.
    Fence,
}

pub(crate) enum Matcher {
    Literal,
    /// Index into `Grammar::words`.
    Word(usize),
    Scan(ScanFn),
}

#[derive(Clone, Copy)]
pub(crate) enum Action {
    Stay,
    Push(usize),
    /// Replaces the current mode.
    Set(usize),
    Pop,
}
