use actions::search::ToggleCaseSensitive;
use actions::search::ToggleIncludeIgnored;
use actions::search::ToggleRegex;
use actions::search::ToggleWholeWord;
use bitflags::bitflags;
use exception::Exception;
use gpui::Action;
use gpui::App;
use gpui::ClickEvent;
use gpui::Entity;
use gpui::FocusHandle;
use gpui::Window;
use icons::SvgIcon;
use path::PathMatcher;
use project::search::SearchQuery;
use ui::ButtonCommon as _;
use ui::Clickable as _;
use ui::IconButton;
use ui::IconButtonShape;
use ui::Toggleable as _;
use ui::Tooltip;

bitflags! {
    #[derive(Debug, PartialEq, Eq, Clone, Copy, Default)]
    pub struct SearchOptions: u8 {
        // lint: expect(unused_pub) visibility is written by the `bitflags!` macro
        const NONE = 0;
        // lint: expect(unused_pub) visibility is written by the `bitflags!` macro
        const WHOLE_WORD = 1 << SearchOption::WholeWord as u8;
        // lint: expect(unused_pub) visibility is written by the `bitflags!` macro
        const CASE_SENSITIVE = 1 << SearchOption::CaseSensitive as u8;
        // lint: expect(unused_pub) visibility is written by the `bitflags!` macro
        const INCLUDE_IGNORED = 1 << SearchOption::IncludeIgnored as u8;
        // lint: expect(unused_pub) visibility is written by the `bitflags!` macro
        const REGEX = 1 << SearchOption::Regex as u8;
        /// If set, reverse direction when finding the active match
        // lint: expect(unused_pub) visibility is written by the `bitflags!` macro
        const BACKWARDS = 1 << SearchOption::Backwards as u8;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum SearchOption {
    WholeWord = 0,
    CaseSensitive,
    IncludeIgnored,
    Regex,
    Backwards,
}

impl SearchOption {
    pub(crate) const fn as_options(self) -> SearchOptions {
        SearchOptions::from_bits(1 << self as u8).expect("each option is a valid flag")
    }

    pub(crate) const fn label(self) -> &'static str {
        match self {
            SearchOption::WholeWord => "Match Whole Words",
            SearchOption::CaseSensitive => "Match Case Sensitivity",
            SearchOption::IncludeIgnored => "Also search files ignored by configuration",
            SearchOption::Regex => "Use Regular Expressions",
            SearchOption::Backwards => "Search Backwards",
        }
    }

    pub(crate) fn icon(self) -> SvgIcon {
        match self {
            SearchOption::WholeWord => icons::WHOLE_WORD,
            SearchOption::CaseSensitive => icons::CASE_SENSITIVE,
            SearchOption::IncludeIgnored => icons::FILE_IGNORED,
            SearchOption::Regex => icons::REGEX,
            SearchOption::Backwards => panic!("{self:?} is not a named SearchOption"),
        }
    }

    pub(crate) fn to_toggle_action(self) -> &'static dyn Action {
        match self {
            SearchOption::WholeWord => &ToggleWholeWord,
            SearchOption::CaseSensitive => &ToggleCaseSensitive,
            SearchOption::IncludeIgnored => &ToggleIncludeIgnored,
            SearchOption::Regex => &ToggleRegex,
            SearchOption::Backwards => panic!("{self:?} is not a toggle action"),
        }
    }

    /// `source_id` keeps the buttons of the two search bars apart.
    pub(crate) fn as_button(
        self,
        active: SearchOptions,
        source_id: u32,
        focus_handle: &FocusHandle,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> IconButton {
        let action = self.to_toggle_action();
        let label = self.label();
        let focus_handle = focus_handle.clone();

        IconButton::new((label, source_id), self.icon())
            .on_click(on_click)
            .shape(IconButtonShape::Square)
            .toggle_state(active.contains(self.as_options()))
            .tooltip(move |_window, cx| Tooltip::for_action_in(label, action, &focus_handle, cx))
    }
}

impl SearchOptions {
    pub(crate) fn from_query(query: &SearchQuery) -> SearchOptions {
        let mut options = SearchOptions::NONE;
        options.set(SearchOptions::WHOLE_WORD, query.whole_word());
        options.set(SearchOptions::CASE_SENSITIVE, query.case_sensitive());
        options.set(SearchOptions::INCLUDE_IGNORED, query.include_ignored());
        options.set(SearchOptions::REGEX, query.is_regex());
        options
    }

    /// Inverse of [`SearchOptions::from_query`].
    pub(crate) fn build_query(
        self,
        query: impl Into<String>,
        files_to_include: PathMatcher,
        files_to_exclude: PathMatcher,
        match_full_paths: bool,
        buffers: Option<Vec<Entity<language::Buffer>>>,
    ) -> Result<SearchQuery, Exception> {
        if self.contains(SearchOptions::REGEX) {
            SearchQuery::regex(
                query,
                self.contains(SearchOptions::WHOLE_WORD),
                self.contains(SearchOptions::CASE_SENSITIVE),
                self.contains(SearchOptions::INCLUDE_IGNORED),
                files_to_include,
                files_to_exclude,
                match_full_paths,
                buffers,
            )
        } else {
            SearchQuery::text(
                query,
                self.contains(SearchOptions::WHOLE_WORD),
                self.contains(SearchOptions::CASE_SENSITIVE),
                self.contains(SearchOptions::INCLUDE_IGNORED),
                files_to_include,
                files_to_exclude,
                match_full_paths,
                buffers,
            )
        }
    }
}
