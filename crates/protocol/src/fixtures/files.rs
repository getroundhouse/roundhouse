/// What a WebM starts with, as ffmpeg writes one: its EBML header, with the doc type `webm`, and the ID of the segment
/// that follows, which is all anything but a decoder reads of it to know it's one.
pub const WEBM_START: &[u8] = b"\x1a\x45\xdf\xa3\x9f\x42\x86\x81\x01\x42\xf7\x81\x01\x42\xf2\x81\x04\x42\xf3\x81\x08\
    \x42\x82\x84webm\x42\x87\x81\x02\x42\x85\x81\x02\x18\x53\x80\x67";

pub fn webm(len: usize) -> Vec<u8> {
    let mut bytes = WEBM_START.to_vec();
    bytes.extend((0..len.saturating_sub(WEBM_START.len())).map(|at| u8::try_from(at % 251).unwrap_or(0)));
    bytes.truncate(len);
    bytes
}

/// A red pixel with a complete header for checking dimensions.
pub const PNG: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 31, 21, 196,
    137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 156, 99, 248, 207, 192, 240, 31, 0, 5, 0, 1, 255, 137, 153, 61, 29, 0, 0, 0,
    0, 73, 69, 78, 68, 174, 66, 96, 130,
];
