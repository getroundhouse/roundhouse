use std::time::Instant;

use protocol::client::transcripts::{Outline, OutlineChange, OutlineCursor, OutlineOutcome, TranscriptsClient};
use protocol::client::{ApiError, ErrorCode};
use protocol::client_to_hub::INITIAL_READ;
use protocol::model::SessionId;
use rrpc::{Error, Update};

use super::inbox::{Inbox, watch_error};
use crate::{Connection, Result};

pub(super) type LiveOutline = Inbox<Update<Outline, Vec<OutlineChange>>>;

impl Connection {
    pub(super) fn outline(&self, session: SessionId, wake: flume::WeakSender<()>) -> Result<LiveOutline> {
        let client = self.application_client().ok_or(Error::Disconnected)?.clone();
        Inbox::start(self, wake, |out| async move {
            let opening = TranscriptsClient::new(client.clone().until(Instant::now() + INITIAL_READ));
            let (initial, mut updates) =
                opening.outline(session.clone(), None).watch().await.map_err(watch_error)?.into_parts();
            // Complete the baseline at its saved cutoff before polling for later changes.
            let outline = read_outline(&opening, &session, initial).await?;
            out.send(Ok(Update::Replace(outline))).await?;
            loop {
                let change = match updates.next().await.map_err(watch_error)? {
                    Update::Replace(first) => {
                        let pages = TranscriptsClient::new(client.clone().until(Instant::now() + INITIAL_READ));
                        Update::Replace(read_outline(&pages, &session, first).await?)
                    }
                    Update::Value(changes) => Update::Value(changes),
                    Update::Progress => continue,
                };
                out.send(Ok(change)).await?;
            }
        })
    }
}

fn page(outcome: OutlineOutcome, id: &SessionId, cursor: Option<OutlineCursor>) -> Result<Outline> {
    match outcome {
        OutlineOutcome::Found(outline) => {
            outline.validate(id, cursor)?;
            Ok(outline)
        }
        OutlineOutcome::CursorExpired => Err(Error::Expired.into()),
        OutlineOutcome::TranscriptMissing => Err(ApiError::new(ErrorCode::NotFound, format!("no session {id}")).into()),
    }
}

async fn read_outline(client: &TranscriptsClient, id: &SessionId, first: OutlineOutcome) -> Result<Outline> {
    let mut outline = page(first, id, None)?;
    if outline.next.is_none() {
        return Ok(outline);
    }
    // Bound even a peer that keeps advancing the cursor. Allow as much encoded
    // data as the two lists could carry separately.
    let mut remaining = 2 * protocol::frame::MAX_FRAME_BYTES - rrpc::encode(&outline)?.len();
    while let Some(from) = outline.next {
        let cursor = Some(OutlineCursor { from, through: outline.through });
        let page = page(client.outline(id.clone(), cursor).snapshot().await?, id, cursor)?;
        remaining = remaining.checked_sub(rrpc::encode(&page)?.len()).ok_or(Error::TooLarge)?;
        outline.prompts.extend(page.prompts);
        outline.compactions.extend(page.compactions);
        outline.next = page.next;
    }
    outline.validate(id, None)?;
    Ok(outline)
}

#[cfg(test)]
mod tests {
    use std::task::{Context, Waker};

    use protocol::client::v7::ClientToHub;
    use protocol::model::{Place, PromptLine, Seq};
    use rrpc::{Opening, Request};

    use super::*;
    use crate::ClientError;
    use crate::client::queries::control_pipe;

    struct Pages {
        calls: flume::Sender<Request>,
        fail_second: Option<Error>,
    }

    impl rrpc::Link for Pages {
        fn enqueue(&self, _: Request) -> rrpc::Result<rrpc::Pending<Vec<u8>>> {
            panic!("expected a snapshot")
        }

        fn exchange(&self, request: Request) -> rrpc::Task<'_, Opening> {
            assert_eq!(request.method.name, "Transcripts.outline");
            assert_eq!(request.watching, self.calls.is_empty());
            self.calls.send(request).unwrap();
            Box::pin(async move {
                let first = self.calls.len() == 1;
                if !first && let Some(error) = self.fail_second {
                    if error == Error::Expired {
                        return Ok(Opening::Accepted {
                            initial: rrpc::encode(OutlineOutcome::CursorExpired)?,
                            through: 0,
                            next: None,
                        });
                    }
                    return Err(error);
                }
                let n = if first { 1 } else { 3 };
                let initial = rrpc::encode(OutlineOutcome::Found(Outline {
                    session: "chat".into(),
                    through: Seq::new(5),
                    prompts: vec![PromptLine::new(Seq::new(n), "why", 0).placed(Place::new(n))],
                    compactions: Vec::new(),
                    next: first.then_some(Seq::new(3)),
                }))?;
                let next = first.then(|| Box::new(super::super::tests::Idle) as Box<dyn rrpc::Incoming>);
                Ok(Opening::Accepted { initial, through: 5, next })
            })
        }
    }

    #[test]
    fn both_pages_share_one_deadline_and_a_refusal_discards_the_first() {
        for fail_second in
            [None, Some(Error::Expired), Some(Error::Disconnected), Some(Error::Timeout), Some(Error::Unauthorized)]
        {
            let (calls, heard) = flume::unbounded();
            let client = ClientToHub::client(Pages { calls, fail_second });
            let (connection, _) = control_pipe("reader");
            connection
                .use_client_seven(client, |mut read| {
                    let _ = read.as_mut().poll(&mut Context::from_waker(Waker::noop()));
                    Ok(Box::new(()))
                })
                .unwrap();
            let id = SessionId::from("chat");
            let (wake, _woken) = flume::bounded(1);
            let mut task = connection.outline(id.clone(), wake.downgrade()).unwrap();
            let outcome = task.take().map(|item| {
                let Some(Update::Replace(outline)) = item else { panic!("missing outline") };
                outline
            });
            let first = heard.try_recv().unwrap();
            let second = heard.try_recv().unwrap();
            let cursor = Some(OutlineCursor { from: Seq::new(3), through: Seq::new(5) });
            assert_eq!(second.input, rrpc::encode((&id, cursor)).unwrap());
            assert_eq!(first.deadline.unwrap(), second.deadline.unwrap());
            assert!(heard.is_empty());
            if let Some(error) = fail_second {
                let expected = ClientError::from(error);
                assert_eq!(outcome.unwrap_err().to_string(), expected.to_string());
            } else {
                assert_eq!(
                    outcome.unwrap().prompts.iter().map(PromptLine::seq).collect::<Vec<_>>(),
                    [Seq::FIRST, Seq::new(3)]
                );
            }
        }
    }
}
