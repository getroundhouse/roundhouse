use serde_json::Value;

use super::capture::Entry;

pub trait Lines: Send + Sync {
    /// A line the adapter writes is matched with one in the capture by its kind, such as `control_request/interrupt`.
    fn kind(&self, line: &Value) -> String;

    /// Where a line the adapter writes holds IDs it makes afresh each time, such as a prompt's, as paths of keys.
    fn fresh_ids(&self, line: &Value) -> &'static [&'static [&'static str]];

    /// A request the adapter writes at a time of its own rather than at a step's, so it's answered whenever it comes.
    fn by_itself(&self, line: &Value) -> bool;

    /// The ID of the adapter's request that `line`, the CLI's, answers, if it answers one.
    fn answers<'a>(&self, line: &'a Value) -> Option<&'a str>;

    /// `captured` made the answer to `request`, or an answer saying the capture has none.
    fn answer(&self, captured: Option<&Value>, request: &Value) -> Value;
}

pub fn asked_by_itself<'a>(lines: &dyn Lines, entries: &'a [Entry]) -> Vec<(String, &'a str)> {
    let mut asked = Vec::new();
    for entry in entries {
        if let Entry::ToCli(line) = entry
            && lines.by_itself(line)
        {
            asked.extend(ids_in(line, lines.fresh_ids(line)).into_iter().map(|id| (lines.kind(line), id)));
        }
    }
    asked
}

pub(crate) fn ids_in<'a>(line: &'a Value, paths: &[&[&str]]) -> Vec<&'a str> {
    let at = |path: &&[&str]| path.iter().try_fold(line, |value, key| value.get(key)).and_then(Value::as_str);
    paths.iter().filter_map(at).collect()
}
