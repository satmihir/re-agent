use serde_json::Value;

/// Session owns a conversation and its runtime bindings.
pub struct Session {
    pub config: Value,
    pub history: Vec<Value>,
    pub tools: crate::tools::ToolState,
    pub provider: crate::provider::Provider,
    pub trace: crate::trace::Trace,
    pub region: Option<crate::terminal::RegionHandle>,
    pub state: Value,
    /// api publishes observations without sharing the mutable Session with callers.
    pub(crate) api: Option<crate::session_api::RunObserver>,
}

impl Session {
    /// Returns the root's dispatch declarations with the effective planning restriction.
    pub(crate) fn tool_specs(&self) -> Value {
        self.tool_specs_for(&self.config)
    }

    /// Describes a request under staged configuration without transferring live authority.
    pub(crate) fn tool_specs_for(&self, config: &Value) -> Value {
        if let Some(mcp) = &self.tools.mcp {
            return crate::tools::specs_with_mcp(
                config,
                &mcp.aliases(),
                self.state["plan"] == true,
                self.tools.mcp_invocation,
            );
        }
        crate::tools::specs(config)
    }
}
