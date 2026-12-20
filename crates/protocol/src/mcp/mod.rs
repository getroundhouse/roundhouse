//! The built-in servers share MCP framing. Only the serving process interprets a method and its arguments.

mod called;
mod message;
mod response;
mod server;
pub use called::Called;
pub use message::{
    Answer, CAPABILITIES_KEY, Code, Headers, LEGACY, Reply, Request, RpcError, Said, TASKS, VERSION, VERSION_KEY,
    call_of, task_in,
};
pub use response::Response;
pub use server::Server;
