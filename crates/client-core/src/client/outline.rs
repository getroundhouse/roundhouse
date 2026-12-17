use protocol::client::transcripts::{Outline, OutlineCursor, OutlineOutcome, TranscriptsClient};
use protocol::client::{ApiError, ErrorCode};
use protocol::model::SessionId;
use rrpc::Error;

use super::{Connection, Result};

impl Connection {
    pub(super) fn outline(&self, id: &SessionId) -> Result<Outline> {
        let session = id.clone();
        let answer = self.snapshot(|client| async move {
            let client = TranscriptsClient::new(client);
            let read = |cursor| client.outline(session.clone(), cursor).snapshot();
            let first = read(None).await?;
            let OutlineOutcome::Found(mut outline) = first else { return Ok(first) };
            outline.validate(&session, None)?;
            if outline.next.is_some() {
                // Bound even a peer that keeps advancing the cursor. Allow as much encoded
                // data as the two lists could carry separately.
                let mut remaining = 2 * protocol::frame::MAX_FRAME_BYTES - rrpc::encode(&outline)?.len();
                while let Some(from) = outline.next {
                    let cursor = Some(OutlineCursor { from, through: outline.through });
                    let result = read(cursor).await?;
                    let OutlineOutcome::Found(page) = result else { return Ok(result) };
                    page.validate(&session, cursor)?;
                    remaining = remaining.checked_sub(rrpc::encode(&page)?.len()).ok_or(Error::TooLarge)?;
                    outline.prompts.extend(page.prompts);
                    outline.compactions.extend(page.compactions);
                    outline.next = page.next;
                }
                outline.validate(&session, None)?;
            }
            Ok(OutlineOutcome::Found(outline))
        })?;
        match answer {
            OutlineOutcome::Found(outline) => Ok(outline),
            OutlineOutcome::CursorExpired => Err(Error::Expired.into()),
            OutlineOutcome::TranscriptMissing => {
                Err(ApiError::new(ErrorCode::NotFound, format!("no session {id}")).into())
            }
        }
    }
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
        fn identity(&self, _: Option<Vec<u8>>) -> rrpc::Result<rrpc::OperationId> {
            panic!("a read has no receipt")
        }

        fn enqueue(&self, _: Request) -> rrpc::Result<rrpc::Pending<Vec<u8>>> {
            panic!("expected a snapshot")
        }

        fn exchange(&self, request: Request) -> rrpc::Task<'_, Opening> {
            assert_eq!(request.method.name, "Transcripts.outline");
            assert!(!request.watching);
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
                Ok(Opening::Accepted { initial, through: 5, next: None })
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
                    assert!(read.as_mut().poll(&mut Context::from_waker(Waker::noop())).is_ready());
                    Ok(Box::new(()))
                })
                .unwrap();
            let id = SessionId::from("chat");
            let outcome = connection.outline(&id);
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
