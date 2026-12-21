// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! Runs a script in the background, while the application shows its output.

use std::{
    any::Any,
    collections::VecDeque,
    panic::{AssertUnwindSafe, catch_unwind},
    rc::Rc,
    sync::Arc,
    thread,
    time::Duration,
};

use labman_core::{
    Cancel, DeviceEntry, DeviceState, Instrument, InstrumentId, Manager, ParameterError, Value,
};
use labman_script::{Failure, Host, Problem};
use tokio::sync::watch;

use crate::{arrange::Collapsed, run::csv};

/// Older messages are dropped, a script may print without end.
const MAX_MESSAGES: usize = 1000;
/// Rows that are shown. All of them are kept for saving.
const SHOWN_ROWS: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Phase {
    /// Nothing has been run yet.
    #[default]
    Idle,
    Running,
    /// The user wants it to end.
    Stopping,
    /// What the script has registered with `on_stop` is running.
    CleaningUp,
    Done,
}

impl Phase {
    pub fn is_active(self) -> bool {
        matches!(self, Self::Running | Self::Stopping | Self::CleaningUp)
    }
}

/// What the user has to do before the script continues.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    pub text: String,
    /// Answered by pressing a key, otherwise by confirming.
    pub wants_key: bool,
}

/// The latest run of a script.
#[derive(Default)]
struct Run {
    phase: Phase,
    cancel: Cancel,
    source: Arc<str>,
    messages: VecDeque<String>,
    columns: Vec<String>,
    rows: Vec<Vec<String>>,
    saved_rows: usize,
    question: Option<Question>,
    /// The key, or empty if confirmed.
    answer: Option<String>,
    failures: Vec<Failure>,
}

/// The part of a run that is shown.
#[derive(Clone, PartialEq, Default)]
pub struct View {
    pub phase: Phase,
    pub source: Arc<str>,
    pub messages: Vec<String>,
    pub columns: Vec<String>,
    /// The last ones.
    pub rows: Vec<Vec<String>>,
    /// How many there really are.
    pub row_count: usize,
    pub unsaved_rows: bool,
    pub question: Option<Question>,
    pub failures: Vec<Failure>,
}

/// Runs one script at a time. Clones belong together.
#[derive(Clone)]
pub struct Runner {
    manager: Manager,
    drivers: Arc<[&'static str]>,
    collapsed: Collapsed,
    run: watch::Sender<Run>,
}

impl Runner {
    /// `drivers` are the ids of all drivers of the manager.
    pub fn new(
        manager: Manager,
        drivers: impl IntoIterator<Item = &'static str>,
        collapsed: Collapsed,
    ) -> Self {
        Self {
            manager,
            drivers: drivers.into_iter().collect(),
            collapsed,
            run: watch::Sender::default(),
        }
    }

    /// Does nothing if a script is still running.
    pub fn start(&self, source: &str, names: Vec<(String, InstrumentId)>) {
        let source: Arc<str> = source.into();
        let cancel = Cancel::default();
        let started = self.run.send_if_modified(|run| {
            if run.phase.is_active() {
                return false;
            }
            *run = Run {
                phase: Phase::Running,
                cancel: cancel.clone(),
                source: source.clone(),
                ..Run::default()
            };
            true
        });
        if !started {
            return;
        }
        let runner = self.clone();
        thread::spawn(move || {
            let run = runner.run.clone();
            let host = Rc::new(Background { runner, names });
            let result = catch_unwind(AssertUnwindSafe(|| {
                labman_script::run(&source, host, &cancel)
            }));
            let failures = result.unwrap_or_else(|panic| vec![crashed(&*panic)]);
            run.send_modify(|run| {
                run.phase = Phase::Done;
                run.question = None;
                run.failures = failures;
            });
        });
    }

    /// End the script. What it has registered with `on_stop` still runs.
    pub fn stop(&self) {
        self.cancel_in(Phase::Running, Phase::Stopping);
    }

    /// Also end what `on_stop` does.
    pub fn abort_cleanup(&self) {
        self.cancel_in(Phase::CleaningUp, Phase::CleaningUp);
    }

    /// Only if this is what it does, so that a request to stop the script does
    /// not hit the cleanup if the script has just ended.
    fn cancel_in(&self, phase: Phase, next: Phase) {
        self.run.send_if_modified(|run| {
            let matches = run.phase == phase;
            if matches {
                run.phase = next;
                run.cancel.cancel();
            }
            matches
        });
    }

    /// The user has done what the script asked for.
    pub fn confirm(&self) {
        self.answer(false, String::new());
    }

    /// The user has pressed a key. Ignored if the script does not wait for one.
    pub fn press_key(&self, key: String) {
        self.answer(true, key);
    }

    fn answer(&self, is_key: bool, answer: String) {
        self.run.send_if_modified(|run| {
            let matches = |question: &mut Question| question.wants_key == is_key;
            let answered = run.question.take_if(matches).is_some();
            if answered {
                run.answer = Some(answer);
            }
            answered
        });
    }

    pub fn is_active(&self) -> bool {
        self.run.borrow().phase.is_active()
    }

    pub fn has_unsaved_rows(&self) -> bool {
        self.run.borrow().has_unsaved_rows()
    }

    pub fn view(&self) -> View {
        self.run.borrow().view()
    }

    /// Returns when something in the view has changed since the last call with
    /// the same receiver, or when the script has ended.
    pub fn changes(&self) -> Changes {
        Changes(self.run.subscribe())
    }

    /// All records, and how many these are.
    pub fn csv(&self) -> (String, usize) {
        let run = self.run.borrow();
        let mut text = csv(run.columns.iter().cloned());
        for row in &run.rows {
            text += &csv(row.iter().cloned());
        }
        (text, run.rows.len())
    }

    /// The first `count` records have been written to a file.
    pub fn set_saved(&self, count: usize) {
        self.run.send_modify(|run| run.saved_rows = count);
    }
}

pub struct Changes(watch::Receiver<Run>);

impl Changes {
    /// Something has changed since the last call.
    pub async fn next(&mut self) {
        // Fails if the runner is gone, and then there are no more changes.
        if self.0.changed().await.is_err() {
            std::future::pending().await
        }
    }

    /// Wait until no script is running.
    pub async fn finished(&mut self) {
        let _ = self.0.wait_for(|run| !run.phase.is_active()).await;
    }
}

impl Run {
    fn has_unsaved_rows(&self) -> bool {
        self.rows.len() > self.saved_rows
    }

    fn view(&self) -> View {
        View {
            phase: self.phase,
            source: self.source.clone(),
            messages: self.messages.iter().cloned().collect(),
            columns: self.columns.clone(),
            rows: self.rows[self.rows.len().saturating_sub(SHOWN_ROWS)..].to_vec(),
            row_count: self.rows.len(),
            unsaved_rows: self.has_unsaved_rows(),
            question: self.question.clone(),
            failures: self.failures.clone(),
        }
    }
}

fn crashed(panic: &(dyn Any + Send)) -> Failure {
    let reason = panic
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| panic.downcast_ref::<&str>().copied())
        .unwrap_or("unknown reason");
    // It is not known how far it got.
    Failure::Cleanup(Problem {
        message: format!("the application crashed while running the script: {reason}"),
        line: None,
    })
}

/// The surroundings of a script that was started in the application.
struct Background {
    runner: Runner,
    names: Vec<(String, InstrumentId)>,
}

impl Background {
    fn ask(&self, text: &str, wants_key: bool, cancel: &Cancel) -> Result<String, ParameterError> {
        let run = &self.runner.run;
        run.send_modify(|run| {
            run.answer = None;
            run.question = Some(Question {
                text: text.into(),
                wants_key,
            });
        });
        let result = cancel.wait_for(Duration::MAX, || run.borrow().answer.clone());
        run.send_modify(|run| run.question = None);
        result
    }
}

impl Host for Background {
    /// The same instruments as on the screen.
    fn devices(&self, driver: &str) -> Option<watch::Receiver<Vec<DeviceEntry>>> {
        let known = self.runner.drivers.contains(&driver);
        known.then(|| self.runner.manager.devices())
    }

    fn names(&self) -> Vec<(String, InstrumentId)> {
        self.names.clone()
    }

    fn print(&self, text: &str) {
        self.runner.run.send_modify(|run| {
            if run.messages.len() == MAX_MESSAGES {
                run.messages.pop_front();
            }
            run.messages.push_back(text.into());
        });
    }

    fn record(&self, row: &[(String, Value)]) -> Result<(), String> {
        self.runner.run.send_modify(|run| {
            if run.columns.is_empty() {
                run.columns = row.iter().map(|(name, _)| name.clone()).collect();
            }
            let values = row.iter().map(|(_, value)| value.to_string());
            run.rows.push(values.collect());
        });
        Ok(())
    }

    fn prompt(&self, text: &str, cancel: &Cancel) -> Result<(), ParameterError> {
        self.ask(text, false, cancel).map(drop)
    }

    fn wait_key(&self, text: &str, cancel: &Cancel) -> Result<String, ParameterError> {
        self.ask(text, true, cancel)
    }

    fn set_collapsed(&self, instrument: &Arc<dyn Instrument>, collapsed: bool) {
        let devices = self.runner.manager.devices();
        let devices = devices.borrow();
        // Nothing if it was unplugged in the meantime.
        let entry = devices.iter().find(
            |entry| matches!(&entry.state, DeviceState::Ready(i) if Arc::ptr_eq(i, instrument)),
        );
        if let Some(entry) = entry {
            self.runner.collapsed.set(&entry.candidate, collapsed);
        }
    }

    fn cleaning_up(&self) {
        self.runner
            .run
            .send_modify(|run| run.phase = Phase::CleaningUp);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    fn runner() -> Runner {
        let manager = Manager::start(Vec::new(), Vec::new());
        Runner::new(manager, ["fake"], Collapsed::default())
    }

    fn wait_until(runner: &Runner, condition: impl Fn(&View) -> bool) -> View {
        let start = Instant::now();
        loop {
            let view = runner.view();
            if condition(&view) {
                return view;
            }
            assert!(start.elapsed() < Duration::from_secs(10), "timeout");
            thread::sleep(Duration::from_millis(5));
        }
    }

    fn finish(runner: &Runner) -> View {
        wait_until(runner, |view| view.phase == Phase::Done)
    }

    #[test]
    fn collects_output() {
        let runner = runner();
        let source = r#"print("hello"); for i in 0..300 { record(#{ a: i, b: "x,y" }); }"#;
        runner.start(source, Vec::new());
        let view = finish(&runner);
        assert_eq!(view.failures, []);
        assert_eq!(view.messages, ["hello"]);
        assert_eq!(view.columns, ["time", "a", "b"]);
        assert_eq!((view.rows.len(), view.row_count), (SHOWN_ROWS, 300));
        assert_eq!(view.rows.last().unwrap()[1], "299");

        let (text, count) = runner.csv();
        assert_eq!((text.lines().count(), count), (301, 300));
        assert!(text.starts_with("time,a,b\n") && text.ends_with(",299,\"x,y\"\n"));
        assert!(runner.has_unsaved_rows());
        runner.set_saved(count);
        assert!(!runner.has_unsaved_rows());

        // The next run starts from the beginning.
        runner.start("let a = ;", Vec::new());
        let view = finish(&runner);
        assert_eq!((view.row_count, view.messages.len()), (0, 0));
        assert_eq!(view.failures[0].line(), Some(1));
    }

    #[test]
    fn messages_are_limited() {
        let runner = runner();
        runner.start("for i in 0..1500 { print(i); }", Vec::new());
        let view = finish(&runner);
        assert_eq!(view.messages.len(), MAX_MESSAGES);
        assert_eq!(view.messages.last().unwrap(), "1499");
    }

    #[test]
    fn asks_and_continues() {
        let runner = runner();
        runner.start(r#"prompt("ready?"); print("yes");"#, Vec::new());
        let view = wait_until(&runner, |view| view.question.is_some());
        assert_eq!(view.question.unwrap().text, "ready?");
        runner.press_key("a".into());
        assert!(runner.view().question.is_some());
        // Not a second one at the same time.
        runner.start("", Vec::new());
        runner.confirm();
        assert_eq!(finish(&runner).messages, ["yes"]);
    }

    #[test]
    fn waits_for_keys() {
        let runner = runner();
        // Too early, must not count.
        runner.press_key("x".into());
        let source = r#"print(wait_key()); print(wait_key("next"));"#;
        runner.start(source, Vec::new());
        wait_until(&runner, |view| view.question.is_some());
        runner.confirm();
        assert!(runner.view().question.unwrap().wants_key);
        runner.press_key("a".into());
        wait_until(&runner, |view| {
            view.question.as_ref().is_some_and(|q| q.text == "next")
        });
        runner.press_key("Enter".into());
        assert_eq!(finish(&runner).messages, ["a", "Enter"]);
    }

    #[test]
    fn stopping_ends_waiting_for_a_key() {
        let runner = runner();
        runner.start("wait_key();", Vec::new());
        wait_until(&runner, |view| view.question.is_some());
        runner.stop();
        assert_eq!(finish(&runner).failures, [Failure::Stopped]);
    }

    #[test]
    fn stopping_does_not_abort_the_cleanup() {
        let runner = runner();
        let source = r#"on_stop(|| { sleep(0.1); print("off"); }); prompt("wait");"#;
        runner.start(source, Vec::new());
        wait_until(&runner, |view| view.question.is_some());
        runner.abort_cleanup();
        assert!(runner.view().question.is_some());
        runner.stop();
        wait_until(&runner, |view| view.phase == Phase::CleaningUp);
        runner.stop();
        let view = finish(&runner);
        assert_eq!(view.failures, [Failure::Stopped]);
        assert_eq!(view.messages, ["off"]);
        assert_eq!(view.question, None);
    }

    #[test]
    fn cleanup_can_be_aborted() {
        let runner = runner();
        runner.start("on_stop(|| sleep(60));", Vec::new());
        wait_until(&runner, |view| view.phase == Phase::CleaningUp);
        runner.abort_cleanup();
        let view = finish(&runner);
        assert!(matches!(view.failures[..], [Failure::Cleanup(_)]));
        // This must not affect the next one.
        runner.start(r#"print("again");"#, Vec::new());
        assert_eq!(finish(&runner).failures, []);
    }

    #[test]
    fn knows_all_drivers() {
        let runner = runner();
        runner.start(r#"instrument("other");"#, Vec::new());
        let failures = finish(&runner).failures;
        assert!(failures[0].to_string().contains("no instrument \"other\""));
    }
}
