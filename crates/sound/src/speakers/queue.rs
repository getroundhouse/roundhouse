use std::collections::VecDeque;

/// In one channel at the device's rate.
#[derive(Debug, Default)]
pub(super) struct Queue {
    samples: VecDeque<f32>,
    /// Each mark, after how many samples, counted from the first ever given, it's reached.
    marks: VecDeque<(u64, u64)>,
    given: u64,
    played: u64,
}

impl Queue {
    pub(super) fn give(&mut self, audio: &[f32]) {
        self.samples.extend(audio);
        self.given += audio.len() as u64;
    }

    pub(super) fn mark(&mut self, mark: u64) {
        self.marks.push_back((self.given, mark));
    }

    pub(super) fn clear(&mut self) {
        self.samples.clear();
        self.marks.clear();
        self.played = self.given;
    }

    /// Fills `out` a frame at a time, each channel with the next sample, and silence once there's nothing left. Then
    /// tells `reached` each mark whose samples have all been played, in order.
    pub(super) fn fill<T: Copy>(
        &mut self,
        out: &mut [T],
        channels: usize,
        format: impl Fn(f32) -> T,
        reached: &mut impl FnMut(u64),
    ) {
        for frame in out.chunks_mut(channels.max(1)) {
            let sample = self.samples.pop_front();
            if sample.is_some() {
                self.played += 1;
            }
            frame.fill(format(sample.unwrap_or(0.0)));
        }
        while let Some(&(at, mark)) = self.marks.front()
            && at <= self.played
        {
            self.marks.pop_front();
            reached(mark);
        }
    }
}
