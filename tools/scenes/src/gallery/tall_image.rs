//! An image taller than one of the GPU's textures holds, which only the real renderer refuses, so what's drawn of it
//! is checked here, where the gallery draws with it: in the file tab, and in a reply and opened from it.

use std::io::Cursor;

use gpui_kit::px;
use image::{Rgba, RgbaImage};
use protocol::model::WorktreeFiles;
use test_hub::TestHub;

use super::frame::FILE;
use super::screens::FOCUS;
use super::steps::{Screen, Step};
use super::worktree;
use super::worlds::diff;

const BOARD: &str = ".context/gallery/board.png";

/// Taller than the 16,384 pixels a Mac's GPU holds in one texture, and wider than one of the tiles it's drawn from.
const SIZE: (u32, u32) = (1090, 16_800);
const CARD: u32 = 600;
/// A colour nothing else in the window has, so the mark is found wherever the image is drawn.
const MARK: Rgba<u8> = Rgba([0x2f, 0xc4, 0xb2, 0xff]);
/// The mark's top left, in the last card.
const MARK_AT: (u32, u32) = (900, SIZE.1 - 160);

const PANE: Rgba<u8> = Rgba([0x15, 0x13, 0x12, 0xff]);
const RAISED: Rgba<u8> = Rgba([0x1a, 0x17, 0x15, 0xff]);
const EDGE: Rgba<u8> = Rgba([0x2a, 0x26, 0x24, 0xff]);
const TEXT: Rgba<u8> = Rgba([0x8a, 0x84, 0x7f, 0xff]);
const FAINT: Rgba<u8> = Rgba([0x4a, 0x45, 0x41, 0xff]);
const STRIPES: [Rgba<u8>; 4] = [
    Rgba([0x3f, 0xb9, 0x50, 0xff]),
    Rgba([0xd8, 0x9a, 0x3a, 0xff]),
    Rgba([0xd0, 0x4a, 0x4a, 0xff]),
    Rgba([0x4a, 0x8f, 0xd0, 0xff]),
];

/// The pane's colour but for each of `spans`, which is its left, its width and its colour.
fn row(spans: &[(u32, u32, Rgba<u8>)]) -> Vec<u8> {
    let mut row = PANE.0.repeat(SIZE.0 as usize);
    for (left, width, colour) in spans {
        for pixel in row.as_chunks_mut::<4>().0.iter_mut().skip(*left as usize).take(*width as usize) {
            *pixel = colour.0;
        }
    }
    row
}

/// A card's row `y`, with a stripe of the card's colour down its left, a heading and eight lines.
fn card_row(card: u32, y: u32, last: bool) -> Vec<u8> {
    let (left, across) = (40, SIZE.0 - 80);
    if !(40..CARD - 40).contains(&y) {
        return row(&[]);
    }
    if y == 40 || y == CARD - 41 {
        return row(&[(left, across, EDGE)]);
    }
    let stripe = STRIPES[card as usize % STRIPES.len()];
    let mut spans =
        vec![(left, 1, EDGE), (left + 1, 6, stripe), (left + 7, across - 8, RAISED), (left + across - 1, 1, EDGE)];
    if (80..92).contains(&y) {
        spans.push((80, 240 + 30 * (card % 5), TEXT));
    }
    if let Some(line) = (0..8).find(|line| (140 + 44 * line..148 + 44 * line).contains(&y)) {
        spans.push((80, 420 + 60 * ((card + line) % 7), FAINT));
    }
    if last && (MARK_AT.1 % CARD..MARK_AT.1 % CARD + 40).contains(&y) {
        spans.push((MARK_AT.0, 120, MARK));
    }
    row(&spans)
}

/// Cards down a board, with [`MARK`] in the last. Made a row at a time, since a pixel at a time takes seconds.
#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
fn board() -> RgbaImage {
    let cards = SIZE.1 / CARD;
    let rows = (0..cards).flat_map(|card| (0..CARD).map(move |y| card_row(card, y, card + 1 == cards)));
    RgbaImage::from_raw(SIZE.0, SIZE.1, rows.flatten().collect()).unwrap()
}

#[expect(clippy::unwrap_used, reason = "a broken fixture must stop the capture")]
fn board_png() -> Vec<u8> {
    let mut png = Cursor::new(Vec::new());
    board().write_to(&mut png, image::ImageFormat::Png).unwrap();
    png.into_inner()
}

fn tall_image() -> TestHub {
    let hub = diff();
    let paths = vec![BOARD.to_string(), worktree::PICTURE.to_string()];
    let listed = WorktreeFiles { paths, folders: Vec::new(), truncated: false };
    hub.set_worktree_folder(".context/gallery", listed);
    hub.set_worktree_file(BOARD, worktree::png(board_png()));
    hub
}

pub(crate) const SCREENS: &[Screen] = &[Screen {
    name: "image-zoomed",
    hub: Some(tall_image),
    frame: FILE,
    // At its own pixels, and then as far down as it goes, which is far past where one texture would end.
    steps: &[
        Step::Select(FOCUS),
        Step::AllFiles,
        Step::Click("all-folder-.context"),
        Step::WaitFor("all-folder-.context/gallery"),
        Step::Click("all-folder-.context/gallery"),
        Step::ViewFile(BOARD),
        Step::Press("secondary-0"),
        Step::WheelDown(image_view::VIEW_ID, px(100_000.0)),
        Step::MoveAway,
    ],
}];

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use gpui_kit::PlatformTextSystem;
    use image::GenericImageView as _;
    use protocol::attachment::MediaType;

    use super::*;
    use crate::gallery::capture;
    use crate::gallery::frame::{CHAT, Frame};
    use crate::gallery::image_chats::pointing;
    /// Known by where each starts in the reply.
    const ALONE: &str = "linked-image/18";
    const AMONG_WORDS: &str = "linked-image/66";

    /// The board alone on a line, where it's as wide as it is and far taller than the window, and among words, where
    /// it's as tall as the text, so all of it is there to click.
    fn pointed_at() -> TestHub {
        let reply =
            format!("The whole board:\n\n![The board]({BOARD})\n\nIt is ![the board again]({BOARD}) for short.");
        let starts: Vec<String> = reply.match_indices("![").map(|(at, _)| format!("linked-image/{at}")).collect();
        assert_eq!(starts, [ALONE, AMONG_WORDS], "each is known by where it starts in the reply");
        pointing("Show me the whole board.", &reply, vec![(BOARD, MediaType::Png, board_png())])
    }

    /// The chat is at its end, so the foot of the board alone on its line is in the window.
    const IN_A_REPLY: Screen = Screen {
        name: "tall-image-in-a-reply",
        hub: Some(pointed_at),
        frame: CHAT,
        steps: &[Step::Select(FOCUS), Step::WaitFor(ALONE)],
    };

    /// Opened from the reply, at its own pixels, and then as far down as it goes, once it's drawn from its tiles.
    const OPENED_FROM_A_REPLY: Screen = Screen {
        name: "tall-image-opened-from-a-reply",
        hub: Some(pointed_at),
        frame: Frame::Dialog,
        steps: &[
            Step::Select(FOCUS),
            Step::WaitFor(AMONG_WORDS),
            Step::Click(AMONG_WORDS),
            Step::WaitFor("opened-in-tiles"),
            Step::Press("secondary-0"),
            Step::WheelDown(image_view::VIEW_ID, px(100_000.0)),
            Step::MoveAway,
        ],
    };

    /// At its own pixels each is on one of the screen's, so what's drawn is the image's pixels exactly, across the
    /// edges of the tiles it's drawn from, which meet 416 pixels above its foot and 66 from its right.
    #[test]
    fn an_image_taller_than_a_texture_is_drawn_to_its_foot_pixel_for_pixel() {
        drawn_to_its_foot(&SCREENS[0]);
    }

    /// The same view as the file tab's, so it's the same picture of the board's foot.
    #[test]
    fn an_image_taller_than_a_texture_opens_from_a_reply_and_is_drawn_to_its_foot_pixel_for_pixel() {
        drawn_to_its_foot(&OPENED_FROM_A_REPLY);
    }

    /// In the reply it's drawn from a smaller copy, so its mark is there, and not pixel for pixel.
    #[test]
    fn an_image_taller_than_a_texture_is_drawn_in_a_reply() {
        let text_system: Arc<dyn PlatformTextSystem> = Arc::new(gpui_platform_apple::AppleTextSystem::new());

        let (picture, problems) = capture::take(&IN_A_REPLY, &text_system);

        assert_eq!(problems, Vec::<String>::new());
        let marked = picture.image.pixels().filter(|pixel| **pixel == MARK).count();
        assert!(marked > 1000, "the mark at the image's foot is drawn, in {marked} pixels");
    }

    fn drawn_to_its_foot(screen: &Screen) {
        let text_system: Arc<dyn PlatformTextSystem> = Arc::new(gpui_platform_apple::AppleTextSystem::new());
        let board = board();

        let (picture, problems) = capture::take(screen, &text_system);

        assert_eq!(problems, Vec::<String>::new());
        let drawn = picture.image;
        let marks = drawn.enumerate_pixels().find(|(_, _, pixel)| **pixel == MARK);
        let (x, y, _) = marks.expect("the mark at the image's foot is drawn");
        let (left, rows) = (x - MARK_AT.0, 1000);
        let foot = board.view(0, SIZE.1 - rows, SIZE.0, rows).to_image();
        let drawn_foot = drawn.view(left, y + (SIZE.1 - MARK_AT.1) - rows, SIZE.0, rows).to_image();
        let differs = drawn_foot.enumerate_pixels().zip(foot.pixels()).find(|((_, _, drawn), was)| drawn != was);
        assert_eq!(differs, None, "the first pixel of the image's last {rows} rows that isn't drawn as it is");
    }
}
