use protocol::client::chat_lists::ChatList;
use protocol::model::ChatId;

/// A known chat can arrive before its tab. Only a chat previously listed as open can disappear.
pub(super) fn selection(active: Option<&ChatId>, was_open: &[ChatId], list: &ChatList) -> Option<ChatId> {
    let Some(active) = active else { return list.last_worked_in().map(|s| s.id.clone()) };
    if !was_open.contains(active) || list.chats.iter().any(|s| s.id == *active && s.is_open()) {
        return Some(active.clone());
    }
    let open: Vec<_> = list.chats.iter().filter(|s| s.is_open()).map(|s| s.id.clone()).collect();
    neighbor(was_open, active, &open)
}

/// It counts from the chats open before, since one closed before anything was sent in it is deleted, and so is in
/// neither list now.
fn neighbor(was_open: &[ChatId], gone: &ChatId, open: &[ChatId]) -> Option<ChatId> {
    let at = was_open.iter().position(|id| id == gone).unwrap_or(0);
    let still_open_before = was_open[..at].iter().filter(|id| open.contains(id)).count();
    open.get(still_open_before).or_else(|| open.last()).cloned()
}

#[cfg(test)]
mod tests {
    use protocol::fixtures::chat_row;

    use super::*;

    #[test]
    fn a_known_chat_opens_ahead_of_the_tabs_and_stays_until_it_closes() {
        let linked = ChatId::from("linked");
        let other = ChatId::from("other");
        let mut list = ChatList { workspace_id: "w".into(), chats: vec![chat_row("other")] };

        assert_eq!(selection(Some(&linked), &[], &list), Some(linked.clone()));
        assert_eq!(selection(None, &[], &list), Some(other.clone()));

        list.chats[0].last_active_at_ms = 10;
        list.chats.push(chat_row("linked"));
        assert_eq!(selection(None, &[], &list), Some(other.clone()));
        assert_eq!(selection(Some(&linked), std::slice::from_ref(&other), &list), Some(linked.clone()));

        let before = [other.clone(), linked.clone()];
        list.chats[1].closed_at_ms = Some(5);
        assert_eq!(selection(Some(&linked), &before, &list), Some(other));
        list.chats.clear();
        assert_eq!(selection(Some(&linked), &before, &list), None);
    }

    #[test]
    fn closing_a_chat_moves_to_the_next_still_open_or_else_the_last() {
        let ids = |names: &[&str]| names.iter().map(|&name| ChatId::from(name)).collect::<Vec<_>>();
        let was_open = ids(&["a", "b", "c", "d", "e"]);

        assert_eq!(neighbor(&was_open, &"c".into(), &ids(&["a", "b", "d", "e"])), Some("d".into()));
        assert_eq!(neighbor(&was_open, &"c".into(), &ids(&["a", "d", "e"])), Some("d".into()), "with the one before");
        assert_eq!(neighbor(&was_open, &"e".into(), &ids(&["a", "b", "c", "d"])), Some("d".into()), "the last");
        assert_eq!(neighbor(&was_open, &"c".into(), &[]), None);
    }
}
