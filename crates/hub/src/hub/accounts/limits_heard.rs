use protocol::model::limits::{Covers, Limit};
use protocol::model::{LimitWindow, ModelLabel, UsageLimit};

const FIVE_HOURS: u32 = 5 * 60;
const A_WEEK: u32 = 7 * 24 * 60;

/// A limit heard earlier never replaces one heard later. When `heard` is `every_models_week`, a limit heard earlier
/// that covers less than the whole account and isn't among them has gone, such as a model's week whose label
/// changed. Shortest window first, with a limit on the whole account before a model's.
pub(crate) fn merged(held: Option<&[Limit]>, heard: &[Limit], every_models_week: bool, heard_at_ms: i64) -> Vec<Limit> {
    let mut kept: Vec<Limit> = held.map_or_default(<[Limit]>::to_vec);
    for limit in heard.iter().map(|limit| Limit { heard_at_ms: Some(heard_at_ms), ..limit.clone() }) {
        match kept.iter_mut().find(|held| held.id == limit.id) {
            Some(held) if held.heard_at_ms.is_some_and(|at_ms| at_ms > heard_at_ms) => {}
            Some(held) => *held = limit,
            None => kept.push(limit),
        }
    }
    if every_models_week {
        // Those it names were kept as heard just now, and one another agent heard later stays.
        let heard_since = |limit: &Limit| limit.heard_at_ms.is_some_and(|at_ms| at_ms >= heard_at_ms);
        kept.retain(|limit| limit.covers == Covers::Account || heard_since(limit));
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

/// `None` for a limit the records feed has no form for.
// Goes at client protocol 8. Clients on 6 read limits from the records feed, over a fixed set of windows.
pub(crate) fn for_the_records_feed(limit: &Limit) -> Option<UsageLimit> {
    let (window, model) = match (&limit.covers, limit.window_minutes, &limit.label) {
        (Covers::Account, Some(FIVE_HOURS), _) => (LimitWindow::FiveHours, None),
        (Covers::Account, Some(A_WEEK), _) => (LimitWindow::SevenDays, None),
        (Covers::Models { .. } | Covers::Other, Some(A_WEEK), Some(label)) => {
            (LimitWindow::ModelSevenDays, Some(ModelLabel::new(label.as_str())))
        }
        _ => return None,
    };
    Some(UsageLimit {
        window,
        model,
        used_percent: 100 - limit.left_percent()?,
        resets_at_ms: limit.resets_at_ms,
        heard_at_ms: limit.heard_at_ms,
    })
}

/// A limit said over a fixed set of windows, as the hub keeps it. A model's week is kept by its model, and any other
/// window with no model, whatever model it says. `None` for a window with no name, and a model's week that doesn't
/// say whose.
// Goes at worker protocol 8: a worker of protocol 6 from before reports says its limits in this form, in the log.
pub(crate) fn from_fixed_windows(limit: &UsageLimit) -> Option<Limit> {
    let said = protocol::capability::account::Limit::of(limit);
    let said = match limit.window {
        LimitWindow::ModelSevenDays if limit.model.is_some() => said,
        LimitWindow::FiveHours | LimitWindow::SevenDays => protocol::capability::account::Limit { model: None, ..said },
        LimitWindow::ModelSevenDays | LimitWindow::Unknown => return None,
    };
    Some(Limit { heard_at_ms: limit.heard_at_ms, ..said.kept()? })
}

/// What a test says over the fixed windows, as the hub hears it.
#[cfg(test)]
pub(crate) fn heard(limits: &[UsageLimit]) -> Vec<Limit> {
    limits.iter().filter_map(from_fixed_windows).collect()
}
