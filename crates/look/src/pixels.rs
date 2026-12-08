#[expect(clippy::cast_precision_loss, reason = "an image's side is far below where an f32 loses whole pixels")]
pub fn pixels(side: u32) -> f32 {
    side as f32
}
