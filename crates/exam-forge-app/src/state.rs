//! GUI-independent app state: which screen is shown, which side-menu entry
//! is active, and the running practice session.

use crate::library::ExamId;
use crate::practice::PracticeSession;
use crate::review::{Attempt, Review};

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
    /// Cropping one of an exam's pictures from a PDF.
    CropPicture(ExamId),
    /// Comparing an exam's questions with the source PDF.
    Compare(ExamId),
    /// A running practice session.
    Practice,
    /// The score of a finished attempt.
    Results,
    /// Looking back at one question of that attempt.
    Review,
    /// Adding an exam.
    Import,
    Settings,
    About,
    /// The library could not be opened.
    StorageError,
}

/// A way of leaving a running practice session that waits for the user to
/// confirm it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PendingLeave {
    /// Open this side-menu entry. The session's answers are lost.
    Navigate(NavItem),
    /// Stop before the last question and show the score.
    EndPractice,
}

/// Navigation state of the app.
#[derive(Debug, Default)]
pub struct AppState {
    screen: Screen,
    practice: Option<PracticeSession>,
    /// The finished attempt on the results and review screens.
    review: Option<Review>,
    pending_leave: Option<PendingLeave>,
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
            | Screen::CropPicture(_)
            | Screen::Compare(_)
            | Screen::Practice
            | Screen::Results
            | Screen::Review
            | Screen::StorageError => NavItem::Library,
            Screen::Import => NavItem::Import,
            Screen::Settings => NavItem::Settings,
            Screen::About => NavItem::About,
        }
    }

    /// Shows `screen`, dropping any unconfirmed request to leave practice.
    fn set_screen(&mut self, screen: Screen) {
        self.pending_leave = None;
        self.screen = screen;
    }

    /// Forgets the practice session and the attempt being looked at.
    fn drop_session(&mut self) {
        self.practice = None;
        self.review = None;
    }

    /// Opens a side-menu entry. Any practice session is dropped.
    pub fn navigate(&mut self, item: NavItem) {
        self.drop_session();
        self.set_screen(item.screen());
    }

    /// The user clicked a side-menu entry.
    ///
    /// During practice, "Library" is already the active entry, so clicking
    /// it does nothing. Another entry asks for confirmation first when the
    /// session has answers that would be lost; without answers it opens
    /// right away. On every other screen the entry opens right away.
    pub fn request_navigate(&mut self, item: NavItem) {
        if self.screen != Screen::Practice {
            self.navigate(item);
            return;
        }
        if item == NavItem::Library {
            return;
        }
        if self
            .practice
            .as_ref()
            .is_some_and(PracticeSession::has_answers)
        {
            self.pending_leave = Some(PendingLeave::Navigate(item));
        } else {
            self.navigate(item);
        }
    }

    /// The user clicked "End now" during practice: ask for confirmation
    /// before showing the score.
    pub fn request_end_practice(&mut self) {
        if self.screen == Screen::Practice && self.practice.is_some() {
            self.pending_leave = Some(PendingLeave::EndPractice);
        }
    }

    /// The request to leave practice that waits for confirmation, if any.
    pub fn pending_leave(&self) -> Option<PendingLeave> {
        self.pending_leave
    }

    /// Carries out the pending request to leave practice.
    pub fn confirm_leave(&mut self) {
        match self.pending_leave.take() {
            Some(PendingLeave::Navigate(item)) => self.navigate(item),
            Some(PendingLeave::EndPractice) => self.finish_practice(),
            None => {}
        }
    }

    /// Stays in practice.
    pub fn cancel_leave(&mut self) {
        self.pending_leave = None;
    }

    /// Shows the details of an exam. Any practice session is dropped.
    pub fn open_exam(&mut self, id: ExamId) {
        self.drop_session();
        self.set_screen(Screen::ExamDetail(id));
    }

    /// Shows the crop tool for an exam's picture.
    pub fn open_crop(&mut self, id: ExamId) {
        self.drop_session();
        self.set_screen(Screen::CropPicture(id));
    }

    /// Shows the compare screen of an exam.
    pub fn open_compare(&mut self, id: ExamId) {
        self.drop_session();
        self.set_screen(Screen::Compare(id));
    }

    /// Starts a practice session.
    pub fn start_practice(&mut self, session: PracticeSession) {
        self.practice = Some(session);
        self.review = None;
        self.set_screen(Screen::Practice);
    }

    /// Clears the answers of the current session and starts it again from
    /// the first question. Returns `false` (and does nothing) without a
    /// session.
    pub fn restart_practice(&mut self) -> bool {
        let Some(session) = self.practice.as_mut() else {
            return false;
        };
        session.restart();
        self.review = None;
        self.set_screen(Screen::Practice);
        true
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
        if let Some(session) = &self.practice {
            self.show_attempt(Attempt::from_session(session));
        }
    }

    /// Shows the results of a finished attempt, however it was made.
    pub fn show_attempt(&mut self, attempt: Attempt) {
        self.review = Some(Review::new(attempt));
        self.set_screen(Screen::Results);
    }

    /// The finished attempt on the results and review screens.
    pub fn review(&self) -> Option<&Review> {
        self.review.as_ref()
    }

    pub fn review_mut(&mut self) -> Option<&mut Review> {
        self.review.as_mut()
    }

    /// Opens the review of the question at `index` of the finished attempt.
    /// Does nothing if the results do not show that question.
    pub fn open_review(&mut self, index: usize) {
        if self.review.as_mut().is_some_and(|r| r.open(index)) {
            self.set_screen(Screen::Review);
        }
    }

    /// Returns from a question's review to the results.
    pub fn back_to_results(&mut self) {
        if self.review.is_some() {
            self.set_screen(Screen::Results);
        }
    }

    /// Returns to the library list, dropping any practice session.
    pub fn back_to_library(&mut self) {
        self.drop_session();
        self.set_screen(Screen::Library);
    }

    /// Shows the storage error screen.
    pub fn storage_failed(&mut self) {
        self.drop_session();
        self.set_screen(Screen::StorageError);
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
        state.open_crop(3);
        assert_eq!(state.screen(), Screen::CropPicture(3));
        assert_eq!(state.active_nav(), NavItem::Library);
        state.open_compare(3);
        assert_eq!(state.screen(), Screen::Compare(3));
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
    fn review_and_back_keeps_the_results() {
        let mut state = AppState::default();
        state.open_review(0);
        state.back_to_results();
        assert_eq!(state.screen(), Screen::Library, "nothing to review");

        state.start_practice(session());
        state.practice_mut().unwrap().toggle('b');
        state.practice_mut().unwrap().check();
        state.finish_practice();
        let before = state.review().unwrap().attempt().clone();
        state.review_mut().unwrap().set_only_missed(true);

        state.open_review(0);
        assert_eq!(state.screen(), Screen::Results, "hidden by the switch");
        state.open_review(3);
        assert_eq!(state.screen(), Screen::Review);
        assert_eq!(state.active_nav(), NavItem::Library);
        assert_eq!(state.review().unwrap().current_index(), 3);

        state.back_to_results();
        assert_eq!(state.screen(), Screen::Results);
        assert!(state.practice().is_some(), "Retry still works");
        let review = state.review().unwrap();
        assert!(review.only_missed());
        assert_eq!(*review.attempt(), before);

        assert!(state.restart_practice());
        assert!(state.review().is_none());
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
    fn restart_practice_resets_in_place() {
        let mut state = AppState::default();
        assert!(!state.restart_practice(), "no session: nothing to restart");
        assert_eq!(state.screen(), Screen::Library);

        state.start_practice(session());
        let s = state.practice_mut().unwrap();
        s.toggle('b');
        assert!(s.check().is_some());
        assert!(s.go_next());
        state.finish_practice();
        assert_eq!(state.screen(), Screen::Results);

        assert!(state.restart_practice());
        assert_eq!(state.screen(), Screen::Practice);
        let s = state.practice().unwrap();
        assert_eq!(s.exam_id(), 7);
        assert_eq!(s.current_index(), 0);
        assert!(!s.has_answers());
        assert_eq!(s.score().overall.answered, 0);
    }

    #[test]
    fn library_entry_during_practice_does_nothing() {
        let mut state = AppState::default();
        state.start_practice(session());
        state.practice_mut().unwrap().toggle('b');
        state.request_navigate(NavItem::Library);
        assert_eq!(state.screen(), Screen::Practice);
        assert_eq!(state.pending_leave(), None);
        assert!(state.practice().unwrap().has_answers());
    }

    #[test]
    fn other_entry_without_answers_leaves_at_once() {
        let mut state = AppState::default();
        state.start_practice(session());
        state.request_navigate(NavItem::Settings);
        assert_eq!(state.screen(), Screen::Settings);
        assert!(state.practice().is_none());
    }

    #[test]
    fn other_entry_with_answers_asks_first() {
        let mut state = AppState::default();
        state.start_practice(session());
        state.practice_mut().unwrap().toggle('b');

        state.request_navigate(NavItem::About);
        assert_eq!(state.screen(), Screen::Practice);
        assert_eq!(
            state.pending_leave(),
            Some(PendingLeave::Navigate(NavItem::About))
        );
        state.cancel_leave();
        assert_eq!(state.pending_leave(), None);
        assert_eq!(state.screen(), Screen::Practice);
        assert!(state.practice().is_some());

        state.request_navigate(NavItem::About);
        state.confirm_leave();
        assert_eq!(state.screen(), Screen::About);
        assert_eq!(state.pending_leave(), None);
        assert!(state.practice().is_none());
    }

    #[test]
    fn end_now_asks_first() {
        let mut state = AppState::default();
        state.request_end_practice();
        assert_eq!(state.pending_leave(), None, "not practising");

        state.start_practice(session());
        state.request_end_practice();
        assert_eq!(state.pending_leave(), Some(PendingLeave::EndPractice));
        assert_eq!(state.screen(), Screen::Practice);
        state.cancel_leave();
        assert_eq!(state.screen(), Screen::Practice);

        state.request_end_practice();
        state.confirm_leave();
        assert_eq!(state.screen(), Screen::Results);
        assert!(state.practice().is_some());
        assert_eq!(state.pending_leave(), None);

        // Nothing pending: confirming does nothing.
        state.confirm_leave();
        assert_eq!(state.screen(), Screen::Results);
    }

    #[test]
    fn nav_outside_practice_opens_at_once() {
        let mut state = AppState::default();
        state.start_practice(session());
        state.finish_practice();
        state.request_navigate(NavItem::Library);
        assert_eq!(state.screen(), Screen::Library);
        assert!(state.practice().is_none());
    }

    #[test]
    fn changing_screen_drops_pending_leave() {
        let mut state = AppState::default();
        state.start_practice(session());
        state.request_end_practice();
        state.finish_practice();
        assert_eq!(state.pending_leave(), None);
    }

    #[test]
    fn version_is_set() {
        assert!(!APP_VERSION.is_empty());
    }
}
