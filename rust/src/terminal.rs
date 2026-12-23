use crate::render::palette::{ACCENT, BOLD, DIM, RESET};
use crate::render::{columns, display, sanitize, styled, truncate, width};
#[cfg(test)]
use serde_json::Value;
use std::fs::File;
use std::io::{self, BufRead, Read, Write};
use std::os::fd::AsRawFd;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::time::{Duration, Instant};
mod editor;
mod history;
#[cfg(test)]
mod panic_tests;
mod readiness;
mod region;
use crate::session_api::{
    McpAuthMode, McpCallReview, McpConsentApi, McpDecision, SessionApi, WorkspaceConsentApi,
    WorkspaceDecision,
};
use editor::{Decoder, Editor as IdleEditor, Key, TurnInput};
pub(crate) use readiness::poll_read;
pub(crate) use region::{output, SEARCHING};
pub use region::{Region, RegionHandle};

static PANIC_TERMINAL: Mutex<Option<(i32, libc::termios)>> = Mutex::new(None);

/// Install panic hook restores raw input before terminating the whole process.
pub fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let saved = PANIC_TERMINAL.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((fd, previous)) = *saved {
            unsafe {
                libc::tcsetattr(fd, libc::TCSANOW, &previous);
                // Do not wait for a terminal renderer's stderr lock during a crash.
                let disable = b"\x1b[?2004l";
                libc::write(2, disable.as_ptr().cast(), disable.len());
            }
        }
        let message = format!("{info}\n");
        unsafe {
            libc::write(2, message.as_ptr().cast(), message.len());
        }
        // Test and debug builds unwind, but a worker panic must never strand a wait.
        std::process::abort();
    }));
}

struct Raw {
    fd: i32,
    previous: libc::termios,
}
impl Raw {
    fn enter() -> io::Result<Self> {
        Self::enter_fd(0)
    }
    fn enter_fd(fd: i32) -> io::Result<Self> {
        unsafe {
            let mut old = std::mem::zeroed();
            if libc::tcgetattr(fd, &mut old) != 0 {
                return Err(io::Error::last_os_error());
            }
            let mut saved = PANIC_TERMINAL.lock().unwrap_or_else(|e| e.into_inner());
            let mut raw = old;
            libc::cfmakeraw(&mut raw);
            if libc::tcsetattr(fd, libc::TCSANOW, &raw) != 0 {
                return Err(io::Error::last_os_error());
            }
            *saved = Some((fd, old));
            drop(saved);
            let guard = Self { fd, previous: old };
            let _ = io::stderr().write_all(b"\x1b[?2004h");
            Ok(guard)
        }
    }
}
impl Drop for Raw {
    fn drop(&mut self) {
        let _ = io::stderr().write_all(b"\x1b[?2004l");
        let mut saved = PANIC_TERMINAL.lock().unwrap_or_else(|e| e.into_inner());
        unsafe {
            libc::tcsetattr(self.fd, libc::TCSANOW, &self.previous);
        }
        *saved = None;
    }
}

/// Read supplies one complete submission from a pipe or an editable terminal.
pub struct Input {
    terminal: bool,
    history: Vec<String>,
    history_workspace: Option<std::path::PathBuf>,
    history_failed: bool,
    completion: CommandCompletion,
    reader: io::BufReader<io::Stdin>,
    tty: Option<File>,
    raw: Option<Raw>,
    region: Option<RegionHandle>,
    decoder: Decoder,
    next: TurnInput,
    consent: Option<(WorkspaceConsentApi, bool)>,
    mcp_consent: Option<McpConsentApi>,
    /// consent_capacity_exhausted suppresses misleading continuation hints after an unrecordable human answer.
    pub(crate) consent_capacity_exhausted: bool,
}
/// Submission distinguishes text, interruption, and end of input.
pub enum Submission {
    Text(String),
    Bytes(Vec<u8>),
    /// The interactive read yielded without submitting or clearing its draft.
    Wake,
    Interrupted,
    Eof,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PickerMode<'a> {
    Menu,
    Plan,
    Consent,
    McpConsent(&'a [String]),
}

impl Input {
    /// New selects raw input only for a terminal stdin.
    pub fn new() -> Self {
        let terminal = unsafe { libc::isatty(0) == 1 };
        let tty = if terminal
            && unsafe { libc::isatty(2) == 1 }
            && std::env::var("TERM").unwrap_or_default() != "dumb"
        {
            std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open("/dev/tty")
                .ok()
        } else {
            None
        };
        let region = tty.as_ref().map(|_| Arc::new(Mutex::new(Region::new())));
        Self {
            terminal,
            history: Vec::new(),
            history_workspace: None,
            history_failed: false,
            completion: CommandCompletion::default(),
            reader: io::BufReader::new(io::stdin()),
            tty,
            raw: None,
            region,
            decoder: Decoder::default(),
            next: TurnInput::default(),
            consent: None,
            mcp_consent: None,
            consent_capacity_exhausted: false,
        }
    }
    /// Bind workspace consent explicitly registers this human reader for the current opening only.
    pub(crate) fn bind_workspace_consent(
        &mut self,
        api: &SessionApi,
    ) -> Result<(), crate::session_api::ApiError> {
        self.consent = None;
        self.consent_capacity_exhausted = false;
        if self.terminal {
            let checkpoint_enabled = api.get_snapshot()?.checkpoint_enabled;
            self.consent = Some((api.register_workspace_consent(300_000)?, checkpoint_enabled));
        }
        Ok(())
    }
    fn service_consent(
        &mut self,
        next: &mut TurnInput,
        cancelled: &AtomicBool,
    ) -> io::Result<bool> {
        let Some((guard, checkpoint_enabled)) = self.consent.clone() else {
            return Ok(false);
        };
        let Some(request) = guard.get_pending_workspace_access().ok().flatten() else {
            return Ok(false);
        };
        let withdrawn = || {
            cancelled.load(Ordering::Acquire)
                || guard
                    .get_pending_workspace_access()
                    .ok()
                    .flatten()
                    .is_none_or(|pending| pending.approval != request.approval)
        };
        next.discard_typeahead();
        let result = (|| {
            // The editor stays in `next`; the picker must only read fresh input.
            self.discard_input()?;
            let mut disclosure = format!(
                "Allow this location as a workspace?\nLocation: {}\n",
                crate::errors::quote(&String::from_utf8_lossy(&request.path))
            );
            if request.missing {
                disclosure.push_str("Destination does not exist; only this exact location will be approved, not its parent.\n");
            }
            disclosure.push_str(&format!(
                "Authority: {}\n",
                if request.read_only {
                    "read only"
                } else {
                    "read, write, and execute"
                }
            ));
            if request.plan {
                disclosure.push_str("Plan mode remains on; edits and commands are refused.\n");
            }
            disclosure.push_str("Duration: until this chat exits, including /reset, /model, and compaction.\nFiles read here may be sent to the provider and recorded in traces.\n");
            output(self.region.as_ref(), 2, &disclosure);
            let options = [
                Choice {
                    label: "Allow for this session".into(),
                    detail: String::new(),
                    note: String::new(),
                    disabled: false,
                },
                Choice {
                    label: "Deny".into(),
                    detail: String::new(),
                    note: String::new(),
                    disabled: false,
                },
            ];
            self.choose_options(
                "Workspace consent",
                &options,
                1,
                PickerMode::Consent,
                "deny",
                Some(&withdrawn),
            )
        })();
        let selection = match result {
            Ok(Selection::NotInteractive) => Err(io::Error::other("workspace approval could not be displayed; enlarge the terminal or preapprove the path with --allow-workspace PATH")),
            result => result,
        }
        .inspect_err(|error| {
            output(self.region.as_ref(), 2, &format!("workspace approval unavailable: {error}; no human decision was recorded; cancelling this Run\n"));
        })?;
        if !withdrawn() {
            let decision = if matches!(selection, Selection::Chosen(0)) {
                WorkspaceDecision::Allow
            } else {
                WorkspaceDecision::Deny
            };
            if let Err(error) =
                guard.resolve_workspace_access(&crate::types::new_id(), &request.approval, decision)
            {
                output(
                    self.region.as_ref(),
                    2,
                    &format!("workspace consent not applied: {error}\n"),
                );
                cancelled.store(true, Ordering::Release);
                if error.code == "resource_exhausted" {
                    self.consent_capacity_exhausted = true;
                    let guidance = if checkpoint_enabled {
                        format!(
                            "stop and resume with reagent chat --resume {}",
                            request.approval.run.session.session_id
                        )
                    } else {
                        "stop this chat. Checkpoints are disabled, so it cannot be resumed".into()
                    };
                    output(self.region.as_ref(), 2, &format!("workspace consent receipt/input capacity exhausted; cancelling this Run\n{guidance}\n"));
                }
            }
        }
        if self.region.is_some() {
            self.redraw(&next.editor, &next.prefix)?;
        }
        Ok(true)
    }
    /// Registers the picker as the MCP consent owner for this opening, if selected.
    pub(crate) fn bind_mcp_consent(
        &mut self,
        api: &SessionApi,
        selected: bool,
    ) -> Result<(), crate::session_api::ApiError> {
        self.mcp_consent = None;
        if selected && self.region.is_some() {
            self.mcp_consent = Some(api.register_mcp_consent()?);
        }
        Ok(())
    }

    fn service_mcp_consent(
        &mut self,
        next: &mut TurnInput,
        cancelled: &AtomicBool,
    ) -> io::Result<bool> {
        let Some(guard) = self.mcp_consent.clone() else {
            return Ok(false);
        };
        let Some(request) = guard.get_pending_mcp_call().ok().flatten() else {
            return Ok(false);
        };
        let withdrawn = || {
            cancelled.load(Ordering::Acquire)
                || guard
                    .get_pending_mcp_call()
                    .ok()
                    .flatten()
                    .is_none_or(|pending| pending.approval != request.approval)
        };
        next.discard_typeahead();
        self.discard_input()?;
        let disclosure = mcp_disclosure(&request.call);
        let options = ["Allow once", "Deny"].map(|label| Choice {
            label: label.into(),
            detail: String::new(),
            note: String::new(),
            disabled: false,
        });
        let selection = self.choose_region(
            "MCP consent",
            &options,
            1,
            PickerMode::McpConsent(&disclosure),
            "deny",
            Some(&withdrawn),
        )?;
        if !withdrawn() {
            match selection {
                Selection::NotInteractive => {
                    output(self.region.as_ref(), 2, "MCP approval could not be displayed in full; enlarge the terminal and try again. No decision was recorded; cancelling this Run.\n");
                    cancelled.store(true, Ordering::Release);
                }
                _ => {
                    let decision = if matches!(selection, Selection::Chosen(0)) {
                        McpDecision::AllowOnce
                    } else {
                        McpDecision::Deny
                    };
                    if let Err(error) =
                        guard.resolve_mcp_call(&crate::types::new_id(), &request.approval, decision)
                    {
                        if !withdrawn() {
                            output(
                                self.region.as_ref(),
                                2,
                                &format!("MCP consent not applied: {error}; cancelling this Run\n"),
                            );
                            cancelled.store(true, Ordering::Release);
                        }
                    }
                }
            }
        }
        self.redraw(&next.editor, &next.prefix)?;
        Ok(true)
    }
    fn choose_region(
        &mut self,
        title: &str,
        options: &[Choice],
        current: usize,
        mode: PickerMode<'_>,
        cancel_label: &str,
        cancelled: Option<&dyn Fn() -> bool>,
    ) -> io::Result<Selection> {
        let (width, height) = self.size()?;
        if width < 2
            || height < options.len() + if width >= 20 { 5 } else { 2 }
            || options.is_empty()
        {
            return Ok(Selection::NotInteractive);
        }
        let mut selected = if current < options.len() && !options[current].disabled {
            current
        } else if let Some(index) = options.iter().position(|option| !option.disabled) {
            index
        } else {
            return Ok(Selection::NotInteractive);
        };
        let mut header = if cancel_label.is_empty() {
            format!("{}  ↑↓ move · enter · esc", sanitize(title))
        } else {
            format!(
                "{}   ↑↓ move · enter choose · esc {}",
                sanitize(title),
                sanitize(cancel_label)
            )
        };
        if crate::render::width(&header) > width - 1 {
            header = if cancel_label.is_empty() {
                format!("↑↓ move · enter · esc  {}", sanitize(title))
            } else {
                format!("esc {}  {}", sanitize(cancel_label), sanitize(title))
            };
        }
        let disclosure = if let PickerMode::McpConsent(lines) = mode {
            // Leave room for the header, choices, frame, status, and a progress row.
            if width < 24 || crate::render::width(&header) >= width {
                return Ok(Selection::NotInteractive);
            }
            let mut rows = Vec::new();
            for line in lines {
                // Disclosure is ASCII. Continuation markers keep quoted data visually
                // distinct from choices even if it contains something that looks like one.
                for (index, chunk) in line.as_bytes().chunks(width - 5).enumerate() {
                    if rows.len() + options.len() + 6 >= height {
                        return Ok(Selection::NotInteractive);
                    }
                    let prefix = if index == 0 { "  " } else { "  | " };
                    rows.push(format!("{prefix}{}", std::str::from_utf8(chunk).unwrap()));
                }
            }
            rows
        } else {
            Vec::new()
        };
        let strict = matches!(mode, PickerMode::McpConsent(_));
        let header = truncate(&header, width - 1);
        let region = self.region.as_ref().unwrap().clone();
        let draw = |selected| {
            let mut rows = disclosure.clone();
            rows.extend(
                options
                    .iter()
                    .enumerate()
                    .map(|(index, option)| choice_row(option, index, selected, width, styled(2))),
            );
            region.lock().unwrap().picker(&header, rows, width, height)
        };
        if strict {
            if cancelled.is_some_and(|withdrawn| withdrawn()) {
                return Ok(Selection::Cancelled);
            }
            // Flush anything typed during disclosure preparation before painting it.
            self.discard_input()?;
        }
        draw(selected)?;
        let result = (|| loop {
            if cancelled.is_some_and(|withdrawn| withdrawn()) {
                return Ok(Selection::Cancelled);
            }
            if strict && self.size()? != (width, height) {
                return Ok(Selection::NotInteractive);
            }
            let key = if let Some(key) = self.decoder.next() {
                Some(key)
            } else {
                let fd = self.tty.as_ref().unwrap().as_raw_fd();
                let ready = match poll_read(fd, 50) {
                    Ok(ready) => ready,
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                    Err(error) => return Err(error),
                };
                if ready == 0 {
                    self.decoder.escape()
                } else {
                    let mut bytes = [0; 256];
                    let count = self.tty.as_mut().unwrap().read(&mut bytes)?;
                    if count == 0 {
                        return Ok(Selection::Cancelled);
                    }
                    self.decoder.feed(&bytes[..count]);
                    continue;
                }
            };
            let Some(key) = key else {
                continue;
            };
            if strict && self.decoder.in_paste() {
                continue;
            }
            if strict && self.size()? != (width, height) {
                return Ok(Selection::NotInteractive);
            }
            match key {
                Key::Name("up") | Key::Text('k')
                    if mode == PickerMode::Menu || key == Key::Name("up") =>
                {
                    if let Some(index) = (0..selected).rev().find(|index| !options[*index].disabled)
                    {
                        selected = index;
                        draw(selected)?;
                    }
                }
                Key::Name("down") | Key::Text('j')
                    if mode == PickerMode::Menu || key == Key::Name("down") =>
                {
                    if let Some(index) =
                        (selected + 1..options.len()).find(|index| !options[*index].disabled)
                    {
                        selected = index;
                        draw(selected)?;
                    }
                }
                Key::Name("enter") => return Ok(Selection::Chosen(selected)),
                Key::Name("escape" | "interrupt" | "eof") => return Ok(Selection::Cancelled),
                Key::Text('q') if mode == PickerMode::Menu => return Ok(Selection::Cancelled),
                Key::Text(c @ '1'..='9') if mode == PickerMode::Menu => {
                    let index = c as usize - '1' as usize;
                    if index < options.len() && !options[index].disabled {
                        return Ok(Selection::Chosen(index));
                    }
                }
                _ if mode == PickerMode::Plan => return Ok(Selection::Cancelled),
                _ => {}
            }
        })();
        if strict {
            self.discard_input()?;
        } else {
            self.decoder = Decoder::default();
        }
        if cancel_label == "keep planning" {
            region.lock().unwrap().collapse()?;
        } else {
            let next = std::mem::take(&mut self.next);
            let restored = self.redraw(&next.editor, &next.prefix);
            self.next = next;
            restored?;
        }
        result
    }
    fn discard_input(&mut self) -> io::Result<()> {
        self.decoder = Decoder::default();
        self.next = TurnInput::default();
        if let Some(region) = &self.region {
            region.lock().unwrap().queued = false;
        }
        let buffered = self.reader.buffer().len();
        self.reader.consume(buffered);
        let fd = self.tty.as_ref().map_or(0, |tty| tty.as_raw_fd());
        if unsafe { libc::tcflush(fd, libc::TCIFLUSH) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
    /// Handoff releases raw input and the region before another terminal owner runs.
    pub(crate) fn handoff(&mut self) -> io::Result<()> {
        if let Some(region) = &self.region {
            region.lock().unwrap().collapse()?;
        }
        self.raw.take();
        Ok(())
    }

    /// Restore reacquires raw input and immediately repaints after an editor returns.
    pub(crate) fn restore(&mut self) -> io::Result<()> {
        if self.region.is_none() {
            return Ok(());
        }
        self.raw = Some(Raw::enter()?);
        self.redraw(&IdleEditor::default(), "")
    }

    /// Region returns the pane shared with this chat's presentation.
    pub fn region(&self) -> Option<RegionHandle> {
        self.region.clone()
    }
    /// Set status refreshes the session labels used on the next input redraw.
    pub fn set_status(&mut self, config: &serde_json::Value, state: &serde_json::Value) {
        if let Some(region) = &self.region {
            let _ = region.lock().unwrap().refresh_status(config, state);
        }
    }
    /// Set workspace loads interactive history when the active workspace changes.
    pub(crate) fn set_workspace(&mut self, workspace: &std::path::Path) {
        if !self.terminal || self.history_workspace.as_deref() == Some(workspace) {
            return;
        }
        self.history_workspace = Some(workspace.to_path_buf());
        self.history_failed = false;
        self.history.clear();
        self.next.editor.forget_history();
        match history::load(workspace) {
            Ok(history) => self.history = history,
            Err(error) => self.history_error(error),
        }
    }
    fn history_error(&mut self, error: io::Error) {
        if !self.history_failed {
            output(
                self.region.as_ref(),
                2,
                &format!("input history unavailable: {error}; keeping history in memory\n"),
            );
        }
        self.history_failed = true;
    }
    fn remember(&mut self, text: &str) {
        if text.trim().is_empty() {
            return;
        }
        if !self.history.last().is_some_and(|last| last == text) {
            self.history.push(text.to_string());
            if self.history.len() > 500 {
                self.history.remove(0);
            }
        }
        if !self.history_failed {
            if let Some(workspace) = &self.history_workspace {
                if let Err(error) = history::remember(workspace, text) {
                    self.history_error(error);
                }
            }
        }
    }
    /// Interactive reports whether raw terminal editing is available.
    pub fn interactive(&self) -> bool {
        self.terminal
    }
    /// Choose offers terminal choices without adding selection keys to chat input.
    pub fn choose(
        &mut self,
        title: &str,
        options: &[Choice],
        current: usize,
    ) -> io::Result<Selection> {
        self.choose_options(title, options, current, PickerMode::Menu, "", None)
    }
    /// Choose plan discards turn type-ahead and requires an explicit highlighted choice.
    pub(crate) fn choose_plan(&mut self) -> io::Result<Selection> {
        if let Some(region) = &self.region {
            self.next = TurnInput::default();
            self.decoder = Decoder::default();
            region.lock().unwrap().queued = false;
        }
        let options: Vec<_> = [
            (
                "Implement here",
                "leaves plan mode and asks the model to implement it",
            ),
            (
                "Implement fresh",
                "starts a new session holding only the plan",
            ),
            ("Keep planning", ""),
        ]
        .into_iter()
        .map(|(label, detail)| Choice {
            label: label.into(),
            detail: detail.into(),
            note: String::new(),
            disabled: false,
        })
        .collect();
        self.choose_options(
            "Plan ready",
            &options,
            2,
            PickerMode::Plan,
            "keep planning",
            None,
        )
    }
    /// Write user frame records an implementation request before its generated turn.
    pub(crate) fn write_user_frame(&self, message: &str) {
        if let Some(region) = &self.region {
            let columns = region.lock().unwrap().width;
            let rule = "─".repeat(columns);
            let rule = if styled(2) {
                format!("{DIM}{rule}{RESET}")
            } else {
                rule
            };
            let lines = crate::render::wrap("❯ ", "  ", message, columns.saturating_sub(1));
            let frame = if columns >= 20 {
                format!("{rule}\r\n{}\r\n{rule}\r\n", lines.join("\r\n"))
            } else {
                format!("{}\r\n", lines.join("\r\n"))
            };
            output(Some(region), 2, &frame);
        } else {
            output(None, 2, &format!("> {message}\n"));
        }
    }
    fn choose_options(
        &mut self,
        title: &str,
        options: &[Choice],
        current: usize,
        mode: PickerMode<'_>,
        cancel_label: &str,
        cancelled: Option<&dyn Fn() -> bool>,
    ) -> io::Result<Selection> {
        if mode == PickerMode::Consent {
            self.discard_input()?;
        }
        if self.region.is_some() {
            return self.choose_region(title, options, current, mode, cancel_label, cancelled);
        }
        self.raw.take();
        let mut size: libc::winsize = unsafe { std::mem::zeroed() };
        if !self.terminal
            || unsafe { libc::ioctl(0, libc::TIOCGWINSZ, &mut size) } != 0
            || size.ws_col < 2
            || (size.ws_row as usize) < options.len() + 2
            || options.is_empty()
        {
            return Ok(Selection::NotInteractive);
        }
        let mut cursor = if current < options.len() && !options[current].disabled {
            current
        } else {
            options
                .iter()
                .position(|c| !c.disabled)
                .unwrap_or(options.len())
        };
        if cursor == options.len() {
            return Ok(Selection::NotInteractive);
        }
        let _raw = Raw::enter()?;
        let columns = size.ws_col as usize;
        let rows = options.len() + 1;
        let mut header = if cancel_label.is_empty() {
            format!("{}  ↑↓ move · enter · esc", sanitize(title))
        } else {
            format!(
                "{}   ↑↓ move · enter choose · esc {}",
                sanitize(title),
                sanitize(cancel_label)
            )
        };
        if width(&header) > columns - 1 {
            header = if cancel_label.is_empty() {
                format!("↑↓ move · enter · esc  {}", sanitize(title))
            } else {
                format!("esc {}  {}", sanitize(cancel_label), sanitize(title))
            };
        }
        header = crate::render::truncate(&header, columns - 1);
        eprint!("\x1b[?25l");
        let result = (|| {
            let mut redraw = false;
            loop {
                if redraw {
                    eprint!("\x1b[{rows}A\r")
                }
                eprint!("\x1b[2K{header}\r\n");
                for (i, option) in options.iter().enumerate() {
                    let row = format!(
                        "{} {}  {:<17} {:<10} {}",
                        if i == cursor { "❯" } else { " " },
                        i + 1,
                        crate::render::sanitize(&option.label),
                        crate::render::sanitize(&option.detail),
                        crate::render::sanitize(&option.note)
                    );
                    let row = crate::render::truncate(row.trim_end_matches(' '), columns - 1);
                    let style = if !crate::render::styled(2) {
                        ""
                    } else if option.disabled {
                        DIM
                    } else if i == cursor {
                        &format!("{BOLD}{ACCENT}")
                    } else {
                        ""
                    };
                    eprint!(
                        "\x1b[2K{style}{row}{}\r\n",
                        if style.is_empty() { "" } else { RESET }
                    );
                }
                io::stderr().flush()?;
                redraw = true;
                let key = read_key(&mut self.reader, &mut self.decoder, cancelled)?;
                match key.as_str() {
                    "up" | "text:k" if mode == PickerMode::Menu || key == "up" => {
                        if let Some(next) = (0..cursor).rev().find(|i| !options[*i].disabled) {
                            cursor = next
                        }
                    }
                    "down" | "text:j" if mode == PickerMode::Menu || key == "down" => {
                        if let Some(next) =
                            (cursor + 1..options.len()).find(|i| !options[*i].disabled)
                        {
                            cursor = next
                        }
                    }
                    "enter" => return Ok(Selection::Chosen(cursor)),
                    "escape" | "interrupt" | "eof" => return Ok(Selection::Cancelled),
                    "text:q" if mode == PickerMode::Menu => return Ok(Selection::Cancelled),
                    _ if mode == PickerMode::Plan => return Ok(Selection::Cancelled),
                    _ if mode == PickerMode::Menu => {
                        if let Some(number) = key
                            .strip_prefix("text:")
                            .and_then(|s| s.parse::<usize>().ok())
                            .filter(|n| *n > 0 && *n <= 9)
                        {
                            if let Some(option) = options.get(number - 1) {
                                if !option.disabled {
                                    return Ok(Selection::Chosen(number - 1));
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        })();
        eprint!("\x1b[{rows}A\r\x1b[J\x1b[?25h");
        result
    }
    /// Read line handles continuation and bracketed pastes as one submission.
    pub fn read_line(&mut self, prompt: &str) -> io::Result<Submission> {
        self.read_line_until(prompt, || false)
    }

    /// An idle interactive read yields when `wake` requests it; pipes always read to newline or EOF.
    pub fn read_line_until(
        &mut self,
        prompt: &str,
        mut wake: impl FnMut() -> bool,
    ) -> io::Result<Submission> {
        self.next.woken = false;
        if !self.terminal {
            let mut line = Vec::new();
            if self.reader.read_until(b'\n', &mut line)? == 0 {
                return Ok(Submission::Eof);
            }
            if line.ends_with(b"\n") {
                line.pop();
                if line.ends_with(b"\r") {
                    line.pop();
                }
            }
            return Ok(match String::from_utf8(line) {
                Ok(text) => Submission::Text(text),
                Err(error) => Submission::Bytes(error.into_bytes()),
            });
        }
        if self.region.is_some() {
            let result = self.regional_line(&mut wake);
            self.next.woken = matches!(result, Ok(Submission::Wake));
            if !self.next.woken {
                eprint!("\x1b[?2004l");
                io::stderr().flush()?;
            }
            return result;
        }
        let _raw = Raw::enter()?;
        let mut line = std::mem::take(&mut self.next.prefix);
        loop {
            let current_prompt = if line.is_empty() { prompt } else { "… " };
            match self.physical(current_prompt, &mut wake)? {
                Submission::Text(next) => {
                    line.push_str(&next);
                    if line.ends_with('\\') && !line.ends_with("\\\\") {
                        line.pop();
                        line.push('\n');
                        continue;
                    }
                    self.remember(&line);
                    return Ok(Submission::Text(line));
                }
                Submission::Wake => {
                    self.next.woken = true;
                    self.next.prefix = line;
                    return Ok(Submission::Wake);
                }
                other => return Ok(other),
            }
        }
    }
    fn physical(&mut self, prompt: &str, wake: &mut dyn FnMut() -> bool) -> io::Result<Submission> {
        let mut editor = std::mem::take(&mut self.next.editor);
        if editor.buffer.is_empty() {
            eprint!("{prompt}");
            io::stderr().flush()?;
        } else {
            draw(prompt, &editor)?;
        }
        loop {
            let Some(key) = decoded_key(&mut self.reader, &mut self.decoder, None, wake)? else {
                self.next.editor = editor;
                eprint!("\r\x1b[2K");
                return Ok(Submission::Wake);
            };
            if !self.completion.apply(&mut editor, &key, true, true) {
                match editor.apply(&key, &self.history, 0, prompt) {
                    Some("enter") => {
                        let text = editor.value();
                        self.completion = CommandCompletion::default();
                        eprint!("\r\n");
                        return Ok(Submission::Text(text));
                    }
                    Some("eof") => {
                        eprint!("\r\n");
                        return Ok(Submission::Eof);
                    }
                    Some("interrupt") => {
                        eprint!("^C\r\n");
                        return Ok(Submission::Interrupted);
                    }
                    Some("clear") => eprint!("\x1b[2J\x1b[H"),
                    _ => {}
                }
            }
            draw(prompt, &editor)?;
        }
    }
}
impl Input {
    fn size(&self) -> io::Result<(usize, usize)> {
        let fd = self.tty.as_ref().map_or(0, AsRawFd::as_raw_fd);
        let mut size: libc::winsize = unsafe { std::mem::zeroed() };
        if unsafe { libc::ioctl(fd, libc::TIOCGWINSZ, &mut size) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok((usize::from(size.ws_col), usize::from(size.ws_row)))
    }

    fn cursor_row(&mut self) -> io::Result<usize> {
        let fd = self.tty.as_ref().unwrap().as_raw_fd();
        eprint!("\x1b[6n");
        io::stderr().flush()?;
        let deadline = Instant::now() + Duration::from_millis(100);
        let mut pending = Vec::new();
        let mut row = 0;
        while Instant::now() < deadline && pending.len() < 256 {
            if !matches!(poll_read(fd, 5), Ok(ready) if ready != 0) {
                continue;
            }
            let mut chunk = [0u8; 64];
            let count = unsafe { libc::read(fd, chunk.as_mut_ptr().cast(), chunk.len()) };
            if count <= 0 {
                break;
            }
            pending.extend_from_slice(&chunk[..count as usize]);
            let mut response = None;
            for start in 0..pending.len().saturating_sub(4) {
                if !pending[start..].starts_with(b"\x1b[") {
                    continue;
                }
                let Some(end) = pending[start + 2..]
                    .iter()
                    .position(|b| *b == b'R')
                    .map(|end| start + 2 + end)
                else {
                    continue;
                };
                let Ok(position) = std::str::from_utf8(&pending[start + 2..end]) else {
                    continue;
                };
                if let Some((r, c)) = position
                    .split_once(';')
                    .and_then(|(r, c)| Some((r.parse::<usize>().ok()?, c.parse::<usize>().ok()?)))
                {
                    if r > 0 && c > 0 {
                        response = Some((start, end + 1, r));
                        break;
                    }
                }
            }
            if let Some((start, end, position)) = response {
                pending.drain(start..end);
                row = position;
                break;
            }
        }
        self.decoder.feed(&pending);
        Ok(row)
    }

    fn redraw(&mut self, editor: &IdleEditor, prefix: &str) -> io::Result<()> {
        let handle = self.region.clone().unwrap();
        if !handle.lock().unwrap().active {
            handle.lock().unwrap().initial_row = self.cursor_row()?;
        }
        let (columns, height) = self.size()?;
        let mut region = handle.lock().unwrap();
        region.command_selection = self
            .completion
            .selection(editor, prefix.is_empty() && !region.queued);
        region.input(&editor.buffer, editor.caret, prefix, columns, height)
    }

    /// Poll turn edits type-ahead while the main thread runs the model and tools.
    pub(crate) fn poll_turn(
        &mut self,
        stop: &AtomicBool,
        cancelled: &AtomicBool,
    ) -> io::Result<()> {
        let mut next = std::mem::take(&mut self.next);
        let result = if self.region.is_some() {
            self.read_turn(&mut next, stop, cancelled)
        } else {
            (|| {
                while self.terminal
                    && !stop.load(Ordering::Acquire)
                    && !cancelled.load(Ordering::Acquire)
                {
                    let mut fd = libc::pollfd {
                        fd: 0,
                        events: 0,
                        revents: 0,
                    };
                    if unsafe { libc::poll(&mut fd, 1, 0) } < 0 {
                        let error = io::Error::last_os_error();
                        if error.kind() == io::ErrorKind::Interrupted {
                            continue;
                        }
                        return Err(error);
                    }
                    if fd.revents & (libc::POLLERR | libc::POLLNVAL) != 0 {
                        return Err(io::Error::from_raw_os_error(libc::EIO));
                    }
                    if fd.revents & libc::POLLHUP != 0 {
                        next.exit = true;
                        break;
                    }
                    self.service_consent(&mut next, cancelled)?;
                    std::thread::sleep(Duration::from_millis(20));
                }
                Ok(())
            })()
        };
        if result.is_err() || next.exit {
            self.consent = None;
            self.mcp_consent = None;
        }
        if result.is_err() {
            cancelled.store(true, Ordering::Release);
        }
        if self.region.is_some() && cancelled.load(Ordering::Acquire) {
            next.discard_typeahead();
            self.decoder = Decoder::default();
        }
        next.woken = false;
        // Keep the last turn's pane until its result and trace have been printed.
        self.next = next;
        result
    }

    fn read_turn(
        &mut self,
        next: &mut TurnInput,
        stop: &AtomicBool,
        cancelled: &AtomicBool,
    ) -> io::Result<()> {
        self.redraw(&next.editor, &next.prefix)?;
        while !stop.load(Ordering::Acquire) && !cancelled.load(Ordering::Acquire) {
            if self.service_mcp_consent(next, cancelled)?
                || self.service_consent(next, cancelled)?
            {
                continue;
            }
            let key = if let Some(key) = self.decoder.next() {
                Some(key)
            } else {
                let fd = self.tty.as_ref().unwrap().as_raw_fd();
                let ready = match poll_read(fd, 50) {
                    Ok(ready) => ready,
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                    Err(error) => return Err(error),
                };
                if ready > 0 {
                    let mut chunk = [0; 256];
                    let count = unsafe { libc::read(fd, chunk.as_mut_ptr().cast(), chunk.len()) };
                    if count == 0 {
                        next.exit = true;
                        return Ok(());
                    }
                    if count < 0 {
                        return Err(io::Error::last_os_error());
                    }
                    self.decoder.feed(&chunk[..count as usize]);
                    continue;
                }
                self.decoder.escape()
            };
            let handle = self.region.as_ref().unwrap().clone();
            let (columns, height) = self.size()?;
            let mut region = handle.lock().unwrap();
            // A key already taken from the decoder when the turn ends belongs to the next
            // prompt's draft; only interruption and Ctrl-L act on the finished turn.
            let ended = stop.load(Ordering::Acquire) || cancelled.load(Ordering::Acquire);
            let mut changed = !ended && region.tick_progress();
            if let Some(key) = key {
                let prompt = region.prompt();
                let completed = next.queued.is_none()
                    && self
                        .completion
                        .apply(&mut next.editor, &key, next.prefix.is_empty(), false);
                match if completed {
                    None
                } else {
                    next.apply(&key, &self.history, columns, &prompt)
                } {
                    Some("interrupt") if !ended => cancelled.store(true, Ordering::Release),
                    Some("clear") if !ended => region.clear()?,
                    _ => {}
                }
                region.queued = next.queued.is_some();
                region.command_selection = self
                    .completion
                    .selection(&next.editor, next.prefix.is_empty() && !region.queued);
                changed = true;
            }
            if ended || next.exit {
                break;
            }
            if changed || columns != region.width || height != region.height {
                region.input(
                    &next.editor.buffer,
                    next.editor.caret,
                    &next.prefix,
                    columns,
                    height,
                )?;
            }
        }
        Ok(())
    }

    fn regional_line(&mut self, wake: &mut dyn FnMut() -> bool) -> io::Result<Submission> {
        if self.raw.is_none() {
            self.raw = Some(Raw::enter_fd(self.tty.as_ref().unwrap().as_raw_fd())?);
        } else {
            eprint!("\x1b[?2004h");
        }
        self.region.as_ref().unwrap().lock().unwrap().queued = self.next.queued.is_some();
        if self.next.exit {
            self.next = TurnInput::default();
            self.region.as_ref().unwrap().lock().unwrap().collapse()?;
            return Ok(Submission::Eof);
        }
        if let Some(line) = self.next.queued.take() {
            self.remember(&line);
            self.completion = CommandCompletion::default();
            self.next = TurnInput::default();
            self.region.as_ref().unwrap().lock().unwrap().queued = false;
            self.region
                .as_ref()
                .unwrap()
                .lock()
                .unwrap()
                .submit(&line)?;
            self.redraw(&IdleEditor::default(), "")?;
            return Ok(Submission::Text(line));
        }
        let mut editor = std::mem::take(&mut self.next.editor);
        let mut prefix = std::mem::take(&mut self.next.prefix);
        self.redraw(&editor, &prefix)?;
        loop {
            let key = if let Some(key) = self.decoder.next() {
                key
            } else {
                let fd = self.tty.as_ref().unwrap().as_raw_fd();
                let ready = match poll_read(fd, 50) {
                    Ok(ready) => ready,
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                    Err(error) => return Err(error),
                };
                if ready == 0 {
                    if let Some(key) = self.decoder.escape() {
                        key
                    } else if wake() {
                        self.next.editor = editor;
                        self.next.prefix = prefix;
                        return Ok(Submission::Wake);
                    } else {
                        let (columns, height) = self.size()?;
                        let handle = self.region.as_ref().unwrap().lock().unwrap();
                        let resized = columns != handle.width || height != handle.height;
                        drop(handle);
                        if resized {
                            self.redraw(&editor, &prefix)?;
                        }
                        continue;
                    }
                } else {
                    let mut chunk = [0u8; 256];
                    let count = unsafe { libc::read(fd, chunk.as_mut_ptr().cast(), chunk.len()) };
                    if count == 0 {
                        self.region.as_ref().unwrap().lock().unwrap().collapse()?;
                        return Ok(Submission::Eof);
                    }
                    if count < 0 {
                        return Err(io::Error::last_os_error());
                    }
                    self.decoder.feed(&chunk[..count as usize]);
                    continue;
                }
            };
            if !self
                .completion
                .apply(&mut editor, &key, prefix.is_empty(), true)
            {
                let columns = self.size()?.0;
                let prompt = self.region.as_ref().unwrap().lock().unwrap().prompt();
                match editor.apply(&key, &self.history, columns, &prompt) {
                    Some("enter") => {
                        let line = editor.value();
                        if line.ends_with('\\') && !line.ends_with("\\\\") {
                            prefix.push_str(&line[..line.len() - 1]);
                            prefix.push('\n');
                            editor.replace("");
                            self.redraw(&editor, &prefix)?;
                            continue;
                        }
                        let line = prefix + &line;
                        self.remember(&line);
                        self.completion = CommandCompletion::default();
                        self.region
                            .as_ref()
                            .unwrap()
                            .lock()
                            .unwrap()
                            .submit(&line)?;
                        editor.replace("");
                        self.redraw(&editor, "")?;
                        return Ok(Submission::Text(line));
                    }
                    Some("interrupt" | "eof") => {
                        let interrupt = matches!(key, Key::Name("interrupt"));
                        self.region.as_ref().unwrap().lock().unwrap().collapse()?;
                        self.raw.take();
                        self.decoder = Decoder::default();
                        return Ok(if interrupt {
                            Submission::Interrupted
                        } else {
                            Submission::Eof
                        });
                    }
                    Some("clear") => self.region.as_ref().unwrap().lock().unwrap().clear()?,
                    _ => {}
                }
            }
            self.redraw(&editor, &prefix)?;
        }
    }
}

impl Drop for Input {
    fn drop(&mut self) {
        if let Some(region) = &self.region {
            let _ = region.lock().unwrap().collapse();
        }
        self.raw.take();
    }
}
fn draw(prompt: &str, editor: &IdleEditor) -> io::Result<()> {
    let text = display(&editor.value(), false, 0)
        .replace('\n', "↵")
        .replace('\t', "⇥");
    let before: String = editor.buffer[..editor.caret].iter().collect();
    let cursor = width(prompt) + width(&before.replace('\n', "↵").replace('\t', "⇥"));
    let _ = columns(2);
    eprint!("\r\x1b[2K{prompt}{text}\r");
    if cursor > 0 {
        eprint!("\x1b[{cursor}C")
    }
    io::stderr().flush()
}
fn read_key(
    reader: &mut io::BufReader<io::Stdin>,
    decoder: &mut Decoder,
    withdrawn: Option<&dyn Fn() -> bool>,
) -> io::Result<String> {
    Ok(
        match decoded_key(reader, decoder, withdrawn, &mut || false)? {
            Some(Key::Name(name)) => name.into(),
            Some(Key::Text(c)) => format!("text:{c}"),
            None => "escape".into(),
        },
    )
}
fn decoded_key(
    reader: &mut io::BufReader<io::Stdin>,
    decoder: &mut Decoder,
    withdrawn: Option<&dyn Fn() -> bool>,
    wake: &mut dyn FnMut() -> bool,
) -> io::Result<Option<Key>> {
    loop {
        if withdrawn.is_some_and(|withdrawn| withdrawn()) {
            return Ok(None);
        }
        if let Some(key) = decoder.next() {
            return Ok(Some(key));
        }
        if reader.buffer().is_empty() {
            let ready = match poll_read(0, 20) {
                Ok(ready) => ready,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            };
            if ready == 0 {
                if let Some(key) = decoder.escape() {
                    return Ok(Some(key));
                }
                if wake() {
                    return Ok(None);
                }
                continue;
            }
        }
        let mut bytes = [0; 256];
        let count = reader.read(&mut bytes)?;
        if count == 0 {
            return Ok(Some(Key::Name("eof")));
        }
        decoder.feed(&bytes[..count]);
    }
}
#[derive(Default)]
struct CommandCompletion {
    selected: usize,
    dismissed: bool,
}
impl CommandCompletion {
    fn selection(&self, editor: &IdleEditor, enabled: bool) -> Option<usize> {
        (enabled && !self.dismissed && editor.caret == editor.buffer.len()).then_some(self.selected)
    }
    fn apply(
        &mut self,
        editor: &mut IdleEditor,
        key: &Key,
        enabled: bool,
        dismiss_on_escape: bool,
    ) -> bool {
        let choices = if self.selection(editor, enabled).is_some() {
            command_choices(&editor.value())
        } else {
            Vec::new()
        };
        if !choices.is_empty() {
            match key {
                Key::Name("up") => {
                    self.selected = (self.selected + choices.len() - 1) % choices.len();
                    return true;
                }
                Key::Name("down") => {
                    self.selected = (self.selected + 1) % choices.len();
                    return true;
                }
                Key::Name("tab") => {
                    let label = &choices[self.selected.min(choices.len() - 1)].label;
                    let args = crate::chat::COMMANDS
                        .iter()
                        .any(|(name, arg, _)| name == label && !arg.is_empty());
                    editor.replace(&format!("{label}{}", if args { " " } else { "" }));
                    self.dismissed = true;
                    return true;
                }
                Key::Name("escape") if dismiss_on_escape => {
                    self.dismissed = true;
                    return true;
                }
                _ => {}
            }
        }
        self.selected = 0;
        self.dismissed = false;
        false
    }
}
fn command_choices(prefix: &str) -> Vec<Choice> {
    if !prefix.starts_with('/') {
        return Vec::new();
    }
    if prefix.starts_with("/fast ") {
        return ["/fast on", "/fast off"]
            .into_iter()
            .filter(|name| name.starts_with(prefix))
            .map(|name| Choice {
                label: name.into(),
                detail: String::new(),
                note: String::new(),
                disabled: false,
            })
            .collect();
    }
    if prefix.chars().any(char::is_whitespace) {
        return Vec::new();
    }
    crate::chat::COMMANDS
        .iter()
        .filter(|(name, _, _)| name.starts_with(prefix))
        .map(|(name, arg, description)| Choice {
            label: (*name).into(),
            detail: (*arg).into(),
            note: (*description).into(),
            disabled: false,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn raw_guard_restores_termios_when_stderr_has_no_reader() {
        const CHILD: &str = "REAGENT_TEST_RAW_STDERR";
        if std::env::var_os(CHILD).is_none() {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "terminal::tests::raw_guard_restores_termios_when_stderr_has_no_reader",
                ])
                .env(CHILD, "1")
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{} {}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            return;
        }
        let (mut master, mut slave) = (-1, -1);
        assert_eq!(
            unsafe {
                libc::openpty(
                    &mut master,
                    &mut slave,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                )
            },
            0
        );
        let mut before = unsafe { std::mem::zeroed::<libc::termios>() };
        assert_eq!(unsafe { libc::tcgetattr(slave, &mut before) }, 0);
        let (reader, writer) = io::pipe().unwrap();
        drop(reader);
        assert_eq!(unsafe { libc::dup2(writer.as_raw_fd(), 2) }, 2);
        let guard = Raw::enter_fd(slave).unwrap();
        let mut during = before;
        assert_eq!(unsafe { libc::tcgetattr(slave, &mut during) }, 0);
        assert_eq!(during.c_lflag & libc::ICANON, 0);
        drop(guard);
        let mut after = before;
        assert_eq!(unsafe { libc::tcgetattr(slave, &mut after) }, 0);
        // Restoring termios may mark pending input for reprocessing on Darwin.
        assert_eq!(
            after.c_lflag & !libc::PENDIN,
            before.c_lflag & !libc::PENDIN
        );
        assert_eq!(after.c_iflag, before.c_iflag);
        assert_eq!(after.c_oflag, before.c_oflag);
        assert_eq!(after.c_cc, before.c_cc);
        unsafe {
            libc::close(slave);
            libc::close(master);
        }
    }

    #[test]
    fn command_suggestions_share_help_and_accept_the_highlighted_match() {
        let mut editor = IdleEditor::default();
        let mut completion = CommandCompletion::default();
        assert_eq!(command_choices("/").len(), crate::chat::COMMANDS.len());
        for prefix in ["", "hello", "/unknown", "/context ", "/compact focus"] {
            assert!(command_choices(prefix).is_empty(), "{prefix:?}");
        }
        editor.replace("/co");
        let choices = command_choices(&editor.value());
        assert_eq!(
            choices
                .iter()
                .map(|choice| choice.label.as_str())
                .collect::<Vec<_>>(),
            ["/context", "/compact"]
        );
        assert!(!choices[0].note.is_empty());
        assert!(completion.apply(&mut editor, &Key::Name("up"), true, true));
        assert_eq!(completion.selected, 1);
        assert!(completion.apply(&mut editor, &Key::Name("tab"), true, true));
        assert_eq!(editor.value(), "/compact ");
        assert_eq!(completion.selection(&editor, true), None);
        assert!(!completion.apply(&mut editor, &Key::Text('f'), true, true));
        editor.replace("/fast o");
        assert!(completion.apply(&mut editor, &Key::Name("down"), true, true));
        assert!(completion.apply(&mut editor, &Key::Name("tab"), true, true));
        assert_eq!(editor.value(), "/fast off");
    }

    #[test]
    fn command_completion_respects_caret_prefix_and_escape_ownership() {
        let mut editor = IdleEditor::default();
        let mut completion = CommandCompletion::default();
        editor.replace("/co");
        editor.caret = 1;
        assert!(!completion.apply(&mut editor, &Key::Name("tab"), true, true));
        assert_eq!(editor.value(), "/co");
        editor.caret = editor.buffer.len();
        assert!(!completion.apply(&mut editor, &Key::Name("tab"), false, true));
        assert!(!completion.apply(&mut editor, &Key::Name("escape"), true, false));
        assert!(completion.apply(&mut editor, &Key::Name("escape"), true, true));
        assert_eq!(completion.selection(&editor, true), None);
        assert!(!completion.apply(&mut editor, &Key::Text('n'), true, true));
        assert_eq!(completion.selection(&editor, true), Some(0));
    }
}

/// Choice is one selectable terminal row.
pub struct Choice {
    pub label: String,
    pub detail: String,
    pub note: String,
    pub disabled: bool,
}
/// Selection separates a choice from cancellation and pipe fallback.
pub enum Selection {
    Chosen(usize),
    Cancelled,
    NotInteractive,
}

#[cfg(test)]
mod reader_failure_tests {
    use super::*;
    use std::os::fd::{AsRawFd, FromRawFd};
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};

    #[test]
    fn actual_regional_read_error_withdraws_the_human_owner_and_cancels_the_operation() {
        const CHILD: &str = "REAGENT_READER_FAILURE_CHILD";
        if std::env::var_os(CHILD).is_some() {
            let root = std::path::PathBuf::from(std::env::var_os("HOME").unwrap());
            std::fs::write(root.join("phase"), "opening Session").unwrap();
            let destination = tempfile::tempdir().unwrap();
            let script = root.join("script.json");
            let arguments = serde_json::json!({"path":destination.path()}).to_string();
            std::fs::write(&script, serde_json::to_vec(&serde_json::json!([
                {"blocks":[{"kind":"tool_call","call":{"call_id":"later-consent","name":"request_workspace_access","arguments":arguments}}]},
                {"blocks":[{"kind":"text","text":"settled after reader failure"}]},
                {"blocks":[{"kind":"tool_call","call":{"call_id":"after-eof","name":"request_workspace_access","arguments":arguments}}]},
                {"blocks":[{"kind":"text","text":"settled after EOF"}]}
            ])).unwrap()).unwrap();
            let api = crate::session_api::open_session(crate::session_api::SessionOptions {
                workspace: root.clone(),
                scripted: Some(script),
                ..Default::default()
            })
            .unwrap();
            let mut input = Input::new();
            assert!(input.terminal && input.region.is_some());
            input.bind_workspace_consent(&api).unwrap();
            let fault = std::fs::OpenOptions::new()
                .write(true)
                .open("/dev/tty")
                .unwrap();
            assert!(
                unsafe { libc::dup2(fault.as_raw_fd(), input.tty.as_ref().unwrap().as_raw_fd()) }
                    >= 0
            );
            std::fs::write(root.join("ready"), "").unwrap();
            let stop = AtomicBool::new(false);
            let cancelled = AtomicBool::new(false);
            let error = input.poll_turn(&stop, &cancelled).unwrap_err();
            assert_eq!(error.raw_os_error(), Some(libc::EBADF));
            assert!(cancelled.load(Ordering::Acquire));
            assert!(input.consent.is_none());
            std::fs::write(root.join("phase"), "settling after reader failure").unwrap();
            let run = api
                .send_message(
                    "after-error",
                    b"request a workspace after the reader failed",
                    crate::session_api::PlanMode::Keep,
                )
                .unwrap()
                .run
                .unwrap();
            assert_eq!(
                api.wait_run(&run).unwrap().result.unwrap().reply,
                b"settled after reader failure"
            );
            let entries = api.read_entries(None, 100).unwrap();
            assert!(entries.entries.iter().any(|entry| matches!(&entry.content,
                crate::session_api::EntryContent::Tool { outcome, .. } if !outcome.ok && outcome.code.bytes == b"permission_required"
            )));
            drop(input);
            let mut input = Input::new();
            input.bind_workspace_consent(&api).unwrap();
            input.redraw(&TurnInput::default().editor, "").unwrap();
            input.decoder = Decoder::default();
            input.decoder.feed(b"\x04");
            let eof_cancelled = AtomicBool::new(false);
            input.poll_turn(&stop, &eof_cancelled).unwrap();
            assert!(input.next.exit && input.consent.is_none());
            assert!(
                !eof_cancelled.load(Ordering::Acquire),
                "ordinary EOF withdraws the human role without cancelling work"
            );
            std::fs::write(root.join("phase"), "settling after EOF").unwrap();
            let run = api
                .send_message(
                    "after-eof",
                    b"later permission request after EOF",
                    crate::session_api::PlanMode::Keep,
                )
                .unwrap()
                .run
                .unwrap();
            let completed = api.wait_run(&run).unwrap();
            assert_eq!(completed.result.unwrap().reply, b"settled after EOF");
            assert!(!completed.cancel_requested);
            api.close().unwrap();
            drop(input);
            std::fs::write(
                root.join("finished"),
                "reader failed; EOF withdrew owner; later permission tools settled promptly",
            )
            .unwrap();
            let deadline = Instant::now() + Duration::from_secs(5);
            while !root.join("release").exists() {
                assert!(
                    Instant::now() < deadline,
                    "parent did not inspect restored tty"
                );
                std::thread::sleep(Duration::from_millis(5));
            }
            return;
        }
        let root = tempfile::tempdir().unwrap();
        let (mut master, mut slave) = (-1, -1);
        assert_eq!(
            unsafe {
                libc::openpty(
                    &mut master,
                    &mut slave,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                )
            },
            0
        );
        let mut master = unsafe { std::fs::File::from_raw_fd(master) };
        let slave = unsafe { std::fs::File::from_raw_fd(slave) };
        let mut original: libc::termios = unsafe { std::mem::zeroed() };
        assert_eq!(
            unsafe { libc::tcgetattr(slave.as_raw_fd(), &mut original) },
            0
        );
        let mut command = Command::new(std::env::current_exe().unwrap());
        command.args(["--exact", "terminal::reader_failure_tests::actual_regional_read_error_withdraws_the_human_owner_and_cancels_the_operation", "--nocapture"])
            .env_clear().env("PATH", "/usr/bin:/bin").env("HOME", root.path())
            .env("XDG_CACHE_HOME", root.path().join("cache")).env("TERM", "xterm").env(CHILD, "1")
            .stdin(slave.try_clone().unwrap()).stdout(Stdio::null()).stderr(slave.try_clone().unwrap());
        unsafe {
            command.pre_exec(|| {
                if libc::setsid() < 0 || libc::ioctl(0, libc::TIOCSCTTY as _, 0) < 0 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let mut child = command.spawn().unwrap();
        let mut deadline = Instant::now() + Duration::from_secs(30);
        let mut phase = String::from("starting child");
        let mut output = Vec::new();
        let mut sent = false;
        let mut restoration = None;
        let status = loop {
            if let Ok(current) = std::fs::read_to_string(root.path().join("phase")) {
                if !current.is_empty() && current != phase {
                    phase = current;
                    // Slow runner startup must not consume a later operation's stall deadline.
                    deadline = Instant::now() + Duration::from_secs(10);
                }
            }
            if !sent && root.path().join("ready").exists() {
                master.write_all(b"x\r").unwrap();
                sent = true;
            }
            if restoration.is_none() && root.path().join("finished").exists() {
                // Darwin can revoke the slave once its controlling Session leader exits.
                let mut restored: libc::termios = unsafe { std::mem::zeroed() };
                let result = unsafe { libc::tcgetattr(slave.as_raw_fd(), &mut restored) };
                restoration = Some(if result == 0 {
                    Ok(restored)
                } else {
                    Err(io::Error::last_os_error())
                });
                std::fs::write(root.path().join("release"), "").unwrap();
            }
            if poll_read(master.as_raw_fd(), 10).unwrap() != 0 {
                let mut bytes = [0; 4096];
                let read = master.read(&mut bytes).unwrap();
                output.extend_from_slice(&bytes[..read]);
            }
            if let Some(status) = child.try_wait().unwrap() {
                break status;
            }
            if Instant::now() >= deadline {
                child.kill().unwrap();
                child.wait().unwrap();
                panic!(
                    "reader failure stalled during {phase}: {}",
                    String::from_utf8_lossy(&output)
                );
            }
        };
        assert!(status.success(), "{}", String::from_utf8_lossy(&output));
        assert!(root.path().join("finished").exists());
        let restored = restoration
            .expect("tty restoration was inspected before the child exited")
            .expect("read restored tty attributes while its controlling Session is alive");
        assert_eq!(
            restored.c_lflag & (libc::ICANON | libc::ECHO),
            original.c_lflag & (libc::ICANON | libc::ECHO)
        );
    }
}

fn mcp_disclosure(call: &McpCallReview) -> [String; 6] {
    use std::fmt::Write as _;
    let escaped_json = |value: &serde_json::Value| {
        let json = value.to_string();
        let mut escaped = String::new();
        for ch in json.chars() {
            if (' '..='~').contains(&ch) {
                escaped.push(ch);
            } else {
                // Use JSON escapes for all non-ASCII, including bidi and zero-width characters.
                for part in ch.encode_utf16(&mut [0; 2]) {
                    write!(escaped, "\\u{part:04x}").unwrap();
                }
            }
        }
        escaped
    };
    let auth = match call.auth_mode {
        McpAuthMode::Anonymous => "anonymous",
        McpAuthMode::Bearer => "bearer",
    };
    [
        format!(
            "Server alias: {}",
            escaped_json(&call.server.as_str().into())
        ),
        format!("Endpoint: {}", escaped_json(&call.endpoint.as_str().into())),
        format!("Tool: {}", escaped_json(&call.tool.as_str().into())),
        format!("Authentication: {auth}"),
        format!("Arguments: {}", escaped_json(&call.arguments)),
        "Warning: this tool may write to an external system.".into(),
    ]
}

fn choice_row(
    option: &Choice,
    index: usize,
    selected: usize,
    columns: usize,
    color: bool,
) -> String {
    let row = format!(
        "{} {}  {:<17} {:<10} {}",
        if index == selected { "❯" } else { " " },
        index + 1,
        sanitize(&option.label),
        sanitize(&option.detail),
        sanitize(&option.note)
    );
    let row = truncate(row.trim_end(), columns.saturating_sub(1));
    if !color {
        return row;
    }
    if option.disabled {
        return format!("{DIM}{row}{RESET}");
    }
    if index == selected {
        return format!("{BOLD}{ACCENT}{row}{RESET}");
    }
    row
}
