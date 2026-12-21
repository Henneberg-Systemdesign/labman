// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Henneberg - Systemdesign

//! Editing scripts, running them, and watching their output.

use std::{
    fs,
    path::{self, Path, PathBuf},
    thread,
    time::Duration,
};

use dioxus::{
    desktop::{
        WindowCloseBehaviour, WindowEvent, tao::event::Event as WindowingEvent,
        use_wry_event_handler, window,
    },
    prelude::*,
};
use labman_script::Failure;
use rfd::AsyncFileDialog;
use serde::Deserialize;

use crate::{
    help::ScriptHelp,
    runner::{Phase, Runner, View},
    settings::Settings,
};

const EXTENSION: &str = "rhai";
/// A script may record faster than this needs to be shown.
const UPDATE_INTERVAL: Duration = Duration::from_millis(50);

/// The script that is being edited.
#[derive(Default)]
struct Document {
    text: String,
    /// What is in the file.
    saved: String,
    path: Option<PathBuf>,
    /// Changes when another one is opened.
    number: u32,
}

impl Document {
    fn is_unsaved(&self) -> bool {
        self.text != self.saved
    }

    fn name(&self) -> String {
        match self.path.as_deref().and_then(Path::file_name) {
            Some(name) => name.to_string_lossy().into_owned(),
            None => "New script".into(),
        }
    }

    fn open(&mut self, path: Option<PathBuf>, text: String) {
        *self = Self {
            saved: text.clone(),
            text,
            path,
            number: self.number + 1,
        };
    }
}

/// Sent by the script that handles keys.
#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Pressed {
    Quit,
    /// While the running script waits for one.
    Key(String),
}

/// From the command line.
#[derive(Clone)]
pub struct StartScript(pub Option<PathBuf>);

/// Everything about scripts that outlives hiding the pane.
#[derive(Clone, Copy, PartialEq)]
pub struct Scripts {
    pub visible: Signal<bool>,
    pub help: Signal<bool>,
    /// The running script waits for a key.
    pub wants_key: Memo<bool>,
    document: Signal<Document>,
    view: Signal<View>,
    /// What went wrong with a file.
    problem: Signal<Option<String>>,
    /// A file dialog is open.
    choosing: Signal<bool>,
    /// The user wants to close the window, and has to decide what to do.
    closing: Signal<bool>,
}

/// For the root component. Others get it from the context.
pub fn use_scripts() -> Scripts {
    let view = use_signal(View::default);
    let scripts = Scripts {
        wants_key: use_memo(move || view.read().question.as_ref().is_some_and(|q| q.wants_key)),
        visible: use_signal(|| false),
        help: use_signal(|| false),
        document: use_signal(Document::default),
        view,
        problem: use_signal(|| None),
        choosing: use_signal(|| false),
        closing: use_signal(|| false),
    };
    use_context_provider(|| scripts);
    use_hook(|| {
        if let StartScript(Some(path)) = consume_context() {
            let mut visible = scripts.visible;
            visible.set(true);
            // File dialogs do not understand relative paths.
            scripts.load(path::absolute(&path).unwrap_or(path));
        }
    });

    let runner = use_context::<Runner>();
    let mut view = scripts.view;
    let shown = runner.clone();
    use_future(move || {
        let runner = shown.clone();
        async move {
            let mut changes = runner.changes();
            loop {
                changes.next().await;
                view.set(runner.view());
                tokio::time::sleep(UPDATE_INTERVAL).await;
            }
        }
    });

    let on_key = runner.clone();
    use_future(move || {
        let runner = on_key.clone();
        async move {
            let mut keys = document::eval(include_str!("keys.js"));
            while let Ok(pressed) = keys.recv().await {
                match pressed {
                    Pressed::Quit => scripts.quit(&runner),
                    Pressed::Key(key) => runner.press_key(key),
                }
            }
        }
    });

    let mut closing = scripts.closing;
    use_wry_event_handler(move |event, _| {
        let WindowingEvent::WindowEvent {
            event: WindowEvent::CloseRequested,
            ..
        } = event
        else {
            return;
        };
        if !scripts.would_lose_something(&runner) {
            window().set_close_behavior(WindowCloseBehaviour::WindowCloses);
            return;
        }
        // The only way to keep the window is to hide it and show it again.
        window().set_close_behavior(WindowCloseBehaviour::WindowHides);
        closing.set(true);
        spawn(async { window().set_visible(true) });
    });
    scripts
}

impl Scripts {
    fn text(self) -> String {
        self.document.peek().text.clone()
    }

    fn dialog(self) -> AsyncFileDialog {
        let dialog = AsyncFileDialog::new();
        match self.document.peek().path.as_deref().and_then(Path::parent) {
            Some(directory) => dialog.set_directory(directory),
            None => dialog,
        }
    }

    async fn open(mut self) {
        self.choosing.set(true);
        let dialog = self.dialog().set_title("Open script");
        let dialog = dialog.add_filter("Scripts", &[EXTENSION]);
        let file = dialog.add_filter("All files", &["*"]).pick_file().await;
        self.choosing.set(false);
        let Some(file) = file else { return };
        self.load(file.path().to_owned());
    }

    fn load(mut self, path: PathBuf) {
        match fs::read_to_string(&path) {
            Ok(text) => {
                // As the entry field does it.
                let text = text.replace("\r\n", "\n");
                self.document.write().open(Some(path), text);
                self.problem.set(None);
            }
            Err(e) => {
                let problem = format!("Cannot open {}: {e}", path.display());
                self.problem.set(Some(problem));
            }
        }
    }

    async fn save(self) {
        let path = self.document.peek().path.clone();
        match path {
            Some(path) => self.save_to(path),
            None => self.save_as().await,
        }
    }

    async fn save_as(self) {
        let name = match &self.document.peek().path {
            Some(_) => self.document.peek().name(),
            None => format!("script.{EXTENSION}"),
        };
        let path = self.choose_target("Save script", &name, "Scripts", EXTENSION);
        if let Some(path) = path.await {
            self.save_to(path);
        }
    }

    fn save_to(mut self, path: PathBuf) {
        let text = self.text();
        if self.write(&path, &text) {
            let mut document = self.document.write();
            document.saved = text;
            document.path = Some(path);
        }
    }

    async fn save_records(self, runner: Runner) {
        let script = self.document.peek().name();
        let name = match &self.document.peek().path {
            Some(_) => Path::new(&script).with_extension("csv"),
            None => "values.csv".into(),
        };
        let name = name.to_string_lossy();
        let path = self.choose_target("Save values", &name, "CSV", "csv");
        if let Some(path) = path.await {
            let (text, count) = runner.csv();
            if self.write(&path, &text) {
                runner.set_saved(count);
            }
        }
    }

    async fn choose_target(
        mut self,
        title: &str,
        name: &str,
        kind: &str,
        extension: &str,
    ) -> Option<PathBuf> {
        self.choosing.set(true);
        let dialog = self.dialog().set_title(title).set_file_name(name);
        let file = dialog.add_filter(kind, &[extension]).save_file().await;
        self.choosing.set(false);
        Some(with_extension(file?.path(), extension))
    }

    fn write(mut self, path: &Path, text: &str) -> bool {
        let result = fs::write(path, text);
        let problem = result
            .as_ref()
            .err()
            .map(|e| format!("Cannot save {}: {e}", path.display()));
        self.problem.set(problem);
        result.is_ok()
    }

    fn would_lose_something(self, runner: &Runner) -> bool {
        self.document.peek().is_unsaved() || runner.is_active() || runner.has_unsaved_rows()
    }

    /// Close the window like its close button does.
    fn quit(mut self, runner: &Runner) {
        if self.would_lose_something(runner) {
            self.closing.set(true);
        } else {
            window().set_close_behavior(WindowCloseBehaviour::WindowCloses);
            window().close();
        }
    }

    /// End the script first. The window stays open if instruments may have
    /// been left in the wrong state.
    async fn close(mut self, runner: Runner) {
        self.closing.set(false);
        if runner.is_active() {
            self.visible.set(true);
            runner.stop();
            runner.changes().finished().await;
            let failures = runner.view().failures;
            if failures.iter().any(|f| matches!(f, Failure::Cleanup(_))) {
                return;
            }
        }
        window().set_close_behavior(WindowCloseBehaviour::WindowCloses);
        window().close();
    }
}

/// Adds what the user has left out, unless this would replace another file
/// without asking.
fn with_extension(path: &Path, extension: &str) -> PathBuf {
    let complete = path.with_extension(extension);
    if path.extension().is_some() || complete.exists() {
        path.into()
    } else {
        complete
    }
}

/// Ctrl+C in the terminal must not leave outputs switched on.
pub fn stop_on_signals(runner: Runner) {
    let mut stopping = false;
    let handler = ctrlc::set_handler(move || {
        if stopping {
            runner.abort_cleanup();
            return;
        }
        if !runner.is_active() {
            std::process::exit(1);
        }
        stopping = true;
        eprintln!("Stopping the script. Press Ctrl+C again to also abort what on_stop does.");
        runner.stop();
        let runner = runner.clone();
        // This handler has to return to be called again.
        thread::spawn(move || {
            while runner.is_active() {
                thread::sleep(Duration::from_millis(10));
            }
            for failure in runner.view().failures {
                eprintln!("{failure}");
            }
            std::process::exit(1);
        });
    });
    if let Err(e) = handler {
        tracing::warn!("Ctrl+C will not stop scripts properly: {e}");
    }
}

/// Shows and hides the pane.
#[component]
pub fn ScriptsButton() -> Element {
    let mut scripts = use_context::<Scripts>();
    let phase = use_memo(move || scripts.view.read().phase);
    let asking = use_memo(move || scripts.view.read().question.is_some());
    let visible = (scripts.visible)();
    rsx! {
        button {
            class: "scripts-button",
            aria_pressed: visible,
            onclick: move |_| scripts.visible.set(!visible),
            if visible { "Hide scripts" } else { "Scripts" }
            if !visible && asking() {
                " (waiting for you)"
            } else if !visible && phase().is_active() {
                " (running)"
            }
        }
    }
}

#[component]
pub fn ScriptPane() -> Element {
    let scripts = use_context::<Scripts>();
    let runner = use_context::<Runner>();
    let settings = use_context::<Signal<Settings>>();
    let document = scripts.document;
    let phase = use_memo(move || scripts.view.read().phase);
    let unsaved = use_memo(move || document.read().is_unsaved());
    let name = use_memo(move || document.read().name());
    let path = use_memo(move || document.read().path.clone());
    let number = use_memo(move || document.read().number);
    let choosing = (scripts.choosing)();
    let mut help = scripts.help;
    let mut discarding = use_signal(|| None::<Discard>);

    let mut replace = move |how| {
        discarding.set(None);
        match how {
            Discard::New => {
                let mut document = document;
                document.write().open(None, String::new());
            }
            Discard::Open => {
                spawn(scripts.open());
            }
        }
    };
    let mut ask = move |how| {
        if unsaved() {
            discarding.set(Some(how));
        } else {
            replace(how);
        }
    };
    let start = {
        let runner = runner.clone();
        move |_| {
            let settings = settings.peek();
            let names = settings.names().iter();
            let names = names.map(|n| (n.name.clone(), n.id.clone())).collect();
            runner.start(&scripts.text(), names);
        }
    };
    let title = path().map(|path| path.display().to_string());
    rsx! {
        if help() {
            ScriptHelp {}
        }
        aside { class: "scripts",
            div { class: "toolbar",
                button { disabled: choosing, onclick: move |_| ask(Discard::New), "New" }
                button { disabled: choosing, onclick: move |_| ask(Discard::Open), "Open…" }
                button {
                    disabled: choosing || (!unsaved() && path().is_some()),
                    title: "Ctrl+S",
                    onclick: move |_| async move { scripts.save().await },
                    "Save"
                }
                button {
                    disabled: choosing,
                    onclick: move |_| async move { scripts.save_as().await },
                    "Save as…"
                }
                button {
                    aria_pressed: help(),
                    onclick: move |_| help.toggle(),
                    "Help"
                }
                if phase().is_active() {
                    button {
                        class: "stop",
                        disabled: phase() != Phase::Running,
                        onclick: move |_| runner.stop(),
                        "Stop"
                    }
                } else {
                    button { class: "run", onclick: start, "Run" }
                }
            }
            div { class: "file", title, "{name}", if unsaved() { " (not saved)" } }
            if let Some(how) = discarding() {
                div { class: "question",
                    p { "Discard the changes to {name}?" }
                    button { onclick: move |_| replace(how), "Discard" }
                    button { onclick: move |_| discarding.set(None), "Cancel" }
                }
            }
            if let Some(problem) = (scripts.problem)() {
                div { class: "error", role: "alert", "{problem}" }
            }
            // Only items of a list are replaced when their key changes.
            for number in [number()] {
                Editor { key: "{number}" }
            }
            Output {}
        }
    }
}

/// What replaces a script that has not been saved.
#[derive(Clone, Copy)]
enum Discard {
    New,
    Open,
}

/// The browser keeps the text while it is being edited. Another script needs
/// another instance of this component.
#[component]
fn Editor() -> Element {
    let scripts = use_context::<Scripts>();
    let mut document = scripts.document;
    let initial = use_hook(|| scripts.text());
    let lines = use_memo(move || document.read().text.split('\n').count());
    // Not right any more after changes.
    let wrong = use_memo(move || {
        let view = scripts.view.read();
        let unchanged = *view.source == *document.read().text;
        let lines = view.failures.iter().filter_map(Failure::line);
        unchanged.then(|| lines.collect::<Vec<_>>())
    });
    let onkeydown = move |e: KeyboardEvent| {
        let modifiers = e.modifiers();
        if e.key() == Key::Tab && modifiers.is_empty() {
            e.prevent_default();
            // Unlike changing the value, this can be undone.
            document::eval("document.execCommand('insertText', false, '    ');");
        } else if e.key() == Key::Character("s".into()) && modifiers == Modifiers::CONTROL {
            e.prevent_default();
            if !(scripts.choosing)() {
                spawn(scripts.save());
            }
        }
    };
    let wrong = wrong().unwrap_or_default();
    rsx! {
        div { class: "editor",
            div { class: "line-numbers", aria_hidden: "true",
                for line in 1..=lines() {
                    div {
                        key: "{line}",
                        id: "script-line-{line}",
                        class: if wrong.contains(&line) { "wrong" },
                        "{line}"
                    }
                }
            }
            textarea {
                aria_label: "Script",
                spellcheck: "false",
                wrap: "off",
                // One more, since a scroll bar may cover the last one.
                rows: "{lines() + 1}",
                placeholder: "let supply = instrument(\"rs-hmp2020\");",
                initial_value: "{initial}",
                onkeydown,
                oninput: move |e| document.write().text = e.value(),
            }
        }
    }
}

#[component]
fn Output() -> Element {
    let scripts = use_context::<Scripts>();
    let runner = use_context::<Runner>();
    let view = scripts.view.read();
    let status = match view.phase {
        Phase::Idle => return rsx! {},
        Phase::Running if view.question.is_some() => "Waiting for you",
        Phase::Running => "Running",
        Phase::Stopping => "Stopping",
        Phase::CleaningUp => "Running what on_stop has registered",
        Phase::Done if view.failures.is_empty() => "Finished",
        Phase::Done if view.failures == [Failure::Stopped] => "Stopped",
        Phase::Done => "Failed",
    };
    let hidden = view.row_count - view.rows.len();
    let abort = runner.clone();
    let confirm = runner.clone();
    rsx! {
        div { class: "output",
            div { class: "status", role: "status",
                span { "{status}" }
                if view.phase == Phase::CleaningUp {
                    button {
                        title: "Outputs may stay switched on",
                        onclick: move |_| abort.abort_cleanup(),
                        "Abort on_stop"
                    }
                }
            }
            if let Some(question) = &view.question {
                div { class: "question",
                    p { "{question.text}" }
                    if question.wants_key {
                        p { class: "note", "Waiting for a key. Click outside of the text fields first if you are typing in one." }
                    } else {
                        button { onclick: move |_| confirm.confirm(), "Continue" }
                    }
                }
            }
            for (index, failure) in view.failures.iter().enumerate() {
                if *failure != Failure::Stopped {
                    div { key: "{index}", class: "error", role: "alert",
                        // First, so that it is visible if the text is long.
                        if let Some(line) = failure.line() {
                            button { onclick: move |_| show_line(line), "Show line {line}" }
                        }
                        span { "{failure}" }
                    }
                }
            }
            if !view.messages.is_empty() {
                div { class: "messages tail",
                    pre {
                        for message in &view.messages {
                            "{message}\n"
                        }
                    }
                }
            }
            if view.row_count > 0 {
                div { class: "records tail",
                    table {
                        thead {
                            tr {
                                for column in &view.columns {
                                    th { "{column}" }
                                }
                            }
                        }
                        tbody {
                            for (index, row) in view.rows.iter().enumerate() {
                                tr { key: "{hidden + index}",
                                    for value in row {
                                        td { "{value}" }
                                    }
                                }
                            }
                        }
                    }
                }
                div { class: "status",
                    span {
                        "{view.row_count} rows"
                        if hidden > 0 { ", the last {view.rows.len()} are shown" }
                    }
                    button {
                        disabled: (scripts.choosing)(),
                        onclick: move |_| {
                            let runner = runner.clone();
                            async move { scripts.save_records(runner).await }
                        },
                        "Save as CSV…"
                    }
                }
            }
        }
    }
}

fn show_line(line: usize) {
    document::eval(&format!(
        "document.getElementById('script-line-{line}')?.scrollIntoView({{ block: 'center' }});"
    ));
}

/// Asks before something is lost when the window is closed.
#[component]
pub fn CloseQuestion() -> Element {
    let scripts = use_context::<Scripts>();
    let mut closing = scripts.closing;
    let runner = use_context::<Runner>();
    if !closing() {
        return rsx! {};
    }
    let view = scripts.view.read();
    let active = view.phase.is_active();
    rsx! {
        div { class: "overlay",
            div { class: "question", role: "alertdialog", aria_label: "Close the application",
                if active {
                    p { "A script is running. It is stopped first, including what it has registered with on_stop." }
                }
                if scripts.document.read().is_unsaved() {
                    p { "The changes to the script are not saved." }
                }
                if view.unsaved_rows {
                    p { "The recorded values are not saved." }
                }
                button {
                    onclick: move |_| {
                        // Not cancelled when the question disappears, since
                        // this component stays.
                        spawn(scripts.close(runner.clone()));
                    },
                    if active { "Stop and close" } else { "Close" }
                }
                button {
                    onmounted: move |e| async move {
                        let _ = e.set_focus(true).await;
                    },
                    onclick: move |_| closing.set(false),
                    "Cancel"
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_extension_is_added() {
        let add = |path: &str| with_extension(Path::new(path), EXTENSION);
        assert_eq!(add("/nowhere/sweep"), Path::new("/nowhere/sweep.rhai"));
        assert_eq!(add("/nowhere/sweep.txt"), Path::new("/nowhere/sweep.txt"));
        let manifest = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo");
        assert_eq!(
            with_extension(Path::new(manifest), "toml"),
            Path::new(manifest)
        );
    }

    #[test]
    fn opening_replaces_everything() {
        let mut document = Document::default();
        assert!(!document.is_unsaved());
        document.text = "a".into();
        assert!(document.is_unsaved());
        document.open(Some("/x/sweep.rhai".into()), "b".into());
        assert!(!document.is_unsaved());
        assert_eq!(
            (document.name().as_str(), document.number),
            ("sweep.rhai", 1)
        );
    }
}
