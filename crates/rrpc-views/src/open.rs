use std::future::IntoFuture;
use std::pin::Pin;

use rrpc::{Admission, AdmittedRead, Apply, Message, Read, Result, Task, Watch};

use crate::View;

/// State and live subscriptions opt in by implementing [`Apply`] on their snapshot.
///
/// ```compile_fail
/// use rrpc_views::ViewExt;
/// fn missing_apply(read: rrpc::Read<u64, u64>) {
///     let _ = read.view();
/// }
/// ```
pub trait ViewExt {
    type Opening;
    fn view(self) -> Self::Opening;
}

/// Await to open a new view or pass to [`View::connect`] for an existing one.
#[must_use]
pub struct Plan<S, U>(pub(crate) Read<S, U>);

type Driver = Pin<Box<dyn Future<Output = ()> + Send>>;
type Opened<S> = (View<S>, Driver);

impl<S: Message + Apply<U> + Sync, U: Message> ViewExt for Read<S, U> {
    type Opening = Plan<S, U>;

    fn view(self) -> Self::Opening {
        Plan(self)
    }
}

impl<S: Message + Apply<U> + Sync, U: Message> IntoFuture for Plan<S, U> {
    type IntoFuture = Task<'static, Opened<S>>;
    type Output = Result<Opened<S>>;

    fn into_future(self) -> Self::IntoFuture {
        Box::pin(async move { open(self.0.watch().await?) })
    }
}

impl<S: Message + Apply<U> + Sync, U: Message, R: Message> ViewExt for AdmittedRead<S, U, R> {
    type Opening = Task<'static, Admission<Opened<S>, R>>;

    fn view(self) -> Self::Opening {
        Box::pin(async move {
            Ok(match self.watch().await? {
                Admission::Accepted(watch) => Admission::Accepted(open(watch)?),
                Admission::Refused(reason) => Admission::Refused(reason),
            })
        })
    }
}

fn open<S: Message + Apply<U> + Sync, U: Message>(watch: Watch<S, U>) -> Result<Opened<S>> {
    let view = View::new();
    let (publisher, stopped) = view.begin();
    let follow = publisher.follow(watch)?;
    Ok((view, Box::pin(crate::driver::drive(stopped, follow))))
}
