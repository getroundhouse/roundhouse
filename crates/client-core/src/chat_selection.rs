use protocol::client::chat_lists::{ChatList, ChatRow};
use protocol::model::ChatId;

/// A link or a create reply can name a chat before the list has it. Only a chat that was listed as open can close.
pub fn closed_between(before: Option<&ChatList>, now: &ChatList) -> Vec<ChatId> {
    let open = |id: &ChatId| now.chats.iter().any(|chat| chat.id == *id && chat.is_open());
    let listed = before.into_iter().flat_map(|list| &list.chats).filter(|chat| chat.is_open());
    listed.filter(|chat| !open(&chat.id)).map(|chat| chat.id.clone()).collect()
}

/// The chat to show next. After one that's `gone`, that's the next still open of those listed `before`, or else the
/// last. Otherwise it's the one last worked in. The list can still have the one that's gone, or have deleted it.
pub fn next(gone: Option<&ChatId>, before: Option<&ChatList>, now: &ChatList) -> Option<ChatId> {
    let open: Vec<_> = now.chats.iter().filter(|chat| chat.is_open() && Some(&chat.id) != gone).collect();
    let was_open = || before.into_iter().flat_map(|list| &list.chats).filter(|chat| chat.is_open());
    let next = if was_open().any(|chat| Some(&chat.id) == gone) {
        let earlier = was_open().take_while(|chat| Some(&chat.id) != gone);
        let still_open = earlier.filter(|chat| open.iter().any(|other| other.id == chat.id)).count();
        open.get(still_open).or(open.last()).copied()
    } else {
        ChatRow::last_worked_in(open)
    };
    next.map(|chat| chat.id.clone())
}

#[cfg(test)]
mod tests {
    use protocol::fixtures::chat_row;

    use super::*;

    /// One chat for each letter, the first last worked in.
    fn list(ids: &str) -> ChatList {
        let rows = ids.chars().zip(0..);
        let chats = rows.map(|(id, at)| ChatRow { last_active_at_ms: -at, ..chat_row(&id.to_string()) }).collect();
        ChatList { workspace_id: "w".into(), chats }
    }

    #[test]
    fn only_a_chat_that_was_listed_as_open_can_close() {
        let (open, absent) = (list("ab"), list("a"));
        let mut closed = open.clone();
        closed.chats[1].closed_at_ms = Some(5);

        for before in [None, Some(&absent), Some(&closed)] {
            for now in [&absent, &closed, &open] {
                assert_eq!(closed_between(before, now), [], "{before:?} to {now:?}");
            }
        }
        assert_eq!(closed_between(Some(&open), &open), []);
        assert_eq!(closed_between(Some(&open), &absent), ["b".into()]);
        assert_eq!(closed_between(Some(&open), &closed), ["b".into()]);
    }

    #[test]
    fn closing_a_chat_moves_to_the_next_still_open_or_else_the_last() {
        for (gone, now, shows) in [
            (Some("c"), "abde", Some("d")),
            (Some("c"), "ade", Some("d")),
            (Some("e"), "abcd", Some("d")),
            (Some("c"), "abcde", Some("d")),
            (Some("c"), "c", None),
            (Some("c"), "", None),
            (Some("unlisted"), "ab", Some("a")),
            (None, "ab", Some("a")),
        ] {
            let next = next(gone.map(ChatId::from).as_ref(), Some(&list("abcde")), &list(now));
            assert_eq!(next, shows.map(ChatId::from), "{gone:?} from {now:?}");
        }
    }
}
