use crate::call::Call;
use crate::{Context, Error, Kind, Message, Response, Result, encode};

/// Only the decision returned by a handler can hand off its place in the order.
pub type HandlerResult<T> = Result<Completion<T>>;

#[must_use]
pub struct Completion<T>(Decision<T>);

enum Decision<T> {
    Local(T),
    Forward(Box<Call<T, ()>>),
}

impl Context {
    pub fn reply<T>(&self, value: T) -> HandlerResult<T> {
        Ok(Completion(Decision::Local(value)))
    }

    /// Authorize the destination before returning this instruction. The generated dispatcher
    /// checks both declarations and the actual incoming key before admitting anything.
    pub fn forward<T: Message, Owner>(&self, call: Call<T, Owner>) -> HandlerResult<T> {
        Ok(Completion(Decision::Forward(Box::new(call.until(self.deadline()).for_dispatch()))))
    }
}

impl<T: Message> Completion<T> {
    pub fn into_reply(self) -> Result<T> {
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
                if !matches!(kind, Kind::Command | Kind::Query)
                    || kind != request.method.kind
                    || !request.method.ordered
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
