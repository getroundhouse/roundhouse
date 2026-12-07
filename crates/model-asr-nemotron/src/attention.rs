//! What the ONNX encoder is told of the window it hears, so one encoder serves every live window and the offline pass.
//! Core ML's encoders hold the same masks as constants, one for each.

use crate::parts::Input;
use crate::windows::Window;

/// What an encoding is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pass {
    Live(Window),
    /// A whole piece, for its final text.
    Whole,
}

/// The input that says which of the encoder's steps each step attends to: `[1, steps, steps]`, a row for each step,
/// 1 where it may and 0 where it may not, as the export's contract has it.
pub(crate) struct WindowInputs {
    mask: Vec<i32>,
    shape: [usize; 3],
}

const MASK: &str = "attention_mask";

impl WindowInputs {
    /// For `steps` of the encoder's output. A whole piece's steps all attend to each other. A live window's steps are
    /// in chunks as long as its new steps, from its first step, so its new steps are one of them. Each step attends to
    /// its chunk, to as many steps before the chunk as the window has before its new ones, and to as many after it as
    /// it has after them, as `NeMo`'s buffered streaming does.
    pub(crate) fn new(pass: Pass, steps: usize) -> Self {
        let mask = match pass {
            Pass::Whole => vec![1; steps * steps],
            Pass::Live(window) => (0..steps)
                .flat_map(|row| {
                    let chunk = row - row % window.new.0;
                    let first = chunk.saturating_sub(window.before.0);
                    let last = chunk + window.new.0 - 1 + window.after.0;
                    (0..steps).map(move |column| i32::from((first..=last).contains(&column)))
                })
                .collect(),
        };
        Self { mask, shape: [1, steps, steps] }
    }

    pub(crate) fn inputs(&self) -> [Input<'_>; 1] {
        [Input::Ints { name: MASK, values: &self.mask, shape: &self.shape }]
    }
}

/// The steps the encoder makes out of `frames` of features: one for each 8, rounding up, as its three convolutions
/// that each halve the frames do.
pub(crate) fn steps_of(frames: usize) -> usize {
    frames.div_ceil(8)
}

#[cfg(test)]
mod tests {
    use super::{Pass, WindowInputs, steps_of};
    use crate::parts::Input;
    use crate::windows::Window;

    /// The export's masks for the 70/2/5 and 70/7/7 windows, as `NumPy` saved them: a header, then 32-bit integers.
    const SEVENTY_TWO_FIVE: &[u8] = include_bytes!("masks/70-2-5.npy");
    const SEVENTY_SEVEN_SEVEN: &[u8] = include_bytes!("masks/70-7-7.npy");

    fn exported(npy: &[u8]) -> Vec<i32> {
        assert!(npy.starts_with(b"\x93NUMPY\x01\x00"), "a version 1 file");
        let header = usize::from(u16::from_le_bytes([npy[8], npy[9]]));
        assert!(String::from_utf8_lossy(&npy[10..10 + header]).contains("'descr': '<i4'"));
        npy[10 + header..].as_chunks::<4>().0.iter().map(|&bytes| i32::from_le_bytes(bytes)).collect()
    }

    fn mask(pass: Pass, steps: usize) -> Vec<i32> {
        let inputs = WindowInputs::new(pass, steps);
        let [Input::Ints { values, shape, .. }] = inputs.inputs() else { panic!("not one mask") };
        assert_eq!(shape, [1, steps, steps]);
        values.to_vec()
    }

    #[test]
    fn a_whole_window_is_masked_as_the_export_masks_it() {
        let wide = Window::new(70, 7, 7).unwrap();

        assert_eq!(mask(Pass::Live(Window::CORE_ML), 78), exported(SEVENTY_TWO_FIVE));
        assert_eq!(mask(Pass::Live(wide), 85), exported(SEVENTY_SEVEN_SEVEN));
        assert_eq!((steps_of(617), steps_of(673), steps_of(1501)), (78, 85, 188), "as the contract counts them");
    }

    #[test]
    fn a_shorter_window_is_masked_as_the_same_steps_of_a_whole_one_and_a_whole_piece_attends_to_everything() {
        let whole = exported(SEVENTY_TWO_FIVE);
        let first_eleven: Vec<i32> = whole.chunks(78).take(11).flat_map(|row| row[..11].to_vec()).collect();

        assert_eq!(mask(Pass::Live(Window::CORE_ML), 11), first_eleven);
        assert_eq!(mask(Pass::Whole, 3), [1; 9]);
    }
}
