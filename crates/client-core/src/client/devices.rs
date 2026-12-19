use protocol::client::devices;
use protocol::model::DeviceId;
use protocol::pairing::Device;

use super::{Connection, Result};

impl Connection {
    pub fn device_list(&self) -> Result<Vec<Device>> {
        Ok(self.call(devices::DeviceList)?.devices)
    }

    pub fn device_revoke(&self, id: &DeviceId) -> Result<()> {
        self.call(devices::DeviceRevoke { id: id.clone() })
    }
}
