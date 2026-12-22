use protocol::attachment::{Attachment, MediaType};

use super::*;

fn kept(id: &str) -> Attachment {
    Attachment { id: id.into(), name: format!("{id}.txt"), media_type: MediaType::Text, size_bytes: 4 }
}

#[test]
fn files_no_longer_waited_for_come_back_as_nothing() {
    let read = || ReadBack(vec![(kept("chat"), Ok(b"the chat's".to_vec()))]);

    assert!(read().came_back(&[]).is_none(), "nothing's waited for");
    assert!(read().came_back(&[kept("chat"), kept("other")]).is_none(), "others are waited for too");
}

#[test]
fn a_read_the_connection_cut_off_comes_back_as_nothing() {
    let cut_off = ReadBack(vec![
        (kept("chat"), Ok(b"the chat's".to_vec())),
        (kept("more"), Err(rrpc::Error::Disconnected.into())),
    ]);

    assert!(cut_off.came_back(&[kept("chat"), kept("more")]).is_none());
}
