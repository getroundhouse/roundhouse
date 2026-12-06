//! The model: what `merged` and `kept_over` should give, by the rules the module above lists.

use std::collections::BTreeMap;

use crate::hunk::lines;

/// What a side does to one base line. `Replace(0)` takes it away.
#[derive(Clone, Copy)]
pub(super) enum Op {
    Keep,
    Replace(usize),
}

/// How a side is made of a base of `ops.len()` lines.
pub(super) struct Plan {
    /// How many lines it puts in before each base line, and, last, after the last.
    pub(super) put_in: Vec<usize>,
    pub(super) ops: Vec<Op>,
    /// Whether its text ends with a line ending.
    pub(super) ended: bool,
    /// Whether it puts in, last, a line that ends in a CR and has no ending.
    pub(super) ends_in_a_cr: bool,
}

impl Plan {
    pub(super) fn keeping(lines: usize, ended: bool) -> Plan {
        Plan { put_in: vec![0; lines + 1], ops: vec![Op::Keep; lines], ended, ends_in_a_cr: false }
    }
}

/// A change of one side, by rule 3: base lines `start..end` become `new`.
#[derive(Clone)]
struct Unit {
    mine: bool,
    start: usize,
    end: usize,
    new: Vec<Line>,
}

/// A line with its ending, as rule 1 ends it. `given` is the ending rule 1 gave a last line that had none and ends in a
/// CR, which rule 7 takes off alone. The generators leave any other last line with no ending only where rule 1 gives
/// back the ending it had, so rule 7 takes off its whole ending.
#[derive(Clone, PartialEq)]
pub(super) struct Line {
    ended: String,
    given: &'static str,
}

impl Line {
    fn plain(ended: String) -> Line {
        Line { ended, given: "" }
    }

    fn ending(&self) -> &'static str {
        if self.ended.ends_with("\r\n") { "\r\n" } else { "\n" }
    }
}

/// A text, its lines each with an ending (rule 1), and its changes of the base, by rules 2 and 3. `alone` is the
/// ending rule 1 gives a text's only line that has none, which only a base says.
pub(super) struct Side {
    lines: Vec<Line>,
    units: Vec<Unit>,
    pub(super) text: String,
    alone: &'static str,
}

impl Side {
    /// A text of `lines`, with no last ending only where `ended` is false and rule 1 gives the last line back the
    /// ending it has, or it's a line that ends in a CR, which the generators leave last and with no ending.
    fn of(lines: Vec<Line>, units: Vec<Unit>, ended: bool, alone: &'static str) -> Side {
        let unended = lines.split_last().is_some_and(|(last, before)| {
            !last.given.is_empty() || (!ended && last.ending() == given_after(before, alone))
        });
        Side { text: text_of(&lines, !unended), lines, units, alone }
    }
}

fn ending_len(line: &str) -> usize {
    if line.ends_with("\r\n") { 2 } else { usize::from(line.ends_with('\n')) }
}

pub(super) fn without_ending(line: &str) -> &str {
    &line[..line.len() - ending_len(line)]
}

/// The ending rule 1 gives a last line with no ending after `before`: the ending of the line before it, or `alone`.
fn given_after(before: &[Line], alone: &'static str) -> &'static str {
    before.last().map_or(alone, Line::ending)
}

/// `lines` as a text, with the last one's ending taken off unless `ended`, by rule 7.
fn text_of(lines: &[Line], ended: bool) -> String {
    let mut text: String = lines.iter().map(|line| line.ended.as_str()).collect();
    if !ended && let Some(last) = lines.last() {
        let ending = if last.given.is_empty() { ending_len(&last.ended) } else { last.given.len() };
        text.truncate(text.len() - ending);
    }
    text
}

/// A line that ends in a CR and has no ending, last in a text after `before`.
fn ending_in_a_cr(name: &str, before: &[Line], alone: &'static str) -> Line {
    let given = given_after(before, alone);
    Line { ended: format!("{name}\r{given}"), given }
}

/// `n` unique lines, `L0` on, each ended as `ending` says, the last ending in a CR and with no ending where
/// `ends_in_a_cr`.
pub(super) fn base_of(n: usize, ending: &mut dyn FnMut() -> &'static str, ended: bool, ends_in_a_cr: bool) -> Side {
    let mut base_lines: Vec<Line> = (0..n).map(|at| Line::plain(format!("L{at}{}", ending()))).collect();
    let ends_in_a_cr = ends_in_a_cr && n > 0;
    // Rule 1 gives a base's only line with no ending that of its first line with one, so of a line before its last
    // where there is one, and a line feed otherwise, since the last has none.
    let alone = base_lines[..n.saturating_sub(1)].first().map_or("\n", Line::ending);
    if ends_in_a_cr {
        base_lines[n - 1] = ending_in_a_cr(&format!("L{}", n - 1), &base_lines[..n - 1], alone);
    }
    let mut base = Side::of(base_lines, Vec::new(), ended, alone);
    base.alone = lines(&base.text)
        .into_iter()
        .find(|line| line.ends_with('\n'))
        .map_or("\n", |line| if line.ends_with("\r\n") { "\r\n" } else { "\n" });
    base
}

/// The run being made, as its first base line, the line after its last, and the lines it puts in.
type Run = Option<(usize, usize, Vec<Line>)>;

/// Ends the run being made, as one-line changes where it replaced lines with as many (rule 3).
fn close(run: &mut Run, units: &mut Vec<Unit>, mine: bool) {
    let Some((start, end, new)) = run.take() else { return };
    if end - start == new.len() {
        let each = new.into_iter().enumerate();
        units.extend(each.map(|(at, line)| Unit { mine, start: start + at, end: start + at + 1, new: vec![line] }));
    } else {
        units.push(Unit { mine, start, end, new });
    }
}

/// The side `plan` makes of `base`, its own lines tagged `t` or `m` and counted, so none is found anywhere else, and
/// each ended as `ending` says. A side that keeps a base's last line that ends in a CR keeps it last, with no ending,
/// since anything else is another line.
pub(super) fn made(base: &Side, plan: &Plan, mine: bool, ending: &mut dyn FnMut() -> &'static str) -> Side {
    let tag = if mine { 'm' } else { 't' };
    let n = base.lines.len();
    let keeps_a_cr =
        base.lines.last().is_some_and(|last| !last.given.is_empty()) && matches!(plan.ops.last(), Some(Op::Keep));
    let (mut lines, mut units, mut count) = (Vec::new(), Vec::new(), 0);
    let mut run: Run = None;
    for at in 0..=n {
        let putting_in = if at == n && keeps_a_cr { 0 } else { plan.put_in[at] };
        for _ in 0..putting_in {
            count += 1;
            let line = Line::plain(format!("{tag}{count}{}", ending()));
            lines.push(line.clone());
            run.get_or_insert_with(|| (at, at, Vec::new())).2.push(line);
        }
        let Some(op) = plan.ops.get(at) else { break };
        match *op {
            Op::Keep => {
                close(&mut run, &mut units, mine);
                lines.push(base.lines[at].clone());
            }
            Op::Replace(by) => {
                let taking = run.get_or_insert_with(|| (at, at, Vec::new()));
                taking.1 = at + 1;
                for _ in 0..by {
                    count += 1;
                    let line = Line::plain(format!("{tag}{count}{}", ending()));
                    lines.push(line.clone());
                    taking.2.push(line);
                }
            }
        }
    }
    if plan.ends_in_a_cr && !keeps_a_cr {
        let line = ending_in_a_cr(&format!("{tag}{}", count + 1), &lines, base.alone);
        lines.push(line.clone());
        run.get_or_insert_with(|| (n, n, Vec::new())).2.push(line);
    }
    close(&mut run, &mut units, mine);
    Side::of(lines, units, plan.ended && !keeps_a_cr, base.alone)
}

/// Rule 4.
fn touch(a: &Unit, b: &Unit) -> bool {
    match (a.start == a.end, b.start == b.end) {
        (false, false) => a.start < b.end && b.start < a.end,
        (true, true) => a.start == b.start,
        (true, false) => b.start < a.start && a.start < b.end,
        (false, true) => a.start < b.start && b.start < a.end,
    }
}

/// The base lines a run of the merge covers.
fn span(units: &[Unit], run: &[usize]) -> (usize, usize) {
    let start = run.iter().map(|&at| units[at].start).min().unwrap_or_default();
    let end = run.iter().map(|&at| units[at].end).max().unwrap_or_default();
    (start, end)
}

/// Rule 5's runs, each the changes that touch, joined as a graph rather than swept down the base as the merge does,
/// in order down the base.
fn runs(units: &[Unit]) -> Vec<Vec<usize>> {
    fn root(joined: &[usize], mut at: usize) -> usize {
        while joined[at] != at {
            at = joined[at];
        }
        at
    }
    let mut joined: Vec<usize> = (0..units.len()).collect();
    for (a, one) in units.iter().enumerate() {
        for (b, other) in units.iter().enumerate() {
            if one.mine != other.mine && touch(one, other) {
                let (a, b) = (root(&joined, a), root(&joined, b));
                joined[a] = b;
            }
        }
    }
    let mut by_root: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for at in 0..units.len() {
        by_root.entry(root(&joined, at)).or_default().push(at);
    }
    let mut runs: Vec<Vec<usize>> = by_root.into_values().collect();
    runs.sort_by_key(|run| span(units, run));
    runs
}

/// A side's version of a run of the merge: the base's lines across it, with that side's changes in it.
fn version(base: &[Line], units: &[Unit], run: &[usize], mine: bool) -> Vec<Line> {
    let (start, end) = span(units, run);
    let mut own: Vec<&Unit> = run.iter().map(|&at| &units[at]).filter(|unit| unit.mine == mine).collect();
    own.sort_by_key(|unit| (unit.start, unit.end));
    let mut made = Vec::new();
    let mut from = start;
    for unit in own {
        made.extend_from_slice(&base[from..unit.start]);
        made.extend_from_slice(&unit.new);
        from = unit.end;
    }
    made.extend_from_slice(&base[from..end]);
    made
}

/// Rules 4 and 5: the merged lines, `None` where a run clashes, and the lines with mine kept over theirs.
fn modelled_lines(base: &[Line], units: &[Unit]) -> (Option<Vec<Line>>, Vec<Line>) {
    let (mut merged, mut kept, mut at) = (Some(Vec::new()), Vec::new(), 0);
    for run in runs(units) {
        let (start, end) = span(units, &run);
        assert!(start >= at, "runs of the merge overlap");
        let changed_by = |mine: bool| run.iter().any(|&unit| units[unit].mine == mine);
        let (theirs, mine) = (version(base, units, &run, false), version(base, units, &run, true));
        let (merged_run, kept_run) = match (changed_by(false), changed_by(true)) {
            (true, false) => (Some(theirs.clone()), theirs),
            (false, true) => (Some(mine.clone()), mine),
            _ => ((theirs == mine).then(|| mine.clone()), mine),
        };
        merged = merged.zip(merged_run).map(|(mut lines, run): (Vec<Line>, Vec<Line>)| {
            lines.extend_from_slice(&base[at..start]);
            lines.extend(run);
            lines
        });
        kept.extend_from_slice(&base[at..start]);
        kept.extend(kept_run);
        at = end;
    }
    if let Some(merged) = &mut merged {
        merged.extend_from_slice(&base[at..]);
    }
    kept.extend_from_slice(&base[at..]);
    (merged, kept)
}

/// Whether a text ends with a line ending, and `None` for an empty one, which has no last line.
fn ending_of(text: &str) -> Option<bool> {
    (!text.is_empty()).then(|| text.ends_with('\n'))
}

/// Rule 6: the result's last ending, or `Err` with mine's where both changed it differently.
fn decided_ending(base: Option<bool>, theirs: Option<bool>, mine: Option<bool>) -> Result<Option<bool>, Option<bool>> {
    let changed = |side: Option<bool>| side.is_some() && side != base;
    match (changed(theirs), changed(mine)) {
        (true, true) if theirs != mine => Err(mine),
        (true, _) => Ok(theirs),
        (false, true) => Ok(mine),
        (false, false) => Ok(base),
    }
}

/// What `merged` and `kept_over` should give, by the rules above.
pub(super) fn modelled(base: &Side, theirs: &Side, mine: &Side) -> (Option<String>, String) {
    let units: Vec<Unit> = theirs.units.iter().chain(&mine.units).cloned().collect();
    let (merged_lines, kept_lines) = modelled_lines(&base.lines, &units);
    let ending = decided_ending(ending_of(&base.text), ending_of(&theirs.text), ending_of(&mine.text));
    let finished = |lines: &[Line], ending: Option<bool>| text_of(lines, ending != Some(false));
    let merged = merged_lines.zip(ending.ok()).map(|(lines, ending)| finished(&lines, ending));
    let kept = finished(&kept_lines, ending.unwrap_or_else(|mine| mine));
    (merged, kept)
}
