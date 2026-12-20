use protocol::model::limits::{Covers, Limit, LimitId};

/// What an agent tells of its account's limits at one time.
#[derive(Default)]
pub(crate) struct LimitsTold {
    pub(crate) limits: Vec<Limit>,
    /// Whether `limits` holds every limit the account has.
    pub(crate) complete: bool,
    /// Those it says the account no longer has.
    pub(crate) gone: Vec<LimitId>,
}

#[cfg(test)]
impl LimitsTold {
    /// Some of an account's limits, with nothing said of the rest.
    pub(crate) fn some(limits: Vec<Limit>) -> Self {
        Self { limits, ..Self::default() }
    }
}

/// A limit heard earlier never replaces one heard later. One heard earlier has gone when the agent says so by name, or
/// says every limit the account has and it isn't among them, such as a model's week whose label changed. Shortest
/// window first, with a limit on the whole account before a model's.
pub(crate) fn merged(held: Option<&[Limit]>, told: &LimitsTold, heard_at_ms: i64) -> Vec<Limit> {
    let mut kept: Vec<Limit> = held.map_or_default(<[Limit]>::to_vec);
    // One another agent heard later stays, whatever this one says of it.
    let heard_since = |limit: &Limit| limit.heard_at_ms.is_some_and(|at_ms| at_ms > heard_at_ms);
    kept.retain(|limit| heard_since(limit) || !told.gone.contains(&limit.id));
    for limit in told.limits.iter().map(|limit| Limit { heard_at_ms: Some(heard_at_ms), ..limit.clone() }) {
        match kept.iter_mut().find(|held| held.id == limit.id) {
            Some(held) if heard_since(held) => {}
            Some(held) => *held = limit,
            None => kept.push(limit),
        }
    }
    if told.complete {
        // Those it names were kept as heard just now.
        kept.retain(|limit| limit.heard_at_ms.is_some_and(|at_ms| at_ms >= heard_at_ms));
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
