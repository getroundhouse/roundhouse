//! What a worker says first on its connection, and what the hub answers. Each frame is read a byte at a time, so
//! nothing after it is read too: the stream goes on with the worker protocol.

use connection_iroh::{read_frame, write_frame};
use iroh::endpoint::{RecvStream, SendStream};
use protocol::client::Outcome;
use protocol::dialing::{Admission, Admitted, TicketSecret};

use crate::DialError;

pub(crate) async fn say(
    send: &mut SendStream,
    recv: &mut RecvStream,
    secret: TicketSecret,
) -> Result<Admitted, DialError> {
    write_frame(send, &Admission { secret }).await?;
    match read_frame(recv).await? {
        Outcome::Response(admitted) => Ok(admitted),
        Outcome::Error(refused) => Err(DialError::Refused(refused.message)),
    }
}
