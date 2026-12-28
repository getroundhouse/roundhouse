#![cfg(test)]
use super::harness::Harness;
use crate::held_output::HeldOutput;

#[tokio::test]
async fn pipes_held_open_share_one_limit_and_whats_read_is_said_before_the_exit() {
    let held = HeldOutput::new();
    let mut h = Harness::with_room_for(1, &HeldOutput::rules("thread/start"), held.options(), |_| {});
    held.given_up_on_once(h.room.path(), &mut h.rx).await;
}
