//! Its file says all that's known from the start, and its audio is written as it comes, so if the app goes before it
//! ends, what there was of it can still be read.

use std::fs::File;
use std::io::{self, Seek as _, SeekFrom, Write as _};
use std::time::Duration;

use client_core::this_device::RecordingFolder;
use dictation::SAMPLE_RATE;
use dictation_ui::{How, InsertedBy, Said};
use flume::{Receiver, Selector};
use kept_recordings::{AUDIO, Device, Ended, FILE, Inserted, Kept, Text};

pub(super) struct Source {
    pub(super) audio: Receiver<Vec<f32>>,
    pub(super) said: Receiver<(Duration, Said)>,
    pub(super) dropped: Receiver<()>,
}

/// Writes what `source` hears until it has ended and the last of its audio has come. Gives how much room it takes,
/// none if it was dropped.
pub(super) fn write(folder: &RecordingFolder, kept: Kept, source: Source) -> io::Result<u64> {
    let mut writer = Writer::create(folder, kept)?;
    let Source { audio, said, dropped } = source;
    let written = writer.follow(audio, said, &dropped);
    if matches!(written, Ok(false)) || !dropped.is_empty() {
        writer.dir.delete()?;
        return Ok(0);
    }
    written?;
    writer.finish()
}

struct Writer {
    dir: RecordingFolder,
    audio: File,
    data_bytes: u64,
    kept: Kept,
}

enum Next {
    Audio(Vec<f32>),
    AudioDone,
    Said(Duration, Said),
    SaidDone,
    Discard,
    AppGone,
}

impl Writer {
    fn create(folder: &RecordingFolder, kept: Kept) -> io::Result<Self> {
        let dir = folder.recording(&kept.id)?;
        let mut audio = dir.create(AUDIO)?;
        audio.write_all(&kept_recordings::header(SAMPLE_RATE, kept_recordings::MAX_DATA_BYTES))?;
        let writer = Self { dir, audio, data_bytes: 0, kept };
        writer.write_file()?;
        Ok(writer)
    }

    /// Writes the audio and what's said of it as they come, until both end, in whichever order they end.
    fn follow(
        &mut self,
        audio: Receiver<Vec<f32>>,
        said: Receiver<(Duration, Said)>,
        dropped: &Receiver<()>,
    ) -> io::Result<bool> {
        let (mut audio, mut said) = (Some(audio), Some(said));
        while audio.is_some() || said.is_some() {
            if !dropped.is_empty() {
                return Ok(false);
            }
            let mut next = Selector::new();
            // Deletion must also wake a writer waiting on a silent microphone or a stalled model.
            if !dropped.is_disconnected() {
                next = next.recv(dropped, |drop| drop.map_or(Next::AppGone, |()| Next::Discard));
            }
            if let Some(audio) = &audio {
                next = next.recv(audio, |audio| audio.map_or(Next::AudioDone, Next::Audio));
            }
            if let Some(said) = &said {
                next = next.recv(said, |said| said.map_or(Next::SaidDone, |(at, said)| Next::Said(at, said)));
            }
            match next.wait() {
                Next::Audio(samples) => self.audio(&samples)?,
                Next::AudioDone => audio = None,
                Next::Said(at, said) => self.said(at, said),
                Next::SaidDone => said = None,
                Next::Discard => return Ok(false),
                Next::AppGone => {}
            }
        }
        Ok(true)
    }

    fn audio(&mut self, samples: &[f32]) -> io::Result<()> {
        let bytes: Vec<u8> = samples.iter().flat_map(|sample| sample.to_le_bytes()).collect();
        self.audio.write_all(&bytes)?;
        self.data_bytes += bytes.len() as u64;
        Ok(())
    }

    fn said(&mut self, at: Duration, said: Said) {
        let at_ms = u64::try_from(at.as_millis()).unwrap_or(u64::MAX);
        let mut text = |text| self.kept.said.push(kept_recordings::Said { at_ms, text });
        match said {
            Said::Opened(device) => {
                let dictation_ui::InputDevice { name, sample_rate, channels } = device;
                self.kept.device = Some(Device { name, sample_rate, channels });
            }
            Said::Live(live) => text(Text::Live(live)),
            Said::Final(sentence) => text(Text::Final(sentence)),
            Said::Stopped => self.kept.stopped_ms = Some(at_ms),
            Said::Inserted { text, by } => self.kept.inserted = Some(Inserted { text, by: inserted_by(by) }),
            Said::Ended { how, error } => self.kept.ended = Some(Ended { at_ms, how: kept_how(how), error }),
        }
    }

    fn finish(mut self) -> io::Result<u64> {
        let data_bytes = u32::try_from(self.data_bytes).unwrap_or(kept_recordings::MAX_DATA_BYTES);
        self.audio.seek(SeekFrom::Start(0))?;
        self.audio.write_all(&kept_recordings::header(SAMPLE_RATE, data_bytes))?;
        self.write_file()?;
        Ok(self.data_bytes + std::fs::metadata(self.dir.path().join(FILE))?.len())
    }

    fn write_file(&self) -> io::Result<()> {
        self.dir.replace(FILE, &serde_json::to_vec_pretty(&self.kept)?)
    }
}

fn inserted_by(by: InsertedBy) -> kept_recordings::InsertedBy {
    match by {
        InsertedBy::Accessibility => kept_recordings::InsertedBy::Accessibility,
        InsertedBy::Pasting => kept_recordings::InsertedBy::Pasting,
    }
}

fn kept_how(how: How) -> kept_recordings::How {
    match how {
        How::Heard => kept_recordings::How::Heard,
        How::NothingHeard => kept_recordings::How::NothingHeard,
        How::Cancelled => kept_recordings::How::Cancelled,
        How::FieldGone => kept_recordings::How::FieldGone,
        How::Failed => kept_recordings::How::Failed,
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::time::Duration;

    use dictation_ui::{How, Said};
    use kept_recordings::{AUDIO, FILE, Field, HEADER_BYTES, Kept, MAX_DATA_BYTES, VERSION};

    use super::super::kept::folder as test_folder;
    use super::{Source, write};

    fn starting() -> Kept {
        Kept {
            version: VERSION,
            id: "r1".to_string(),
            started_at_ms: 0,
            build: "dev".to_string(),
            model: "m1".to_string(),
            language: "auto".to_string(),
            hint_boost: 2.0,
            hints: Vec::new(),
            picked_from: None,
            field: Field::Composer,
            workspace: None,
            chat: None,
            said_out_loud: false,
            device: None,
            said: Vec::new(),
            stopped_ms: None,
            ended: None,
            app: None,
            inserted: None,
        }
    }

    fn read(folder: &Path) -> (Kept, u32, Vec<f32>) {
        let kept = serde_json::from_slice(&std::fs::read(folder.join("r1").join(FILE)).unwrap()).unwrap();
        let audio = std::fs::read(folder.join("r1").join(AUDIO)).unwrap();
        let (header, data) = audio.split_at(HEADER_BYTES);
        let says = u32::from_le_bytes(header[40..].try_into().unwrap());
        (kept, says, data.as_chunks().0.iter().map(|sample| f32::from_le_bytes(*sample)).collect())
    }

    #[test]
    fn what_came_before_the_app_went_can_be_read() {
        let folder = tempfile::tempdir().unwrap();
        let (audio, taken) = flume::unbounded();
        let (tell, said) = flume::unbounded();
        let source = Source { audio: taken, said, dropped: flume::bounded(0).1 };
        let dir = test_folder(folder.path());
        // Never ended, as when the app's killed: the thread is left waiting, and the files read as they stand.
        std::thread::spawn(move || write(&dir, starting(), source));
        tell.send((Duration::from_millis(5), Said::Live("fix".to_string()))).unwrap();
        audio.send(vec![0.25, -0.5]).unwrap();
        waiting::thread::wait("the audio", || {
            std::fs::metadata(folder.path().join("recordings/r1").join(AUDIO))
                .is_ok_and(|file| file.len() == HEADER_BYTES as u64 + 8)
        });

        let (kept, says, samples) = read(&folder.path().join("recordings"));
        assert_eq!((kept, says), (starting(), MAX_DATA_BYTES), "its file says it never ended");
        assert_eq!(samples, [0.25, -0.5], "exactly what was heard");
    }

    #[test]
    fn audio_still_to_come_once_it_has_ended_is_written() {
        let folder = tempfile::tempdir().unwrap();
        let (audio, taken) = flume::bounded(0);
        let (tell, said) = flume::unbounded();
        let said_probe = said.clone();
        tell.send((Duration::from_millis(5), Said::Ended { how: How::Cancelled, error: None })).unwrap();
        drop(tell);
        let source = Source { audio: taken, said, dropped: flume::bounded(0).1 };
        let dir = test_folder(folder.path());
        let writing = std::thread::spawn(move || write(&dir, starting(), source).unwrap());
        // Once the writer drops its receiver for `said`, it has finished reading `said` and still waits for audio.
        waiting::thread::wait("the writer to finish reading said", || said_probe.receiver_count() == 1);
        assert!(!writing.is_finished());
        audio.send_timeout(vec![0.1], waiting::LIMIT).expect("writer to accept first audio after said ended");
        audio.send_timeout(vec![0.2], waiting::LIMIT).expect("writer to accept remaining audio");
        drop(audio);

        assert!(writing.join().unwrap() > 8);
        let (kept, says, samples) = read(&folder.path().join("recordings"));
        assert_eq!((says, samples.as_slice()), (8, [0.1, 0.2].as_slice()));
        assert_eq!(kept.ended.unwrap().how, kept_recordings::How::Cancelled);
    }

    #[test]
    fn dropping_a_recording_doesnt_wait_for_the_microphone_or_the_model() {
        let data = tempfile::tempdir().unwrap();
        let folder = test_folder(data.path());
        let dir = folder.path().join("r1");
        let (_audio, taken) = flume::unbounded();
        let (_tell, said) = flume::unbounded();
        let (discard, dropped) = flume::bounded(1);
        let source = Source { audio: taken, said, dropped };
        let writing = std::thread::spawn(move || write(&folder, starting(), source).unwrap());
        waiting::thread::wait("the recording", || dir.join(FILE).exists());

        discard.send(()).unwrap();
        waiting::thread::wait("the writer to stop", || writing.is_finished());
        assert_eq!(writing.join().unwrap(), 0);
        assert!(!dir.exists());
    }

    #[cfg(unix)]
    #[test]
    fn only_its_user_can_read_what_it_writes() {
        use std::os::unix::fs::PermissionsExt as _;
        let folder = tempfile::tempdir().unwrap();
        let ((_, taken), (tell, said)) = (flume::unbounded(), flume::unbounded());
        tell.send((Duration::ZERO, Said::Ended { how: How::NothingHeard, error: None })).unwrap();
        drop(tell);
        let source = Source { audio: taken, said, dropped: flume::bounded(0).1 };
        write(&test_folder(folder.path()), starting(), source).unwrap();

        let mode = |path: &str| {
            let at = folder.path().join(path);
            std::fs::metadata(at).unwrap().permissions().mode() & 0o777
        };
        assert_eq!((mode("recordings"), mode("recordings/r1")), (0o700, 0o700));
        assert_eq!((mode("recordings/r1/audio.wav"), mode("recordings/r1/recording.json")), (0o600, 0o600));
    }
}
