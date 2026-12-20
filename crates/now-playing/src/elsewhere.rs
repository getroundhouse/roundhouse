pub const PAUSES: bool = false;

pub enum Paused {}

pub fn pause() -> Option<Paused> {
    None
}

#[expect(clippy::needless_pass_by_value, reason = "every platform's takes its `Paused`, which is the pause it ends")]
pub fn play_again(paused: Paused) {
    match paused {}
}
