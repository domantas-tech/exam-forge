//! Exam Forge desktop app.
//!
//! The app is split into layers:
//!
//! - [`library`] stores exams in a local SQLite database, with the built-in
//!   ISTQB CTFL excerpt always listed first.
//! - [`compare`] finds questions worth checking against the source and fixes
//!   their text.
//! - [`history`] turns finished sessions into attempts for the library.
//! - [`exam_mode`] simulates the real exam on top of [`practice`]: timed, and
//!   without feedback until the end.
//! - [`import`] checks a pasted reply or an exam file before it is saved.
//! - [`pdf`] draws the pages of a source PDF.
//! - [`pictures`] lists an exam's pictures and crops them from a page.
//! - [`practice`] runs a practice session: one question at a time, instant
//!   feedback and a score at the end.
//! - [`progress`] continues an unfinished practice or exam.
//! - [`review`] looks back at a finished attempt, question by question.
//! - [`state`] holds the navigation state: the side-menu entry, the screen
//!   shown and the running practice session or exam.
//! - [`ui`] draws that state with egui/eframe.
//!
//! Everything except [`ui`] has no GUI dependencies, so it can be
//! unit-tested directly. The app works fully offline: it never makes
//! network calls.

pub mod compare;
pub mod exam_mode;
pub mod history;
pub mod import;
pub mod library;
pub mod pdf;
pub mod pdf_text;
pub mod pictures;
pub mod practice;
pub mod progress;
pub mod review;
pub mod state;
pub mod ui;
