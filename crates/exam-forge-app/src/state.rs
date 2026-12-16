//! GUI-independent app state: which screen is shown and what the user can do
//! from the home screen.

/// Human-readable app name, used for the window title and headings.
pub const APP_NAME: &str = "Exam Forge";

/// One-line description shown under the app name on the home screen.
pub const APP_TAGLINE: &str = "Turn exam files into interactive practice exams — fully offline.";

/// App version, taken from the crate version at compile time.
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// An action the user can start from the home screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HomeAction {
    /// Browse the exams stored in the local library.
    BrowseExams,
    /// Paste an AI reply containing an exam.
    PasteExam,
    /// Open an exam file from disk.
    OpenFile,
    /// Change app settings.
    Settings,
    /// Show information about the app.
    About,
}

impl HomeAction {
    /// All home actions, in the order they are shown on the home screen.
    pub const ALL: [HomeAction; 5] = [
        HomeAction::BrowseExams,
        HomeAction::PasteExam,
        HomeAction::OpenFile,
        HomeAction::Settings,
        HomeAction::About,
    ];

    /// Short button label.
    pub fn label(self) -> &'static str {
        match self {
            HomeAction::BrowseExams => "Browse exams",
            HomeAction::PasteExam => "Paste exam",
            HomeAction::OpenFile => "Open file…",
            HomeAction::Settings => "Settings",
            HomeAction::About => "About",
        }
    }

    /// One-line description, shown as a tooltip.
    pub fn description(self) -> &'static str {
        match self {
            HomeAction::BrowseExams => "See the exams saved in your local library.",
            HomeAction::PasteExam => "Paste an AI reply that contains an exam and import it.",
            HomeAction::OpenFile => "Import an exam from a .md, .zip or .pdf file.",
            HomeAction::Settings => "Change how Exam Forge looks and behaves.",
            HomeAction::About => "Version and information about Exam Forge.",
        }
    }
}

/// The screen currently shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Screen {
    /// The home screen with one button per [`HomeAction`].
    #[default]
    Home,
    /// A screen that is not built yet, opened from a home action.
    Placeholder(HomeAction),
}

/// Navigation state of the app.
#[derive(Debug, Default)]
pub struct AppState {
    screen: Screen,
}

impl AppState {
    /// The screen currently shown.
    pub fn screen(&self) -> Screen {
        self.screen
    }

    /// Open the screen for a home action.
    pub fn activate(&mut self, action: HomeAction) {
        self.screen = Screen::Placeholder(action);
    }

    /// Return to the home screen.
    pub fn go_home(&mut self) {
        self.screen = Screen::Home;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    /// Position of each action in [`HomeAction::ALL`]. The match has no
    /// wildcard, so adding a variant fails to compile until it is listed
    /// here. When you add it here, add it to `ALL` too: the test below only
    /// checks the actions that `ALL` already lists.
    fn index(action: HomeAction) -> usize {
        match action {
            HomeAction::BrowseExams => 0,
            HomeAction::PasteExam => 1,
            HomeAction::OpenFile => 2,
            HomeAction::Settings => 3,
            HomeAction::About => 4,
        }
    }

    #[test]
    fn all_actions_are_unique_with_labels_and_descriptions() {
        let labels: HashSet<_> = HomeAction::ALL.iter().map(|a| a.label()).collect();
        assert_eq!(labels.len(), HomeAction::ALL.len());

        let descriptions: HashSet<_> = HomeAction::ALL.iter().map(|a| a.description()).collect();
        assert_eq!(descriptions.len(), HomeAction::ALL.len());

        for action in HomeAction::ALL {
            assert!(!action.label().trim().is_empty(), "{action:?} label");
            assert!(
                !action.description().trim().is_empty(),
                "{action:?} description"
            );
        }
    }

    #[test]
    fn all_lists_every_action_in_home_screen_order() {
        for action in HomeAction::ALL {
            assert_eq!(
                HomeAction::ALL[index(action)],
                action,
                "{action:?} is missing or out of order in ALL"
            );
        }
    }

    #[test]
    fn default_screen_is_home() {
        assert_eq!(AppState::default().screen(), Screen::Home);
        assert_eq!(Screen::default(), Screen::Home);
    }

    #[test]
    fn activate_opens_placeholder_and_go_home_returns() {
        for action in HomeAction::ALL {
            let mut state = AppState::default();
            state.activate(action);
            assert_eq!(state.screen(), Screen::Placeholder(action));
            state.go_home();
            assert_eq!(state.screen(), Screen::Home);
        }
    }

    #[test]
    fn version_is_set() {
        assert!(!APP_VERSION.is_empty());
    }
}
