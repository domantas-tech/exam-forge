//! A simulated exam: the first section of an exam, timed, without any
//! feedback until it is finished.
//!
//! Answers and scoring are those of [`PracticeSession`]. This module keeps
//! that session closed until the end, so nothing can ask it whether an
//! answer is right, and adds the clock.
//!
//! The clock never reads the time itself: callers pass in `now`, so tests do
//! not have to wait. This module has no GUI dependencies.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use crate::library::ExamId;
use crate::library::attempts::AttemptMode;
use crate::library::progress::Progress;
use crate::practice::PracticeSession;
use crate::progress::snapshot;

/// The remaining time stands out from here on.
const TIME_SHORT: Duration = Duration::from_secs(5 * 60);

const ONE_SECOND: Duration = Duration::from_secs(1);

/// One attempt at an exam.
#[derive(Debug, Clone)]
pub struct ExamSession {
    /// Its answers are locked when the exam is finished, not before.
    session: PracticeSession,
    limit: Option<Duration>,
    /// When the clock was last started.
    started: Instant,
    /// The time used before that, when the exam was left and continued.
    used_before: Duration,
    /// The time used, once the exam is finished.
    used: Option<Duration>,
}

impl ExamSession {
    /// Starts an exam over the first section, which is the "real" exam
    /// (TEMPLATE_SPEC §3.3). Returns `None` if that section has no
    /// questions.
    pub fn new(exam_id: ExamId, exam: &eff::Exam, now: Instant) -> Option<Self> {
        let session = PracticeSession::first_section(exam_id, exam)?;
        Some(Self::resumed(session, exam, Duration::ZERO, now))
    }

    /// Continues an exam that was left after `used`. `session` holds the
    /// first section with the answers so far, none of them checked.
    pub(crate) fn resumed(
        session: PracticeSession,
        exam: &eff::Exam,
        used: Duration,
        now: Instant,
    ) -> Self {
        ExamSession {
            session,
            limit: exam
                .time_limit_minutes
                .map(|minutes| Duration::from_secs(u64::from(minutes) * 60)),
            started: now,
            used_before: used,
            used: None,
        }
    }

    /// How far the exam got, to continue it later.
    pub fn progress(&self, now: Instant) -> Progress {
        snapshot(&self.session, AttemptMode::Exam, Some(self.elapsed(now)))
    }

    pub fn exam_id(&self) -> ExamId {
        self.session.exam_id()
    }

    /// Clears every answer and starts the clock again.
    pub fn restart(&mut self, now: Instant) {
        self.session.restart();
        self.started = now;
        self.used_before = Duration::ZERO;
        self.used = None;
    }

    pub fn title(&self) -> &str {
        self.session.title()
    }

    /// Number of questions (at least 1).
    pub fn len(&self) -> usize {
        self.session.len()
    }

    /// Always `false`: an exam has at least one question.
    pub fn is_empty(&self) -> bool {
        self.session.is_empty()
    }

    /// 0-based index of the current question.
    pub fn current_index(&self) -> usize {
        self.session.current_index()
    }

    pub fn current_question(&self) -> &eff::Question {
        self.session.current_question()
    }

    /// Options picked for the current question.
    pub fn selection(&self) -> &BTreeSet<char> {
        self.session.selection()
    }

    /// Goes to the question at `index`. Ignored if there is none.
    pub fn go_to(&mut self, index: usize) {
        self.session.go_to(index);
    }

    /// Picks or unpicks an option of the current question, as in practice.
    /// Ignored once the exam is finished.
    pub fn toggle(&mut self, letter: char) {
        if self.used.is_none() {
            self.session.toggle(letter);
        }
    }

    /// Whether the question at `index` has as many options picked as it
    /// asks for. With fewer it counts as unanswered.
    pub fn is_answered(&self, index: usize) -> bool {
        self.session.is_complete(index)
    }

    /// Number of questions that would earn nothing for lack of an answer.
    pub fn unanswered(&self) -> usize {
        (0..self.len()).filter(|i| !self.is_answered(*i)).count()
    }

    /// Ends the exam and locks the answers. Does nothing if it already
    /// ended.
    pub fn finish(&mut self, now: Instant) {
        if self.used.is_none() {
            self.used = Some(self.elapsed(now));
            self.session.check_all();
        }
    }

    /// The scored session, or `None` while the exam is still running.
    pub fn finished(&self) -> Option<&PracticeSession> {
        self.used.map(|_| &self.session)
    }

    pub fn limit(&self) -> Option<Duration> {
        self.limit
    }

    /// The time used so far, or in total once finished. Never more than the
    /// time limit.
    pub fn elapsed(&self, now: Instant) -> Duration {
        self.used.unwrap_or_else(|| {
            let elapsed = self
                .used_before
                .saturating_add(now.saturating_duration_since(self.started));
            self.limit.map_or(elapsed, |limit| elapsed.min(limit))
        })
    }

    /// What the results say besides the score.
    pub fn result_notes(&self, now: Instant) -> Vec<String> {
        let used = format_time(self.elapsed(now));
        let mut notes = Vec::new();
        if self.time_is_up(now) {
            notes.push("The time ran out, so the exam ended.".to_string());
        }
        notes.push(match self.limit {
            Some(limit) => format!("Time used: {used} of {}", format_time(limit)),
            None => format!("Time used: {used}"),
        });
        notes
    }

    /// The time left, or `None` without a time limit.
    pub fn remaining(&self, now: Instant) -> Option<Duration> {
        self.limit
            .map(|limit| limit.saturating_sub(self.elapsed(now)))
    }

    pub fn time_is_up(&self, now: Instant) -> bool {
        self.remaining(now) == Some(Duration::ZERO)
    }

    /// Whether the last five minutes have begun.
    pub fn time_is_short(&self, now: Instant) -> bool {
        self.remaining(now).is_some_and(|left| left <= TIME_SHORT)
    }

    /// The clock to show: the time left, or the time used without a limit.
    pub fn clock(&self, now: Instant) -> String {
        match self.remaining(now) {
            // Rounded up, so 0:00 means that the time really is up.
            Some(left) => {
                let part = Duration::from_secs(u64::from(left.subsec_nanos() > 0));
                format!("Time left {}", format_time(left + part))
            }
            None => format!("Time used {}", format_time(self.elapsed(now))),
        }
    }

    /// How long until [`Self::clock`] shows something else.
    pub fn next_tick(&self, now: Instant) -> Duration {
        let into_second = |time: Duration| Duration::from_nanos(time.subsec_nanos().into());
        match self.remaining(now) {
            Some(left) if left.subsec_nanos() > 0 => into_second(left),
            Some(_) => ONE_SECOND,
            None => ONE_SECOND - into_second(self.elapsed(now)),
        }
    }
}

/// "4:05" or "1:04:05". Fractions of a second are dropped.
pub fn format_time(time: Duration) -> String {
    let seconds = time.as_secs();
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::practice::QuestionResult;

    /// Main section: questions 5, 6 (two answers), 14, 23, 29; right answers
    /// b, ae, b, d, a. 60 minutes, pass mark 65 %.
    const CTFL: &str = include_str!("../../../docs/examples/istqb-ctfl-sample-a-excerpt.md");

    fn parsed(text: &str) -> eff::Exam {
        let outcome = eff::parse_eff(text);
        assert!(outcome.is_ok(), "{:?}", outcome.diagnostics);
        outcome.exam.unwrap()
    }

    fn start() -> (ExamSession, Instant) {
        let now = Instant::now();
        (ExamSession::new(1, &parsed(CTFL), now).unwrap(), now)
    }

    fn without_limit() -> (ExamSession, Instant) {
        let now = Instant::now();
        let mut exam = parsed(CTFL);
        exam.time_limit_minutes = None;
        (ExamSession::new(1, &exam, now).unwrap(), now)
    }

    fn secs(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    fn answer(exam: &mut ExamSession, index: usize, letters: &str) {
        exam.go_to(index);
        letters.chars().for_each(|l| exam.toggle(l));
    }

    #[test]
    fn only_the_first_section_is_asked_and_scored() {
        let (mut exam, now) = start();
        assert_eq!(exam.len(), 5);
        for (i, letters) in ["b", "ae", "b", "d", "a"].into_iter().enumerate() {
            answer(&mut exam, i, letters);
        }
        exam.go_to(5);
        assert_eq!(exam.current_index(), 4, "there is no sixth question");
        assert_eq!(exam.unanswered(), 0);
        exam.finish(now);
        let score = exam.finished().unwrap().score();
        assert_eq!(score.main.tally.earned_points, 5);
        assert_eq!(score.main.tally.total_points, 5);
        assert!(score.additional.is_empty());
        assert_eq!(score.passed, Some(true));
    }

    #[test]
    fn an_empty_first_section_is_no_exam() {
        let mut exam = parsed(CTFL);
        exam.sections[0].questions.clear();
        assert!(ExamSession::new(1, &exam, Instant::now()).is_none());
        exam.sections.clear();
        assert!(ExamSession::new(1, &exam, Instant::now()).is_none());
    }

    #[test]
    fn answers_can_be_changed_until_the_end() {
        let (mut exam, now) = start();
        answer(&mut exam, 0, "a"); // wrong
        answer(&mut exam, 1, "ab"); // wrong
        answer(&mut exam, 0, "b"); // changed to the right one
        answer(&mut exam, 1, "be"); // b off, e on: now a and e
        exam.finish(now);
        let session = exam.finished().unwrap();
        assert!(session.is_correct(0));
        assert!(session.is_correct(1));

        // Finished: nothing changes any more, not even unanswered questions.
        answer(&mut exam, 0, "a");
        answer(&mut exam, 2, "b");
        let session = exam.finished().unwrap();
        assert!(session.is_correct(0));
        assert_eq!(session.result(2), Some(QuestionResult::Unanswered));
        assert!(!exam.is_answered(2));
    }

    #[test]
    fn unanswered_questions_earn_nothing() {
        let (mut exam, now) = start();
        assert_eq!(exam.unanswered(), 5);
        answer(&mut exam, 0, "b");
        answer(&mut exam, 1, "a"); // one of two options
        assert!(exam.is_answered(0));
        assert!(!exam.is_answered(1));
        assert_eq!(exam.unanswered(), 4);
        exam.finish(now);
        let session = exam.finished().unwrap();
        assert_eq!(session.result(1), Some(QuestionResult::Unanswered));
        let tally = session.score().main.tally;
        assert_eq!(tally.earned_points, 1);
        assert_eq!(tally.answered, 1);
        assert_eq!(session.score().passed, Some(false));
    }

    #[test]
    fn nothing_is_scored_before_the_end() {
        let (mut exam, now) = start();
        answer(&mut exam, 0, "b");
        assert!(exam.finished().is_none());
        // The session inside has nothing to tell either.
        assert_eq!(exam.session.result(0), Some(QuestionResult::Unanswered));
        assert!(!exam.session.is_checked());
        exam.finish(now);
        assert!(exam.finished().is_some());
    }

    #[test]
    fn the_time_runs_out() {
        let (mut exam, now) = start();
        assert_eq!(exam.clock(now), "Time left 1:00:00");
        assert!(!exam.time_is_up(now + secs(3599)));
        assert_eq!(exam.clock(now + secs(3599)), "Time left 0:01");
        assert!(exam.time_is_up(now + secs(3600)));
        assert_eq!(exam.clock(now + secs(3600)), "Time left 0:00");

        // Noticed late, for example after the computer slept.
        let late = now + secs(5000);
        assert!(exam.time_is_up(late));
        exam.finish(late);
        assert_eq!(exam.elapsed(late), secs(3600));
    }

    #[test]
    fn the_last_five_minutes_stand_out() {
        let (exam, now) = start();
        assert!(!exam.time_is_short(now + secs(55 * 60 - 1)));
        assert!(exam.time_is_short(now + secs(55 * 60)));
    }

    #[test]
    fn without_a_time_limit_the_clock_counts_up() {
        let (mut exam, now) = without_limit();
        assert_eq!(exam.clock(now), "Time used 0:00");
        let later = now + secs(100 * 3600 + 65);
        assert_eq!(exam.clock(later), "Time used 100:01:05");
        assert_eq!(exam.remaining(later), None);
        assert!(!exam.time_is_up(later));
        assert!(!exam.time_is_short(later));
        exam.finish(later);
        assert_eq!(exam.elapsed(later + secs(9)), secs(100 * 3600 + 65));
    }

    #[test]
    fn without_a_pass_mark_there_is_no_verdict() {
        let now = Instant::now();
        let mut exam = parsed(CTFL);
        exam.pass_percent = None;
        let mut exam = ExamSession::new(1, &exam, now).unwrap();
        answer(&mut exam, 0, "b");
        exam.finish(now);
        let score = exam.finished().unwrap().score();
        assert_eq!(score.passed, None);
        assert_eq!(score.main.tally.percent(), 20);
    }

    #[test]
    fn the_clock_changes_exactly_at_the_next_tick() {
        let nano = Duration::from_nanos(1);
        for (exam, now) in [start(), without_limit()] {
            for passed in [0, 1, 400, 999, 1000, 61_250] {
                let at = now + Duration::from_millis(passed);
                let next = at + exam.next_tick(at);
                assert!(next > at);
                // The time left is rounded up, so a whole second shows until
                // just after the tick.
                assert_ne!(exam.clock(at), exam.clock(next + nano));
                assert!(exam.next_tick(at) <= ONE_SECOND);
            }
        }
    }

    #[test]
    fn restart_clears_answers_and_clock() {
        let (mut exam, now) = start();
        answer(&mut exam, 0, "b");
        exam.finish(now + secs(10));
        exam.restart(now + secs(20));
        assert!(exam.finished().is_none());
        assert_eq!(exam.unanswered(), 5);
        assert_eq!(exam.remaining(now + secs(21)), Some(secs(3599)));
    }

    #[test]
    fn times_are_formatted() {
        assert_eq!(format_time(Duration::ZERO), "0:00");
        assert_eq!(format_time(Duration::from_millis(65_900)), "1:05");
        assert_eq!(format_time(secs(3600)), "1:00:00");
    }
}
