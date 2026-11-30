//! How one frame crosses a connection, which the protocol that has the connection says.

use std::io;

use delivery::Frame;

use crate::request::Unread;

/// Reads a connection a frame at a time, in the protocol's own form.
pub trait Reads<In>: Send {
    /// The next frame, or `None` once the other end has closed. A frame whose message can't be read is given with
    /// why, and the connection stays open.
    fn read(&mut self) -> impl Future<Output = io::Result<Option<Frame<Result<In, Unread>>>>> + Send;
}

/// Writes a connection a frame at a time, in the protocol's own form.
pub trait Writes<Out>: Send {
    fn write(&mut self, frame: &Frame<Out>) -> impl Future<Output = io::Result<()>> + Send;
}
