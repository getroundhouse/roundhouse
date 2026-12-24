//! Each app supplies the credentials and startup steps for one hub. The rRPC driver reconnects on the link's
//! thread. The selected connection accepts rRPC calls while legacy requests wait for the records to catch up.

#[cfg(all(test, unix))]
mod admission_tests;
mod connect;
mod handle;
mod linker;
#[cfg(test)]
mod tests;
mod waits;

pub use connect::{Connect, Lost, Refused};
pub use handle::Link;
pub use rrpc_runtime::reconnect::State as LinkState;
pub use waits::Waits;
