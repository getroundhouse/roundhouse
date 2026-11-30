use crate::Connection;

use super::super::{Serving, World, serve};

/// A client of a fake hub serving `world`, with the fixture that keeps the hub and its directory alive.
pub(super) fn served(world: World) -> ((Serving, tempfile::TempDir), Connection) {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("hub");
    let serving = serve(&socket, world);
    let client = Connection::connect(&socket, "test").unwrap();
    ((serving, dir), client)
}
