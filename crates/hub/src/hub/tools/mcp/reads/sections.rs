use protocol::client::sidebar::Section;
use protocol::link::Link;
use protocol::worker::reads::MOST_LISTED;
use serde_json::{Value, json};

use super::calls::problem;
use super::input::invalid;
use super::pages::page;
use crate::hub::tools::mcp::Caller;

pub(super) async fn list(caller: &Caller<'_>, after: Option<usize>) -> Result<Value, Value> {
    let sidebar = caller.hub.blocking(|store| store.sidebar(None)).await.map_err(|e| problem("sidebar", &e))?;
    listed(&sidebar.sections, after)
}

fn listed(sections: &[Section], after: Option<usize>) -> Result<Value, Value> {
    let rows = sections.iter().flat_map(|section| {
        let members = &section.workspaces;
        (0..members.len().max(1)).step_by(MOST_LISTED).map(move |start| {
            let end = (start + MOST_LISTED).min(members.len());
            (section, &members[start..end])
        })
    });
    let offset = after.unwrap_or_default();
    let mut remaining = rows.enumerate().skip(offset).peekable();
    if after.is_some() && (offset == 0 || remaining.peek().is_none()) {
        return Err(invalid("after"));
    }
    let groups = std::iter::from_fn(|| {
        let (index, (section, members)) = remaining.next()?;
        let links: Vec<_> = members.iter().map(|id| Link::Workspace(id.clone()).to_string()).collect();
        let mut row = json!({"section_id":section.id, "name":section.name, "workspaces":links});
        if let Some(icon) = section.icon {
            row["icon"] = json!(icon);
        }
        let next = remaining.peek().map(|_| json!({"after":index+1}));
        Some(([row], next))
    });
    Ok(page(json!({}), |v| &mut v["sections"], groups))
}

#[cfg(test)]
mod tests {
    use protocol::worker::reads::TARGET_ANSWER_BYTES;

    use super::*;

    #[test]
    fn a_section_can_continue_past_the_page_boundary_without_losing_a_member() {
        let ids: Vec<_> = (0..3 * MOST_LISTED).map(|index| format!("{index:036}").into()).collect();
        let section = Section { id: "routes".into(), name: "Routes".into(), icon: None, workspaces: ids.clone() };
        let sections = [section];
        let mut links = Vec::new();
        let mut after = None;
        loop {
            let page = listed(&sections, after).unwrap();
            assert!(page.to_string().len() <= TARGET_ANSWER_BYTES);
            for row in page["sections"].as_array().unwrap() {
                links.extend(row["workspaces"].as_array().unwrap().iter().cloned());
            }
            let Some(next) = page["after"].as_u64() else { break };
            let next = usize::try_from(next).unwrap();
            assert!(Some(next) > after);
            after = Some(next);
        }
        assert!(after.is_some());
        assert_eq!(links, ids.into_iter().map(|id| Link::Workspace(id).to_string()).collect::<Vec<_>>());
    }
}
