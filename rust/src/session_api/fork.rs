use super::*;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Selects a saved transcript prefix ending immediately after the chosen Entry.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedForkBoundary {
    /// history_revision comes from the SavedEntryPage containing the selected Entry.
    pub history_revision: String,
    /// position is the selected Entry's zero-based index plus one.
    pub position: u64,
}

/// Forks a private saved checkpoint without opening or changing its source; `None` selects latest.
pub fn fork_saved_session(
    session_id: &str,
    boundary: Option<SavedForkBoundary>,
    options: SessionOptions,
) -> Result<SessionApi, ApiError> {
    crate::checkpoint::directory(session_id).map_err(|e| error("invalid_argument", e))?;
    let (_, mut saved) = crate::checkpoint::read(session_id).ok_or_else(|| {
        error(
            "not_found",
            format!("no readable saved Session {session_id}"),
        )
    })?;
    let mut history = saved["history"].take();
    let len = history.as_array().map_or(0, Vec::len);
    let end = if let Some(boundary) = boundary {
        if boundary.history_revision != saved::history_revision(session_id, &history) {
            return Err(error(
                "cursor_expired",
                "saved history changed; restart paging",
            ));
        }
        usize::try_from(boundary.position)
            .ok()
            .filter(|end| (1..=len).contains(end))
            .ok_or_else(|| {
                error(
                    "invalid_argument",
                    "fork position must follow a retained Entry",
                )
            })?
    } else {
        if !matches!(saved["phase"].as_str(), Some("idle" | "terminal"))
            || !saved["pending_submission"].is_null()
        {
            return Err(error(
                "unsafe_context",
                "latest saved history is not settled",
            ));
        }
        len
    };
    let mut entries = history
        .as_array_mut()
        .map(std::mem::take)
        .unwrap_or_default();
    entries.truncate(end);
    let workspace = saved["active"]
        .as_str()
        .filter(|root| !root.is_empty())
        .or_else(|| saved["launch"].as_str())
        .unwrap(); // The checkpoint parser requires a launch workspace.
    Seed {
        workspace: workspace.into(),
        identity: None,
        entries,
    }
    .open(options)
}

impl SessionApi {
    /// Forks an idle live Session through the Entry immediately before `boundary`, or through latest if absent.
    pub fn fork(
        &self,
        boundary: Option<EntryCursor>,
        options: SessionOptions,
    ) -> Result<SessionApi, ApiError> {
        let seed = {
            let shared = &self.client.shared;
            let mut state = shared.state.lock().unwrap();
            if state.closing || state.closed {
                return Err(error("closed", "source Session is closing or closed"));
            }
            if state.snapshot().lifecycle == SessionLifecycle::Running
                || state.fork_capture.is_some()
            {
                return Err(error("busy", "fork requires an idle source Session"));
            }
            if state.snapshot.persistence_error.is_some() {
                return Err(error(
                    "persistence_failure",
                    "source Session has an unresolved save failure",
                ));
            }
            let summary = &state.snapshot.context;
            let len = summary.entry_count as usize;
            let end = match boundary {
                Some(cursor) => {
                    let end = observations::position(
                        &state.snapshot.session,
                        &cursor.session,
                        summary.history_generation,
                        cursor.generation,
                        cursor.position,
                        len,
                    )?;
                    if end == 0 {
                        return Err(error(
                            "invalid_argument",
                            "fork position must follow a retained Entry",
                        ));
                    }
                    end
                }
                None => len,
            };
            state.fork_capture = Some(Capture::Requested(end));
            shared.changed.notify_all();
            loop {
                if matches!(state.fork_capture, Some(Capture::Ready(_))) {
                    let Some(Capture::Ready(seed)) = state.fork_capture.take() else {
                        unreachable!()
                    };
                    break seed;
                }
                if state.closed {
                    return Err(error("closed", "source Session closed before fork capture"));
                }
                state = shared.changed.wait(state).unwrap();
            }
        };
        seed.open(options)
    }
}

/// Capture lets the idle owner copy history before it accepts more work, without a transcript cache.
pub(super) enum Capture {
    Requested(usize),
    Ready(Seed),
}

/// Seed owns only the one selected prefix and its source's current workspace.
pub(super) struct Seed {
    workspace: PathBuf,
    identity: Option<(u64, u64)>,
    entries: Vec<Value>,
}

impl Seed {
    /// Takes the selected prefix from the owner without copying runtime bindings.
    pub(super) fn capture(session: &Session, end: usize) -> Self {
        Self {
            workspace: session.tools.workspace.root.clone(),
            identity: session.tools.workspace.opened_identity(),
            entries: session.history[..end].to_vec(),
        }
    }

    fn open(mut self, mut options: SessionOptions) -> Result<SessionApi, ApiError> {
        if !self.workspace.is_absolute() && (!options.tool_free || options.image_generation) {
            return Err(error(
                "unavailable",
                "source Session has no absolute workspace for tools",
            ));
        }
        options.workspace.clone_from(&self.workspace);
        let mut seen = serde_json::Map::new();
        for entry in &mut self.entries {
            if let Some(assistant) = entry["assistant"].as_object_mut() {
                // Never send old instructions, schemas, or signed provider state as the new prefix.
                assistant.shift_remove("native");
                assistant.shift_remove("response_id");
                if let Some(blocks) = assistant.get_mut("blocks").and_then(Value::as_array_mut) {
                    blocks.retain(|block| {
                        !matches!(
                            block["kind"].as_str(),
                            Some("thinking" | "reasoning" | "redacted_thinking" | "native")
                        )
                    });
                }
            }
            if let Some(id) = entry["tool"]["call_id"].as_str() {
                // Reserve only prefix call IDs: the checkpoint and future ToolResults need unique IDs.
                seen.insert(id.into(), Value::Bool(true));
            }
        }
        // Rebuild from the prefix, never from a source handoff, GC projection, or trace.
        let handoff = crate::chat::model_switch::handoff(&self.entries)
            .map_err(|reason| error("unsafe_context", reason))?;
        open_options(
            options,
            Some(History {
                workspace: self.workspace,
                identity: self.identity,
                entries: self.entries,
                handoff,
                seen: seen.into(),
            }),
        )
    }
}

/// History holds validated inherited Entries and their provider-independent request projection.
pub(super) struct History {
    workspace: PathBuf,
    identity: Option<(u64, u64)>,
    entries: Vec<Value>,
    handoff: Value,
    seen: Value,
}

impl History {
    /// Seeds only the transcript, leaving the fresh owner's runtime state and authority intact.
    pub(super) fn install(self, session: &mut Session) -> Result<(), ApiError> {
        let workspace = &session.tools.workspace;
        if workspace.root != self.workspace
            || (workspace.opened_identity().is_some()
                && self.identity.is_some_and(|identity| {
                    workspace
                        .check_destination(&self.workspace, identity)
                        .is_err()
                }))
        {
            return Err(error(
                "unavailable",
                "source workspace changed before fork launch",
            ));
        }
        session.history = self.entries;
        session.state["handoff"] = self.handoff;
        session.state["seen_calls"] = self.seen;
        Ok(())
    }
}
