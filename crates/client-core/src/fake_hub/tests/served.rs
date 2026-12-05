use crate::Connection;

use super::super::{Serving, World, serve};
use crate::stand_in_hub;

pub(super) fn served(world: World) -> ((Serving, tempfile::TempDir), Connection) {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("hub");
    let serving = serve(&socket, world);
    let client = stand_in_hub::connect_at(&socket, "test").unwrap();
    ((serving, dir), client)
}
