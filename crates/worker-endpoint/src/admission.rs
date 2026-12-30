//! Ticket admission uses the first stream. Worker calls use fresh streams on the same connection.

use connection_iroh::{RecvStream, SendStream, read_frame, write_frame};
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
