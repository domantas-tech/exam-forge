//! egui/eframe rendering of the app state.

use eframe::egui;

use crate::state::{APP_NAME, APP_TAGLINE, APP_VERSION, AppState, HomeAction, Screen};

/// Minimum size of the big buttons on the home screen.
const HOME_BUTTON_SIZE: egui::Vec2 = egui::vec2(240.0, 40.0);

/// The eframe application.
#[derive(Debug, Default)]
pub struct ExamForgeApp {
    state: AppState,
}

impl ExamForgeApp {
    /// Create the app. Called once by eframe before the first frame.
    pub fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        Self::default()
    }

    fn home_ui(&mut self, ui: &mut egui::Ui) {
        ui.vertical_centered(|ui| {
            ui.add_space(32.0);
            ui.heading(egui::RichText::new(APP_NAME).size(32.0).strong());
            ui.add_space(4.0);
            ui.weak(APP_TAGLINE);
            ui.add_space(24.0);

            for action in HomeAction::ALL {
                let button = egui::Button::new(egui::RichText::new(action.label()).size(18.0))
                    .min_size(HOME_BUTTON_SIZE);
                if ui.add(button).on_hover_text(action.description()).clicked() {
                    self.state.activate(action);
                }
                ui.add_space(8.0);
            }

            ui.add_space(16.0);
            ui.small(format!("Version {APP_VERSION}"));
        });
    }

    fn placeholder_ui(&mut self, ui: &mut egui::Ui, action: HomeAction) {
        ui.vertical_centered(|ui| {
            ui.add_space(32.0);
            ui.heading(action.label());
            ui.add_space(12.0);

            if action == HomeAction::About {
                ui.label(egui::RichText::new(APP_NAME).strong());
                ui.label(format!("Version {APP_VERSION}"));
                ui.label("Works fully offline.");
                ui.add_space(12.0);
            }

            ui.label("Coming soon — this screen is not built yet.");
            ui.add_space(16.0);

            if ui.button("← Back").clicked() {
                self.state.go_home();
            }
        });
    }
}

impl eframe::App for ExamForgeApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default_margins().show(ui, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| match self.state.screen() {
                    Screen::Home => self.home_ui(ui),
                    Screen::Placeholder(action) => self.placeholder_ui(ui, action),
                });
        });
    }
}
