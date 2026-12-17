//! GUI-independent app state: which screen is shown, which side-menu entry
//! is active, and the running practice session.

use crate::library::ExamId;
use crate::practice::PracticeSession;

/// Human-readable app name, used for the window title and headings.
pub const APP_NAME: &str = "Exam Forge";

/// One-line description of the app.
pub const APP_TAGLINE: &str = "Turn exam files into interactive practice exams — fully offline.";

/// App version, taken from the crate version at compile time.
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// An entry in the side menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavItem {
    /// The exams stored in the local library.
    Library,
    /// Add an exam by pasting an AI reply or opening a file.
    Import,
    /// App settings.
    Settings,
    /// Information about the app.
    About,
}

impl NavItem {
    /// All side-menu entries, in the order they are shown.
    pub const ALL: [NavItem; 4] = [
        NavItem::Library,
        NavItem::Import,
        NavItem::Settings,
        NavItem::About,
    ];

    /// Short menu label.
    pub fn label(self) -> &'static str {
        match self {
            NavItem::Library => "Library",
            NavItem::Import => "Import",
            NavItem::Settings => "Settings",
            NavItem::About => "About",
        }
    }

    /// One-line description, shown as a tooltip.
    pub fn description(self) -> &'static str {
        match self {
            NavItem::Library => "The exams saved in your local library.",
            NavItem::Import => "Add an exam by pasting an AI reply or opening a file.",
            NavItem::Settings => "Change how Exam Forge looks and behaves.",
            NavItem::About => "Version and information about Exam Forge.",
        }
    }

    /// The screen this entry opens.
    fn screen(self) -> Screen {
        match self {
            NavItem::Library => Screen::Library,
            NavItem::Import => Screen::Import,
            NavItem::Settings => Screen::Settings,
            NavItem::About => Screen::About,
        }
    }
}

/// The screen currently shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Screen {
    /// The list of exams in the library.
    #[default]
    Library,
    /// Details of one exam, with "Start practice".
    ExamDetail(ExamId),
    /// A running practice session.
    Practice,
    /// The score of the last practice session.
    Results,
    /// Adding an exam.
    Import,
    Settings,
    About,
    /// The library could not be opened.
    StorageError,
}

/// Navigation state of the app.
#[derive(Debug, Default)]
pub struct AppState {
    screen: Screen,
    practice: Option<PracticeSession>,
}

impl AppState {
    /// The screen currently shown.
    pub fn screen(&self) -> Screen {
        self.screen
    }

    /// The side-menu entry to highlight for the current screen.
    pub fn active_nav(&self) -> NavItem {
        match self.screen {
            Screen::Library
            | Screen::ExamDetail(_)
            | Screen::Practice
            | Screen::Results
            | Screen::StorageError => NavItem::Library,
            Screen::Import => NavItem::Import,
            Screen::Settings => NavItem::Settings,
            Screen::About => NavItem::About,
        }
    }

    /// Opens a side-menu entry. Any practice session is dropped.
    pub fn navigate(&mut self, item: NavItem) {
        self.practice = None;
        self.screen = item.screen();
    }

    /// Shows the details of an exam. Any practice session is dropped.
    pub fn open_exam(&mut self, id: ExamId) {
        self.practice = None;
        self.screen = Screen::ExamDetail(id);
    }

    /// Starts a practice session.
    pub fn start_practice(&mut self, session: PracticeSession) {
        self.practice = Some(session);
        self.screen = Screen::Practice;
    }

    /// The running (or just finished) practice session.
    pub fn practice(&self) -> Option<&PracticeSession> {
        self.practice.as_ref()
    }

    pub fn practice_mut(&mut self) -> Option<&mut PracticeSession> {
        self.practice.as_mut()
    }

    /// Ends the practice session and shows its score. The session is kept
    /// for the results screen. Does nothing without a session.
    pub fn finish_practice(&mut self) {
        if self.practice.is_some() {
            self.screen = Screen::Results;
        }
    }

    /// Returns to the library list, dropping any practice session.
    pub fn back_to_library(&mut self) {
        self.practice = None;
        self.screen = Screen::Library;
    }

    /// Shows the storage error screen.
    pub fn storage_failed(&mut self) {
        self.practice = None;
        self.screen = Screen::StorageError;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    const CTFL: &str = include_str!("../../../docs/examples/istqb-ctfl-sample-a-excerpt.md");

    fn session() -> PracticeSession {
        let exam = eff::parse_eff(CTFL).exam.unwrap();
        PracticeSession::new(7, &exam).unwrap()
    }

    /// Position of each entry in [`NavItem::ALL`]. The match has no
    /// wildcard, so adding a variant fails to compile until it is listed
    /// here. When you add it here, add it to `ALL` too: the test below only
    /// checks the entries that `ALL` already lists.
    fn index(item: NavItem) -> usize {
        match item {
            NavItem::Library => 0,
            NavItem::Import => 1,
            NavItem::Settings => 2,
            NavItem::About => 3,
        }
    }

    #[test]
    fn all_items_are_unique_with_labels_and_descriptions() {
        let n = NavItem::ALL.len();
        let labels: HashSet<_> = NavItem::ALL.iter().map(|a| a.label()).collect();
        let descriptions: HashSet<_> = NavItem::ALL.iter().map(|a| a.description()).collect();
        assert_eq!(labels.len(), n);
        assert_eq!(descriptions.len(), n);

        for item in NavItem::ALL {
            assert!(!item.label().trim().is_empty(), "{item:?} label");
            assert!(
                !item.description().trim().is_empty(),
                "{item:?} description"
            );
        }
    }

    #[test]
    fn all_lists_every_item_in_menu_order() {
        for item in NavItem::ALL {
            assert_eq!(
                NavItem::ALL[index(item)],
                item,
                "{item:?} is missing or out of order in ALL"
            );
        }
    }

    #[test]
    fn defaults_to_library() {
        let state = AppState::default();
        assert_eq!(state.screen(), Screen::Library);
        assert_eq!(Screen::default(), Screen::Library);
        assert_eq!(state.active_nav(), NavItem::Library);
        assert!(state.practice().is_none());
    }

    #[test]
    fn navigate_opens_each_item() {
        for item in NavItem::ALL {
            let mut state = AppState::default();
            state.navigate(item);
            assert_eq!(state.active_nav(), item);
        }
        let mut state = AppState::default();
        state.navigate(NavItem::Settings);
        assert_eq!(state.screen(), Screen::Settings);
        state.navigate(NavItem::Library);
        assert_eq!(state.screen(), Screen::Library);
    }

    #[test]
    fn open_exam_keeps_library_active() {
        let mut state = AppState::default();
        state.open_exam(3);
        assert_eq!(state.screen(), Screen::ExamDetail(3));
        assert_eq!(state.active_nav(), NavItem::Library);
    }

    #[test]
    fn start_and_finish_practice() {
        let mut state = AppState::default();
        state.finish_practice();
        assert_eq!(state.screen(), Screen::Library, "no session: no results");

        state.open_exam(7);
        state.start_practice(session());
        assert_eq!(state.screen(), Screen::Practice);
        assert_eq!(state.active_nav(), NavItem::Library);
        assert!(state.practice_mut().unwrap().go_next());
        assert_eq!(state.practice().unwrap().current_index(), 1);

        state.finish_practice();
        assert_eq!(state.screen(), Screen::Results);
        assert_eq!(state.active_nav(), NavItem::Library);
        assert_eq!(state.practice().unwrap().exam_id(), 7);
    }

    #[test]
    fn navigate_drops_session() {
        let mut state = AppState::default();
        state.start_practice(session());
        state.navigate(NavItem::About);
        assert_eq!(state.screen(), Screen::About);
        assert!(state.practice().is_none());
    }

    #[test]
    fn back_to_library_clears_session() {
        let mut state = AppState::default();
        state.start_practice(session());
        state.finish_practice();
        state.back_to_library();
        assert_eq!(state.screen(), Screen::Library);
        assert!(state.practice().is_none());
    }

    #[test]
    fn storage_failed_shows_error_under_library() {
        let mut state = AppState::default();
        state.start_practice(session());
        state.storage_failed();
        assert_eq!(state.screen(), Screen::StorageError);
        assert_eq!(state.active_nav(), NavItem::Library);
        assert!(state.practice().is_none());
    }

    #[test]
    fn version_is_set() {
        assert!(!APP_VERSION.is_empty());
    }
}
