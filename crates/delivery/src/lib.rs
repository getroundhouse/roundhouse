//! Getting each message to the other end of a connection that can drop, once.
//!
//! Each end has an [`Outbox`] for what it sends and an [`Inbox`] for what the other sends. The outbox numbers each
//! message and keeps it until it's finished with. The inbox takes each number once. A connection that starts carries
//! on after what the inbox has, so a drop loses nothing, and what a drop has written twice is taken once. An answer is
//! a message sent back the same way, which names the [`Stamp`] of the one it answers, and the outbox keeps a message
//! that asks for one until it comes. So a request that changes something is done once and answered once, however many
//! connections that takes, as `docs/principles/protocol.md` asks of every protocol.
//!
//! For an outbox and an inbox with a record, a restart is the same case as a drop. Such an end puts each message on
//! its record before it can be written, and what its inbox reached with what it recorded of each, and is made again
//! from them. One that starts with nothing, as an [`End`] does, takes a [`Numbering`] it has never had, so its numbers
//! aren't taken for the earlier ones.
//!
//! Only what has to arrive goes through it. A request that only reads fails when its connection drops, and is asked
//! again. What's sent whole on every connection, such as a setting, needs no keeping. Which of those a message is,
//! its protocol says.
//!
//! # What a connection carries
//!
//! It does no IO, and knows nothing of what a message is or how it's written. Whoever has the connection carries three
//! things across it, each in whatever form its protocol has:
//!
//! - **As it starts, how far each end's inbox [reached](Inbox::reached),** which the other's outbox is
//!   [told](Outbox::connected).
//! - **Each message with its stamp,** as the outbox [gives](Outbox::next_to_write) them, which is after a connection
//!   starts and after each is sent. The other end's inbox [takes](Inbox::take) it, or has had it.
//! - **How far the inbox has reached since,** as it's [done with](Inbox::handled) more, which the outbox is
//!   [told](Outbox::taken).
//!
//! When the connection ends, the outbox is [told](Outbox::disconnected). All it asks of a connection is that what
//! arrives is the start of what was written, in order.
//!
//! # One end of a link
//!
//! [`End`] does that carrying for one end, in memory: an outbox and an inbox, with everything else its connection
//! carries, in the one order it was sent in. That's a call, which is only for the connection it's made on and fails
//! with it, what's only said, and what each connection starts with. Whoever has the connection gives it each
//! [`Frame`] it reads, and writes each one it gives. The `link` crate is the tasks and the typed requests around it.
//!
//! ```
//! use delivery::{Inbox, Numbering, Outbox, Until};
//!
//! // One end keeps what it sends until the other has it.
//! let mut outbox = Outbox::new(Numbering::new(1));
//! outbox.send("start the agent", Until::Taken);
//! outbox.send("here's a prompt", Until::Taken);
//!
//! // The other takes each message once.
//! let mut inbox = Inbox::new();
//! let mut done = Vec::new();
//!
//! // A connection starts after what the inbox has, and the first message crosses it.
//! outbox.connected(inbox.reached());
//! let (stamp, message) = outbox.next_to_write().unwrap();
//! if inbox.take(stamp) {
//!     done.push(*message);
//!     inbox.handled(stamp);
//! }
//! // The second is written, and the connection drops before it arrives.
//! outbox.next_to_write();
//! outbox.disconnected();
//!
//! // The next connection carries on from what arrived, so the second isn't lost and the first doesn't come twice.
//! outbox.connected(inbox.reached());
//! while let Some((stamp, message)) = outbox.next_to_write() {
//!     if inbox.take(stamp) {
//!         done.push(*message);
//!         inbox.handled(stamp);
//!     }
//! }
//! assert_eq!(done, ["start the agent", "here's a prompt"]);
//! ```
//!
//! # A message that asks for an answer
//!
//! The answer comes back through the other end's own outbox, so it's kept across a drop too. The asking outbox keeps
//! the message until then, and says what an answer is to, once:
//!
//! ```
//! use delivery::{Inbox, Numbering, Outbox, Until};
//!
//! // One end asks, and the other answers through an outbox of its own.
//! let (mut asks, mut answers) = (Outbox::new(Numbering::new(1)), Outbox::new(Numbering::new(2)));
//! let (mut asked, mut answered) = (Inbox::new(), Inbox::new());
//! asks.connected(asked.reached());
//! answers.connected(answered.reached());
//!
//! asks.send("run setup", Until::Answered);
//! let (setup, _) = asks.next_to_write().unwrap();
//!
//! // The other end takes it and starts on it. A later connection is given it again, and this end drops the repeat.
//! assert!(asked.take(setup));
//! asked.handled(setup);
//! asks.taken(asked.reached().unwrap());
//!
//! // Its answer names what it answers. Whoever asks by then, a process started again included, is told what that was.
//! answers.send(("setup passed", setup), Until::Taken);
//! let (stamp, (_, to)) = answers.next_to_write().unwrap();
//! assert!(answered.take(stamp));
//! assert_eq!(asks.answered(*to), Some("run setup"));
//! assert_eq!(asks.answered(*to), None);
//! ```

#![warn(clippy::wildcard_enum_match_arm)]

mod end;
mod inbox;
mod outbox;
mod stamp;

pub use end::{Arrived, CallId, Called, Connection, End, Frame};
pub use inbox::Inbox;
pub use outbox::{Outbox, Until, Withdrawn};
pub use stamp::{Number, Numbering, Stamp};
