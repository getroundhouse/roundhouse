//! Up to five completed exchanges, with each prompt paired at delivery.
use protocol::model::{Seq, SessionId};
use protocol::short_text::start_of;
use rusqlite::{Connection, params};
use serde::Serialize;

use crate::store::{ByColumn as _, Columns as _, StoreError, columns, seq_column, seq_of};

#[derive(Serialize)]
pub(super) struct Exchange {
    #[serde(skip)]
    pub(super) end: Seq,
    user: String,
    assistant: String,
}

columns! {
    struct Line {
        seq = "e.seq",
        kind = "e.kind",
        prompt = "CASE WHEN json_extract(p.body,'$.from.from') IS NULL OR json_extract(p.body,'$.from.from')='session'
                THEN substr(json_extract(p.body,'$.text'),1,1400) END",
        reply = "CASE WHEN json_extract(e.body,'$.outcome')='success'
              AND NOT coalesce(json_extract(e.body,'$.only_compacted'),0)
              AND NOT coalesce(json_extract(e.body,'$.request_failed'),0)
                THEN substr(json_extract(e.body,'$.result'),1,1400) END",
    }
}

/// Pair prompts at delivery with the successful turn's final reply. A steer joins that turn.
/// Keep scanning past a switch, but never pair an unfinished prompt with the next agent's reply.
pub(super) fn exchanges(conn: &Connection, id: &SessionId, end: Seq) -> Result<Vec<Exchange>, StoreError> {
    let mut query = conn.prepare_cached(&format!(
        "SELECT {}
         FROM events e LEFT JOIN events p ON e.kind='prompt_taken' AND p.session_id=e.session_id
            AND p.seq=json_extract(e.body,'$.prompt') AND p.kind='user_prompt' AND p.subagent IS NULL
            AND NOT EXISTS (SELECT 1 FROM events d WHERE d.session_id=e.session_id AND d.kind='prompt_dropped'
                AND d.seq<=?2 AND json_extract(d.body,'$.prompt')=p.seq)
         WHERE e.session_id=?1 AND e.seq<=?2 AND e.subagent IS NULL
           AND e.kind IN ('agent_changed','turn_ended','prompt_taken')
         ORDER BY e.seq DESC LIMIT 96",
        Line::LIST,
    ))?;
    let c = Line::at(0);
    let mut rows = query.query(params![id.as_str(), seq_column(end)])?;
    let mut turns = Vec::new();
    let Some(last) = rows.next()? else { return Ok(turns) };
    let Some(answer) = last.at::<Option<String>>(c.reply)? else { return Ok(turns) };
    let mut reply = Some(answer);
    let mut through = end;
    let mut requests = Vec::new();
    while let Some(row) = rows.next()? {
        let kind: String = row.at(c.kind)?;
        if kind == "prompt_taken" {
            if let Some(prompt) = row.at::<Option<String>>(c.prompt)? {
                requests.push(prompt);
            }
            continue;
        }
        if let Some(answer) = reply.take() {
            if !requests.is_empty() {
                turns.push(exchange(through, &mut requests, &answer, turns.is_empty()));
            } else if turns.is_empty() {
                return Ok(turns);
            }
        }
        if turns.len() == 5 {
            break;
        }
        requests.clear();
        through = seq_of(row, c.seq)?;
        reply = row.at::<Option<String>>(c.reply)?;
    }
    if let Some(answer) = reply
        && !requests.is_empty()
        && turns.len() < 5
    {
        turns.push(exchange(through, &mut requests, &answer, turns.is_empty()));
    }
    turns.reverse();
    Ok(turns)
}

fn exchange(end: Seq, requests: &mut [String], answer: &str, newest: bool) -> Exchange {
    requests.reverse();
    let prompt = requests.join("\n");
    let budget: usize = if newest { 1400 } else { 650 };
    let user = start_of(&prompt, budget.saturating_sub(answer.chars().count().min(budget / 2))).0.to_owned();
    let assistant = start_of(answer, budget - user.chars().count()).0.to_owned();
    Exchange { end, user, assistant }
}

#[cfg(test)]
mod tests {
    use protocol::capability::conversation::HistoryFormat;
    use protocol::event::{EventBody, TurnOutcome};
    use protocol::fixtures::events::{replied, taken, text, user_prompt};
    use protocol::fixtures::turn_ended;
    use protocol::model::{AgentKind, RunId};

    use super::*;
    use crate::store::lock;
    use crate::store::tests::store_with_session;

    #[test]
    fn the_window_crosses_agent_switches_and_pairs_at_delivery() {
        let dir = tempfile::tempdir().unwrap();
        let store = store_with_session(dir.path());
        let id = SessionId::from("s");
        let add = |body| store.append(&id, Some(RunId::new(1)), &body).unwrap().event.seq;
        for task in ["Investigate", "Plan", "Design", "Review"] {
            let prompt = add(user_prompt(task));
            add(taken(prompt));
            add(replied(&format!("{task} done"), 1, 0.0));
        }
        let unfinished = add(user_prompt("Interrupted before the switch"));
        add(taken(unfinished));
        add(EventBody::AgentChanged {
            from: AgentKind::Claude,
            to: AgentKind::Codex,
            from_name: "First".into(),
            to_name: "Next".into(),
            history: HistoryFormat::Messages,
        });
        let prompt = add(user_prompt("Export"));
        add(taken(prompt));
        let queued = add(user_prompt("Import"));
        add(text("progress", "Only a progress message"));
        add(replied("Exported", 1, 0.0));
        add(taken(queued));
        let steer = add(user_prompt("Include quotes"));
        add(taken(steer));
        let end = add(replied("Imported", 1, 0.0));
        let read = |end| exchanges(&lock(&store.reader), &id, end).unwrap();
        let turns = read(end);
        let pairs: Vec<_> = turns.iter().map(|t| (t.user.as_str(), t.assistant.as_str())).collect();
        assert_eq!(
            pairs,
            [
                ("Plan", "Plan done"),
                ("Design", "Design done"),
                ("Review", "Review done"),
                ("Export", "Exported"),
                ("Import\nInclude quotes", "Imported"),
            ]
        );
        let prompt = add(user_prompt("No answer"));
        add(taken(prompt));
        assert!(read(add(turn_ended(TurnOutcome::Success))).is_empty());
    }

    #[test]
    fn excerpts_bound_unicode_text_and_give_the_newest_exchange_more_room() {
        let prompt = "新".repeat(1800);
        let answer = "答".repeat(1800);
        for (latest, limit) in [(true, 1400), (false, 650)] {
            let pair = exchange(Seq::FIRST, &mut [prompt.clone()], &answer, latest);
            assert_eq!(pair.user.chars().count(), limit / 2);
            assert_eq!(pair.assistant.chars().count(), limit / 2);
        }
    }
}
