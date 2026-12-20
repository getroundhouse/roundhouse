use super::EventBody;
use crate::capability::Capabilities;

impl EventBody {
    /// A run says it on its start.
    pub fn claims(&self) -> Option<&Capabilities> {
        let EventBody::AgentStarted { capabilities, .. } = self else { return None };
        capabilities.as_deref()
    }
}
