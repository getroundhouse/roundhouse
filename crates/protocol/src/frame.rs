use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// Far above the largest event a session records, but stops a corrupt stream from growing a buffer without limit.
pub const MAX_FRAME_BYTES: usize = 256 * 1024 * 1024;

pub fn encode<T: Serialize>(value: &T) -> serde_json::Result<Vec<u8>> {
    let mut line = serde_json::to_vec(value)?;
    line.push(b'\n');
    Ok(line)
}

pub fn decode<T: DeserializeOwned>(line: &[u8]) -> serde_json::Result<T> {
    serde_json::from_slice(line)
}

/// The number identifies a waiting caller on control. The operation survives reconnects on either route.
#[derive(Serialize, Deserialize, Debug)]
pub struct Invocation<R> {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation_id: Option<crate::model::RpcId>,
    pub request: R,
}

#[derive(Debug)]
pub struct Call<R> {
    pub id: u64,
    pub request: Result<R, serde_json::Error>,
}

/// A request this build can't read as a whole is from a newer peer, so it still comes back with its call's `id`, for
/// the reader to refuse. Leaving it unanswered would hold the call until the connection closes. Fails only for a frame
/// that names no call.
pub fn read_call<R: DeserializeOwned>(line: &[u8]) -> serde_json::Result<Call<R>> {
    read_invocation(line).map(|(call, _)| call)
}

pub fn read_invocation<R: DeserializeOwned>(line: &[u8]) -> serde_json::Result<(Call<R>, Option<crate::model::RpcId>)> {
    #[derive(Deserialize)]
    #[serde(bound = "R: DeserializeOwned")]
    struct Whole<R> {
        id: u64,
        operation_id: Option<crate::model::RpcId>,
        request: R,
    }
    #[derive(Deserialize)]
    struct Named {
        id: u64,
    }
    match decode::<Whole<R>>(line) {
        Ok(Whole { id, operation_id, request }) => Ok((Call { id, request: Ok(request) }, operation_id)),
        Err(error) => Ok((Call { id: decode::<Named>(line)?.id, request: Err(error) }, None)),
    }
}

/// Reads the `id` of a reply that didn't decode as a whole, so its call can still be ended. Every frame that carries a
/// reply says `"frame":"reply"`.
pub fn reply_id(line: &[u8]) -> Option<u64> {
    #[derive(Deserialize)]
    struct Reply {
        frame: String,
        id: Option<u64>,
    }
    let reply = decode::<Reply>(line).ok()?;
    if reply.frame == "reply" { reply.id } else { None }
}

const KEPT_BUFFER_BYTES: usize = 1024 * 1024;

/// Empties the buffer, and frees one that grew to take a large frame, which the connection would otherwise hold for as
/// long as it lasts.
pub fn clear_buffer(buffer: &mut Vec<u8>) {
    buffer.clear();
    if buffer.capacity() > KEPT_BUFFER_BYTES {
        buffer.shrink_to_fit();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::{ContentBlock, EventBody, FileChange, LineMark};
    use crate::model::{AgentKind, DiffSide, ProjectId, SessionId, SessionStatus, WorkspaceId, WorkspaceStatus};
    use crate::prompt::{Prompt, PromptFrom};

    #[test]
    fn a_buffer_that_took_a_large_frame_is_let_go() {
        let (mut small, mut large) = (Vec::with_capacity(64), vec![0; KEPT_BUFFER_BYTES + 1]);
        small.push(1);

        clear_buffer(&mut small);
        clear_buffer(&mut large);

        assert!(small.is_empty() && small.capacity() >= 64, "a small one is kept to use again");
        assert_eq!(large.capacity(), 0);
    }

    #[test]
    fn a_frame_is_exactly_one_line() {
        let body = EventBody::UserPrompt {
            client_msg_id: None,
            prompt: Prompt::new("line one\nline two"),
            from: PromptFrom::Person,
        };
        let line = encode(&body).unwrap();
        assert_eq!(line.iter().position(|b| *b == b'\n'), Some(line.len() - 1));
        assert_eq!(line.last(), Some(&b'\n'));
        assert_eq!(decode::<EventBody>(&line).unwrap(), body);
    }

    #[test]
    fn ids_are_plain_strings_on_the_wire() {
        assert_eq!(encode(&SessionId::from("abc")).unwrap(), b"\"abc\"\n");
        assert_eq!(decode::<SessionId>(br#""abc""#).unwrap(), SessionId::from("abc"));
        assert_eq!(decode::<WorkspaceId>(br#""abc""#).unwrap(), WorkspaceId::from("abc"));
        assert_eq!(decode::<ProjectId>(br#""abc""#).unwrap(), ProjectId::from("abc"));
    }

    #[test]
    fn unknown_variants_and_fields_decode_instead_of_failing() {
        let body: EventBody = decode(br#"{"type":"from_the_future","x":1}"#).unwrap();
        assert_eq!(body, EventBody::Unknown);
        let block: ContentBlock = decode(br#"{"type":"hologram"}"#).unwrap();
        assert_eq!(block, ContentBlock::Unknown);
        let body: EventBody =
            decode(br#"{"type":"user_prompt","text":"hi","client_msg_id":null,"later":true}"#).unwrap();
        assert_eq!(
            body,
            EventBody::UserPrompt { client_msg_id: None, prompt: Prompt::new("hi"), from: PromptFrom::Person }
        );
        assert_eq!(decode::<WorkspaceStatus>(br#""from_the_future""#).unwrap(), WorkspaceStatus::Unknown);
        assert_eq!(decode::<SessionStatus>(br#""from_the_future""#).unwrap(), SessionStatus::Unknown);
        assert_eq!(decode::<AgentKind>(br#""from_the_future""#).unwrap(), AgentKind::Unknown);
        assert_eq!(decode::<DiffSide>(br#""from_the_future""#).unwrap(), DiffSide::Unknown);
        assert_eq!(decode::<FileChange>(br#"{"kind":"renamed","to":"b.rs"}"#).unwrap(), FileChange::Unknown);
        assert_eq!(decode::<LineMark>(br#""moved""#).unwrap(), LineMark::Unknown);
    }
}
