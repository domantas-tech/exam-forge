//! Exam Forge desktop app.
//!
//! The app is split into two layers:
//!
//! - [`state`] holds the navigation state and the home-screen actions. It has
//!   no GUI dependencies, so it can be unit-tested directly.
//! - [`ui`] draws that state with egui/eframe.
//!
//! The app works fully offline: it never makes network calls.

pub mod state;
pub mod ui;
