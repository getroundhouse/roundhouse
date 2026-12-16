use std::collections::HashMap;
use std::sync::Arc;

use rrpc_core::{Error, Result};
use tokio::sync::Mutex;

/// Keep only active keys and those with an uncertain outcome on this connection.
#[derive(Default)]
pub(crate) struct Lanes(HashMap<Vec<u8>, Arc<Mutex<bool>>>);

impl Lanes {
    pub(crate) fn lane(&mut self, key: Vec<u8>, capacity: usize) -> Result<Arc<Mutex<bool>>> {
        if let Some(lane) = self.0.get(&key) {
            return Ok(lane.clone());
        }
        self.0.retain(|_, lane| Arc::strong_count(lane) > 1 || lane.try_lock().is_ok_and(|busy| *busy));
        if self.0.len() >= capacity {
            return Err(Error::Overloaded);
        }
        Ok(self.0.entry(key).or_default().clone())
    }
}
