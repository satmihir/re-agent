use super::*;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const TIMEOUT: Duration = Duration::from_secs(120);

/// Gives the registered human access to one opening's exact pending MCP requests.
#[derive(Clone)]
pub struct McpConsentApi {
    owner: Arc<Owner>,
}

struct Owner {
    shared: Weak<Shared>,
}

#[derive(Default)]
pub(super) struct Consent {
    owner: Weak<Owner>,
    pending: Option<Pending>,
    receipts: Vec<McpConsentReceipt>,
}

struct Pending {
    request: McpConsentRequest,
    cancellation: Arc<AtomicBool>,
    deadline: Instant,
    answer: Option<McpDecision>,
}

impl Drop for Owner {
    fn drop(&mut self) {
        let Some(shared) = self.shared.upgrade() else {
            return;
        };
        let mut state = shared.state.lock().unwrap();
        if std::ptr::eq(state.mcp_consent.owner.as_ptr(), self) {
            retire(&mut state);
            shared.changed.notify_all();
        }
    }
}

impl SessionApi {
    /// Registers an independent, one-opening human owner for MCP consent.
    pub fn register_mcp_consent(&self) -> Result<McpConsentApi, ApiError> {
        let shared = &self.client.shared;
        let mut state = shared.state.lock().unwrap();
        if state.closing || state.closed {
            return Err(error("unavailable", "Session is closing or closed"));
        }
        if state.mcp_consent.owner.strong_count() != 0 {
            return Err(error(
                "conflict",
                "this opening already has an MCP consent owner",
            ));
        }
        retire(&mut state);
        let owner = Arc::new(Owner {
            shared: Arc::downgrade(shared),
        });
        state.mcp_consent.owner = Arc::downgrade(&owner);
        shared.changed.notify_all();
        Ok(McpConsentApi { owner })
    }
}

impl McpConsentApi {
    fn shared(&self) -> Result<Arc<Shared>, ApiError> {
        self.owner
            .shared
            .upgrade()
            .ok_or_else(|| error("unavailable", "Session opening is no longer retained"))
    }

    fn authorize(&self, state: &State) -> Result<(), ApiError> {
        if !state.mcp_consent.owner.ptr_eq(&Arc::downgrade(&self.owner)) {
            return Err(error(
                "permission_denied",
                "this guard does not own this opening's MCP consent",
            ));
        }
        Ok(())
    }

    /// Reads reviewable content without exposing it in snapshots or events.
    pub fn get_pending_mcp_call(&self) -> Result<Option<McpConsentRequest>, ApiError> {
        let shared = self.shared()?;
        let state = shared.state.lock().unwrap();
        self.authorize(&state)?;
        Ok(state
            .mcp_consent
            .pending
            .as_ref()
            .filter(|p| p.answer.is_none() && live(&state, p))
            .map(|p| p.request.clone()))
    }

    /// Records an exact answer; an identical retry returns the receipt without creating another permit.
    pub fn resolve_mcp_call(
        &self,
        request_id: &str,
        approval: &McpApprovalRef,
        decision: McpDecision,
    ) -> Result<McpConsentReceipt, ApiError> {
        let shared = self.shared()?;
        let mut state = shared.state.lock().unwrap();
        self.authorize(&state)?;
        if request_id.trim().is_empty() || request_id.len() > 128 {
            return Err(error(
                "invalid_argument",
                "request_id must be nonblank and at most 128 bytes",
            ));
        }
        if let Some(receipt) = state
            .mcp_consent
            .receipts
            .iter()
            .find(|r| r.request_id == request_id)
        {
            if receipt.approval != *approval || receipt.decision != decision {
                return Err(error(
                    "conflict",
                    "request_id was already used with another MCP decision",
                ));
            }
            return Ok(receipt.clone());
        }
        let pending = state
            .mcp_consent
            .pending
            .as_ref()
            .filter(|p| p.request.approval == *approval)
            .ok_or_else(stale)?;
        if !live(&state, pending) {
            withdraw(&mut state);
            shared.changed.notify_all();
            return Err(stale());
        }
        if pending.answer.is_some() {
            return Err(stale());
        }
        if state.mcp_consent.receipts.len() >= MAX_COMMANDS {
            return Err(error(
                "resource_exhausted",
                "MCP decision receipt storage is full for this owner",
            ));
        }
        let receipt = McpConsentReceipt {
            request_id: request_id.into(),
            approval: approval.clone(),
            decision,
        };
        state.mcp_consent.receipts.push(receipt.clone());
        if decision == McpDecision::AllowOnce {
            state.mcp_consent.pending.as_mut().unwrap().answer = Some(decision);
        } else {
            state.mcp_consent.pending = None;
        }
        state.changed(EventKind::McpConsentChanged { pending: false });
        shared.changed.notify_all();
        Ok(receipt)
    }
}

fn stale() -> ApiError {
    error(
        "conflict",
        "MCP approval no longer identifies an undecided live request",
    )
}

fn live(state: &State, pending: &Pending) -> bool {
    !state.closing
        && !state.closed
        && state.mcp_consent.owner.strong_count() != 0
        && !pending.cancellation.load(Ordering::Acquire)
        && state.snapshot.active_conversation_run.as_ref() == Some(&pending.request.approval.run)
        && Instant::now() < pending.deadline
}

/// Returns the only MCP consent status visible to ordinary observers.
pub(super) fn pending(state: &State) -> bool {
    state
        .mcp_consent
        .pending
        .as_ref()
        .is_some_and(|p| p.answer.is_none())
}

fn withdraw(state: &mut State) {
    if state
        .mcp_consent
        .pending
        .take()
        .is_some_and(|p| p.answer.is_none())
    {
        state.changed(EventKind::McpConsentChanged { pending: false });
    }
}

/// Revokes both the pending request and any unclaimed answer for the named Run.
pub(super) fn invalidate_run(state: &mut State, run: &RunRef) {
    if state
        .mcp_consent
        .pending
        .as_ref()
        .is_some_and(|p| p.request.approval.run == *run)
    {
        withdraw(state);
    }
}

/// Drops opening-local human ownership and receipts when the opening is retired.
pub(super) fn retire(state: &mut State) {
    withdraw(state);
    state.mcp_consent = Consent::default();
}

impl RunObserver {
    /// Claims a registered read or waits for one-time approval in the active conversation Run.
    pub(crate) fn request_mcp_consent(
        &self,
        call: McpCallReview,
        registered_read: bool,
        revalidate: impl FnOnce(&McpConsentRequest) -> bool,
    ) -> Result<McpConsentRequest, ApiError> {
        if self.kind != RunKind::Conversation {
            return Err(error(
                "permission_denied",
                "MCP consent requires an active conversation Run",
            ));
        }
        request_consent(
            &self.shared,
            &self.run_id,
            call,
            registered_read,
            TIMEOUT,
            revalidate,
        )
    }
}

fn request_consent(
    shared: &Shared,
    run_id: &str,
    call: McpCallReview,
    registered_read: bool,
    timeout: Duration,
    revalidate: impl FnOnce(&McpConsentRequest) -> bool,
) -> Result<McpConsentRequest, ApiError> {
    if !call.arguments.is_object()
        || call.arguments.to_string().len() > 16 * 1024
        || serde_json::to_vec(&call).map_or(true, |bytes| bytes.len() > 31 * 1024)
    {
        return Err(error(
            "invalid_argument",
            "MCP request cannot be reviewed in full",
        ));
    }
    let refused = || {
        error(
            "permission_denied",
            "MCP call was not approved for dispatch",
        )
    };
    let mut state = shared.state.lock().unwrap();
    if state.closing || state.closed || state.mcp_consent.owner.strong_count() == 0 {
        return Err(refused());
    }
    if state.mcp_consent.pending.is_some() {
        return Err(error(
            "conflict",
            "another MCP call is already awaiting consent",
        ));
    }
    let run = state
        .snapshot
        .active_conversation_run
        .as_ref()
        .filter(|run| run.run_id == run_id)
        .ok_or_else(refused)?
        .clone();
    let cancellation = state.commands[state.find_run(&run)?]
        .work
        .message()
        .unwrap()
        .cancellation
        .clone();
    if cancellation.load(Ordering::Acquire) {
        return Err(refused());
    }
    let deadline = Instant::now() + timeout;
    let wall = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        + timeout;
    let approval = McpApprovalRef {
        approval_id: uuid::Uuid::new_v4().to_string(),
        run,
        deadline_at_ms: wall.as_millis().try_into().unwrap_or(u64::MAX),
    };
    let request = McpConsentRequest {
        approval: approval.clone(),
        call,
    };
    // Claim under the same Run and owner checks, without publishing a pending request.
    if registered_read {
        return Ok(request);
    }
    state.mcp_consent.pending = Some(Pending {
        request,
        cancellation,
        deadline,
        answer: None,
    });
    state.changed(EventKind::McpConsentChanged { pending: true });
    shared.changed.notify_all();
    let candidate = loop {
        let p = state
            .mcp_consent
            .pending
            .as_ref()
            .filter(|p| p.request.approval == approval)
            .ok_or_else(refused)?;
        if !live(&state, p) {
            withdraw(&mut state);
            shared.changed.notify_all();
            return Err(refused());
        }
        if p.answer == Some(McpDecision::AllowOnce) {
            break p.request.clone();
        }
        // SIGINT can flip the Run token without waking this condition variable.
        let wait = deadline
            .saturating_duration_since(Instant::now())
            .min(Duration::from_millis(20));
        state = shared.changed.wait_timeout(state, wait).unwrap().0;
    };
    drop(state);
    let valid = revalidate(&candidate);
    let mut state = shared.state.lock().unwrap();
    let p = state
        .mcp_consent
        .pending
        .as_ref()
        .filter(|p| p.request.approval == approval)
        .ok_or_else(refused)?;
    if !valid || !live(&state, p) {
        withdraw(&mut state);
        shared.changed.notify_all();
        return Err(refused());
    }
    // Claim ends the withdrawal window. Return the stored payload, not caller-supplied data.
    Ok(state.mcp_consent.pending.take().unwrap().request)
}

#[cfg(test)]
mod tests;
