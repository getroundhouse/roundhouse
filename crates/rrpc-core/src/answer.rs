use crate::{Call, Context, Error, Kind, Message, Reply, Response, Result, Retry, encode};

/// Only the decision returned by a handler can hand off its place in the order.
pub type HandlerResult<T> = Result<Completion<T>>;

#[must_use]
pub struct Completion<T>(Decision<T>);

enum Decision<T> {
    Local(Reply<T>),
    Forward(Box<Call<T>>),
}

impl Context {
    pub fn reply<T>(&self, value: T) -> HandlerResult<T> {
        Ok(Reply::new(value).into())
    }

    pub fn committed<T>(&self, value: T, revision: u64) -> HandlerResult<T> {
        Ok(Reply::committed(value, revision).into())
    }

    /// Authorize the destination before returning this instruction. The generated dispatcher
    /// checks both declarations and the actual incoming key before admitting anything.
    pub fn forward<T: Message>(&self, call: Call<T>) -> HandlerResult<T> {
        Ok(Completion(Decision::Forward(Box::new(call.until(self.deadline())))))
    }
}

impl<T> From<Reply<T>> for Completion<T> {
    fn from(reply: Reply<T>) -> Self {
        Self(Decision::Local(reply))
    }
}

impl<T: Message> Completion<T> {
    /// A forwarding instruction has no local result and cannot serve as a receipt.
    pub fn into_reply(self) -> Result<Reply<T>> {
        match self.0 {
            Decision::Local(reply) => Ok(reply),
            Decision::Forward(_) => Err(Error::Unsupported),
        }
    }

    #[doc(hidden)]
    pub fn dispatch(self, (kind, deadline, key): (Kind, std::time::Instant, Option<Vec<u8>>)) -> Result<Response> {
        match self.0 {
            Decision::Local(reply) => Ok(Response::Reply(encode(reply)?)),
            Decision::Forward(call) => {
                let request = call.request.as_ref().map_err(|e| *e)?;
                if !matches!(kind, Kind::Command(Retry::Safe | Retry::Never) | Kind::Query(Retry::Safe | Retry::Never))
                    || kind != request.method.kind
                    || !request.method.ordered
                    || request.id.is_some()
                    || key.is_none()
                {
                    return Err(Error::Unsupported);
                }
                if request.order != key {
                    return Err(Error::Conflict);
                }
                Ok(Response::Pending(call.until(deadline).submit()?))
            }
        }
    }
}
