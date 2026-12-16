use std::sync::LazyLock;

use rrpc_core::{Error, Result};
use tokio::sync::Semaphore;
use tokio::task::spawn_blocking;
use zstd::{bulk, zstd_safe};

/// The framing agreed for one authenticated connection, including its replacement streams.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Compression {
    Plain,
    Zstd,
}

// Only negotiated streams reserve the top bit of the big-endian length. A compressed
// body is one independent Zstandard frame with its own decoded size in the header.
const ZSTD: u32 = 1 << 31;
const MIN_BYTES: usize = 4 << 10;

impl Compression {
    pub(crate) async fn pack(self, data: Vec<u8>) -> Result<(u32, Vec<u8>)> {
        let len = u32::try_from(data.len()).map_err(|_| Error::TooLarge)?;
        if self == Self::Plain || data.len() < MIN_BYTES {
            return Ok((len, data));
        }
        if len >= ZSTD {
            return Err(Error::TooLarge);
        }
        codec(&SLOTS, move || {
            let packed = bulk::compress(&data, 1).map_err(|_| Error::Internal)?;
            if saves_tenth(data.len(), packed.len()) {
                let size = u32::try_from(packed.len()).map_err(|_| Error::TooLarge)?;
                Ok((ZSTD | size, packed))
            } else {
                Ok((len, data))
            }
        })
        .await
    }

    pub(crate) fn body(self, header: u32) -> (Self, usize) {
        if self == Self::Zstd && header & ZSTD != 0 {
            (Self::Zstd, (header & !ZSTD) as usize)
        } else {
            (Self::Plain, header as usize)
        }
    }
}

fn saves_tenth(plain: usize, packed: usize) -> bool {
    // Both lengths exclude the four bytes sent before either representation.
    plain.saturating_sub(packed) >= (plain + size_of::<u32>()).div_ceil(10)
}

pub(crate) async fn unpack(data: Vec<u8>, limit: usize) -> Result<Vec<u8>> {
    codec(&SLOTS, move || {
        let Ok(Some(size)) = zstd_safe::get_frame_content_size(&data) else {
            return Err(Error::Malformed);
        };
        let size = usize::try_from(size).map_err(|_| Error::TooLarge)?;
        if size > limit || size >= ZSTD as usize {
            return Err(Error::TooLarge);
        }
        // The bulk decoder also accepts concatenated frames. Reject a second
        // frame even if it would contribute no bytes to the decoded message.
        if zstd_safe::find_frame_compressed_size(&data) != Ok(data.len()) {
            return Err(Error::Malformed);
        }
        let plain = bulk::decompress(&data, size).map_err(|_| Error::Malformed)?;
        if plain.len() != size {
            return Err(Error::Malformed);
        }
        Ok(plain)
    })
    .await
}

// A timed-out exchange cannot stop a running blocking job. Hold its place until the CPU work finishes,
// across all connections using the process's blocking pool.
static SLOTS: LazyLock<Semaphore> =
    LazyLock::new(|| Semaphore::new(std::thread::available_parallelism().map_or(1, usize::from)));

async fn codec<T: Send + 'static>(
    slots: &'static Semaphore,
    work: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    let slot = slots.acquire().await.map_err(|_| Error::Internal)?;
    spawn_blocking(move || {
        let _slot = slot;
        work()
    })
    .await
    .map_err(|_| Error::Internal)?
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use proptest::collection::vec;
    use proptest::prelude::*;
    use proptest::test_runner::{Config, RngSeed};
    use tokio::io::{AsyncReadExt, AsyncWriteExt, duplex, empty, sink};

    use super::*;
    use crate::frame::{Frame, OrderedReply};
    use crate::{Limits, Pipe};

    #[tokio::test]
    async fn cancelling_the_wait_does_not_free_a_running_codecs_slot() {
        static ONE: Semaphore = Semaphore::const_new(1);
        let (entered, started) = tokio::sync::oneshot::channel();
        let (release, waiting) = tokio::sync::oneshot::channel();
        let first = tokio::spawn(codec(&ONE, move || {
            entered.send(()).unwrap();
            waiting.blocking_recv().map_err(|_| Error::Disconnected)
        }));
        started.await.unwrap();

        first.abort();
        assert!(first.await.unwrap_err().is_cancelled());
        let full = ONE.try_acquire().is_err();
        release.send(()).unwrap();

        assert!(full);
        assert_eq!(codec(&ONE, || Ok(2)).await, Ok(2));
    }

    #[tokio::test]
    async fn only_negotiated_frames_of_at_least_four_kib_that_save_ten_percent_are_compressed() {
        let large = vec![0; 4096];
        let small = vec![0; 4095];
        let noise: Vec<_> = (0..1024_u32).flat_map(|n| n.wrapping_mul(2_654_435_761).to_be_bytes()).collect();

        assert_eq!(Compression::Plain.pack(large.clone()).await.unwrap(), (4096, large.clone()));
        assert_eq!(Compression::Zstd.pack(small.clone()).await.unwrap(), (4095, small));
        assert_eq!(Compression::Zstd.pack(noise.clone()).await.unwrap(), (4096, noise));
        let (header, packed) = Compression::Zstd.pack(large.clone()).await.unwrap();
        assert_eq!(header, 0x8000_0000 | u32::try_from(packed.len()).unwrap());
        assert_eq!(packed, bulk::compress(&large, 1).unwrap());
        assert!(saves_tenth(4096, 3686));
        assert!(!saves_tenth(4096, 3687));
        assert!(!saves_tenth(4100, 3690), "the header counts too");
    }

    proptest! {
        #![proptest_config(Config { rng_seed: RngSeed::Fixed(1), failure_persistence: None, ..Config::default() })]

        #[test]
        fn an_update_and_the_next_plain_frame_keep_their_bytes_and_boundaries(
            pattern in vec(any::<u8>(), 1..256), len in 0..16384_usize
        ) {
            let value: Vec<_> = pattern.into_iter().cycle().take(len).collect();
            let runtime = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
            runtime.block_on(async {
                let (out, input) = duplex(len + 128);
                let mut sender = Pipe::new(out, empty()).with_compression(Compression::Zstd);
                let mut reader = Pipe::new(sink(), input).with_compression(Compression::Zstd);
                let limits = Limits::default();

                sender.write(Frame::Value(value.clone(), 10), limits.frame_bytes).await.unwrap();
                sender.write(Frame::Progress(11), limits.frame_bytes).await.unwrap();
                drop(sender);

                let Frame::Value(bytes, 10) = reader.watch(limits).await.unwrap() else { panic!() };
                prop_assert_eq!(bytes, value);
                prop_assert!(matches!(reader.watch(limits).await, Ok(Frame::Progress(11))));
                Ok(())
            })?;
        }
    }

    #[tokio::test]
    async fn splitting_the_ordered_writer_keeps_the_negotiated_framing() {
        let limits = Limits::default();
        let (out, mut input) = duplex(16384);
        let mut pipe = Pipe::new(out, empty()).with_compression(Compression::Zstd);
        let mut writer = pipe.writer().unwrap();
        let value = vec![7; 8192];
        writer.write((0_u64, Frame::Reply(value.clone())), limits.frame_bytes).await.unwrap();
        writer.write((1_u64, Frame::Failed(Error::Unsupported)), limits.frame_bytes).await.unwrap();
        drop(writer);

        let mut bytes = Vec::new();
        input.read_to_end(&mut bytes).await.unwrap();
        assert_ne!(u32::from_be_bytes(bytes[..4].try_into().unwrap()) & ZSTD, 0);
        let mut reader = Pipe::new(sink(), Cursor::new(bytes)).with_compression(Compression::Zstd);
        let first = reader.ordered_reply(limits, true).await.unwrap();
        assert!(matches!(first, OrderedReply::Numbered(0, Frame::Reply(data)) if data == value));
        let second = reader.ordered_reply(limits, false).await.unwrap();
        assert!(matches!(second, OrderedReply::Numbered(1, Frame::Failed(Error::Unsupported))));
    }

    #[tokio::test]
    async fn compression_cannot_bypass_the_frame_limit_in_either_direction() {
        let mut sender = Pipe::new(sink(), empty()).with_compression(Compression::Zstd);
        assert_eq!(sender.write(Frame::Page(vec![0; 8192]), 4096).await, Err(Error::TooLarge));

        let mut wire = Vec::new();
        let packed = bulk::compress(&[0; 8192], 1).unwrap();
        wire.write_u32(ZSTD | u32::try_from(packed.len()).unwrap()).await.unwrap();
        wire.extend(packed);
        let mut legacy = Pipe::new(sink(), Cursor::new(wire.clone()));
        let mut reader = Pipe::new(sink(), Cursor::new(wire)).with_compression(Compression::Zstd);

        assert_eq!(legacy.read::<u8>(8192).await, Err(Error::TooLarge));
        assert_eq!(reader.read::<u8>(4096).await, Err(Error::TooLarge));
        let oversized = Cursor::new((ZSTD | 0x1001).to_be_bytes());
        let mut reader = Pipe::new(sink(), oversized).with_compression(Compression::Zstd);
        assert_eq!(reader.read::<u8>(4096).await, Err(Error::TooLarge));
    }

    #[tokio::test]
    async fn a_compressed_body_requires_exactly_one_complete_frame_with_a_known_size() {
        let mut extra = bulk::compress(&[1], 1).unwrap();
        extra.extend(bulk::compress(&[], 1).unwrap());
        let mut truncated = bulk::compress(&[1], 1).unwrap();
        truncated.pop();
        let mut compressor = bulk::Compressor::new(1).unwrap();
        compressor.include_contentsize(false).unwrap();
        let unsized_frame = compressor.compress(&[1]).unwrap();

        for input in [extra, truncated, unsized_frame, vec![1, 2, 3]] {
            assert_eq!(unpack(input, 4096).await, Err(Error::Malformed));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn the_partial_frame_deadline_also_covers_a_compressed_watch_update() {
        let (mut out, input) = duplex(16);
        let mut reader = Pipe::new(sink(), input).with_compression(Compression::Zstd);
        out.write_u32(ZSTD | 0x200).await.unwrap();
        out.write_u8(1).await.unwrap();

        assert!(matches!(reader.watch(Limits::default()).await, Err(Error::Timeout)));
    }
}
