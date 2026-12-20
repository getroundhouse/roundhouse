use protocol::model::limits::{Covers, Limit};

/// A limit heard earlier never replaces one heard later. When `heard` is `complete`, a limit heard earlier that isn't
/// among them has gone, such as a model's week whose label changed. Shortest window first, with a limit on the whole
/// account before a model's.
pub(crate) fn merged(held: Option<&[Limit]>, heard: &[Limit], complete: bool, heard_at_ms: i64) -> Vec<Limit> {
    let mut kept: Vec<Limit> = held.map_or_default(<[Limit]>::to_vec);
    for limit in heard.iter().map(|limit| Limit { heard_at_ms: Some(heard_at_ms), ..limit.clone() }) {
        match kept.iter_mut().find(|held| held.id == limit.id) {
            Some(held) if held.heard_at_ms.is_some_and(|at_ms| at_ms > heard_at_ms) => {}
            Some(held) => *held = limit,
            None => kept.push(limit),
        }
    }
    if complete {
        // Those it names were kept as heard just now, and one another agent heard later stays.
        let heard_since = |limit: &Limit| limit.heard_at_ms.is_some_and(|at_ms| at_ms >= heard_at_ms);
        kept.retain(heard_since);
    }
    kept.sort_by(|a, b| in_order(a).cmp(&in_order(b)));
    kept
}

/// When each was heard, which hearing the same again changes, isn't what a client is told of, since it would be told
/// on every hearing of limits that haven't moved.
pub(crate) fn say_the_same(held: &[Limit], read: &[Limit]) -> bool {
    let without_when = |limit: &Limit| Limit { heard_at_ms: None, ..limit.clone() };
    held.len() == read.len() && held.iter().zip(read).all(|(held, read)| without_when(held) == without_when(read))
}

fn in_order(limit: &Limit) -> (Option<u32>, bool, &Option<String>, &str) {
    (limit.window_minutes, limit.covers != Covers::Account, &limit.label, limit.id.as_str())
}
