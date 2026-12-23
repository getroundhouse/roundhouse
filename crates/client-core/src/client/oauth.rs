use crate::Hub;

impl Hub {
    pub fn has_mcp_oauth(&self) -> bool {
        self.ready().is_ok_and(|connection| connection.ready_application().is_ok())
    }
}
