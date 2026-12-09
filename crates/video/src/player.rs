//! Each frame is turned into BGRA on the player's thread, so whatever shows it only draws. That keeps the time, takes
//! each frame when it's due, and says where to go.

use std::io::{self, Read, Seek};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
use std::time::Duration;

use crate::bgra::Rows;
use crate::webm::{OpenError, WebmVideo};

#[derive(Debug)]
pub enum Decoded {
    Frame(Shown),
    /// No more frames after the last of `seek`'s.
    End {
        seek: u64,
    },
    /// Nothing more comes, whatever's asked.
    Unopened,
    /// The file broke where the next frame of `seek` should be. Nothing more comes until a seek.
    Failed {
        seek: u64,
    },
}

#[derive(Debug)]
pub struct Shown {
    /// Which seek it follows, 0 for none, so a frame decoded before a seek is known and passed over.
    pub seek: u64,
    pub time: Duration,
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

enum Command {
    Seek { time: Duration, seek: u64 },
}

/// A video being decoded. Dropping it stops its thread, once the thread next looks.
pub struct Player {
    commands: Sender<Command>,
    decoded: Receiver<Decoded>,
    seeks: u64,
}

impl Player {
    /// Decodes at most `ahead` frames beyond those taken. `woken` is called from the player's thread each time there's
    /// something to take. Fails only if the system won't start a thread.
    pub fn start<R: Read + Seek>(
        open: impl FnOnce() -> Result<WebmVideo<R>, OpenError> + Send + 'static,
        ahead: usize,
        woken: impl Fn() + Send + 'static,
    ) -> io::Result<Player> {
        let (commands, asked) = mpsc::channel();
        let (sent, decoded) = mpsc::sync_channel(ahead);
        std::thread::Builder::new().name("video".into()).spawn(move || match open() {
            Ok(video) => decode(video, &asked, &sent, &woken),
            Err(_) => {
                if sent.send(Decoded::Unopened).is_ok() {
                    woken();
                }
            }
        })?;
        Ok(Player { commands, decoded, seeks: 0 })
    }

    /// Returns the seek the frames that come next follow, which any frame taken before them doesn't.
    pub fn seek(&mut self, time: Duration) -> u64 {
        self.seeks += 1;
        let _ = self.commands.send(Command::Seek { time, seek: self.seeks });
        self.seeks
    }

    pub fn take(&self) -> Option<Decoded> {
        self.decoded.try_recv().ok()
    }
}

fn decode<R: Read + Seek>(
    mut video: WebmVideo<R>,
    asked: &Receiver<Command>,
    sent: &SyncSender<Decoded>,
    woken: &impl Fn(),
) {
    let (mut seek, mut resting, mut rows) = (0, false, Rows::default());
    loop {
        let command = if resting { asked.recv().ok() } else { asked.try_recv().ok() };
        if resting && command.is_none() {
            return;
        }
        let went = command.map(|Command::Seek { time, seek: asked }| {
            seek = asked;
            video.seek(time)
        });
        let next = match went {
            Some(Err(e)) => Err(e),
            Some(Ok(())) | None => video.next_frame(),
        };
        let said = match next {
            Ok(Some(frame)) => {
                let mut bgra = Vec::new();
                frame.picture.to_bgra(&mut rows, &mut bgra);
                let (width, height) = (frame.picture.width, frame.picture.height);
                let (width, height) = (u32::try_from(width).unwrap_or(0), u32::try_from(height).unwrap_or(0));
                Decoded::Frame(Shown { seek, time: frame.time, width, height, bgra })
            }
            Ok(None) => Decoded::End { seek },
            Err(_) => Decoded::Failed { seek },
        };
        resting = !matches!(said, Decoded::Frame(_));
        if sent.send(said).is_err() {
            return;
        }
        woken();
    }
}
