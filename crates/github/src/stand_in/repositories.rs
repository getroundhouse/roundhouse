use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use parking_lot::Mutex;
use serde_json::{Value, json};

use super::Answer;
use super::pull_requests::{aliased, answered};

/// Each by GitHub's ID for it. One a test hasn't set, or has hidden, isn't there.
#[derive(Clone, Default)]
pub struct Repositories(Arc<Mutex<Set>>);

#[derive(Default)]
struct Set {
    viewers: BTreeMap<String, String>,
    named: BTreeMap<String, String>,
    hidden: Vec<String>,
    hidden_from_lookup: BTreeSet<String>,
    only_to: BTreeMap<String, String>,
    private: BTreeSet<String>,
    pictures: BTreeMap<String, String>,
    served_at: BTreeMap<String, String>,
    failing: bool,
    queries: usize,
}

impl Repositories {
    pub fn viewer(&self, token: &str, login: &str) {
        self.0.lock().viewers.insert(token.to_owned(), login.to_owned());
    }

    pub fn exists(&self, repository: &str) -> bool {
        self.0.lock().named.values().any(|name| name.eq_ignore_ascii_case(repository))
    }

    pub fn is_private(&self, repository: &str) -> Option<bool> {
        let set = self.0.lock();
        let (id, _) = set.named.iter().find(|(_, name)| name.eq_ignore_ascii_case(repository))?;
        Some(set.private.contains(id))
    }

    pub fn set(&self, id: &str, repository: &str) {
        self.0.lock().named.insert(id.to_string(), repository.to_string());
    }

    pub fn picture(&self, id: &str, url: &str) {
        self.0.lock().pictures.insert(id.to_owned(), url.to_owned());
    }

    pub fn hide(&self, id: &str, hidden: bool) {
        let mut set = self.0.lock();
        set.hidden.retain(|kept| kept != id);
        if hidden {
            set.hidden.push(id.to_string());
        }
    }

    /// It's listed as private, as GitHub shows a private one to its owner.
    pub fn show_only_to(&self, id: &str, token: &str) {
        self.visible_to(id, token, true);
    }

    /// Limits repository `id` to `token` and controls whether it is reported as private.
    pub fn visible_to(&self, id: &str, token: &str, private: bool) {
        let mut set = self.0.lock();
        set.only_to.insert(id.to_string(), token.to_string());
        if private {
            set.private.insert(id.to_string());
        } else {
            set.private.remove(id);
        }
    }

    /// Lists `id` in `viewer { repositories(...) }` while returning `NOT_FOUND` for `node(id:)` / `repository(...)`
    /// lookups (e.g. a repository deleted between listing and adding).
    pub fn hide_from_lookup(&self, id: &str) {
        self.0.lock().hidden_from_lookup.insert(id.to_string());
    }

    /// Serves repository `id` from `url` in place of its address on github.com, for a test that has a machine clone
    /// from a repository the test made, such as a `file://` one.
    pub fn serve_at(&self, id: &str, url: &str) {
        self.0.lock().served_at.insert(id.to_string(), url.to_string());
    }

    /// Every read fails with a 503 while `failing`.
    pub fn fail(&self, failing: bool) {
        self.0.lock().failing = failing;
    }

    /// Those it failed included.
    pub fn queries(&self) -> usize {
        self.0.lock().queries
    }

    /// An owner and a name find a repository whatever their case, as GitHub's do.
    pub(super) fn answer(&self, token: &str, body: &str) -> Answer {
        let asked: Value = serde_json::from_str(body).unwrap_or_default();
        let query = asked["query"].as_str().unwrap_or_default();
        let mut set = self.0.lock();
        set.queries += 1;
        if set.failing {
            return Answer::status(503, Vec::new());
        }
        if query.contains("viewer { id login organizations(") {
            let Some(login) = set.viewers.get(token) else { return Answer::status(403, Vec::new()) };
            return answered(
                json!({"viewer":{"id":login,"login":login,"organizations":{"nodes":[],"pageInfo":{"hasNextPage":false}}}}),
            );
        }
        if query.contains("createRepository(input:") {
            return set.create(token, query);
        }
        if query.contains("viewer { repositories(") {
            return answered(set.seen_by(token, query));
        }
        let (mut data, mut errors) = (json!({}), Vec::new());
        let by_name = aliased(query, ": repository(").into_iter().map(|(alias, asked)| {
            let quoted: Vec<&str> = asked.split('"').skip(1).step_by(2).collect();
            let named = format!("{}/{}", quoted.first().unwrap_or(&""), quoted.get(1).unwrap_or(&""));
            let id = set.named.iter().find(|(_, name)| name.eq_ignore_ascii_case(&named)).map(|(id, _)| id.clone());
            (alias, id)
        });
        let by_id = aliased(query, ": node(id:").into_iter().map(|(alias, asked)| {
            let id = asked.split('"').nth(1).unwrap_or_default();
            (alias, set.named.contains_key(id).then(|| id.to_string()))
        });
        for (alias, id) in by_name.chain(by_id).collect::<Vec<_>>() {
            if let Some(id) = id.filter(|id| set.shows(id, token) && !set.hidden_from_lookup.contains(id)) {
                data[alias] = set.repository(&id);
            } else {
                let message = "Could not resolve to a Repository.";
                errors.push(json!({"type": "NOT_FOUND", "path": [alias], "message": message}));
                data[alias] = Value::Null;
            }
        }
        let mut answer = answered(data);
        if let Answer::With { body, .. } = &mut answer
            && !errors.is_empty()
        {
            let mut with: Value = serde_json::from_str(body).unwrap_or_default();
            with["errors"] = json!(errors);
            *body = with.to_string();
        }
        answer
    }
}

impl Set {
    fn create(&mut self, token: &str, query: &str) -> Answer {
        let mut parts = query.split('"');
        let login = parts.nth(1).unwrap_or_default();
        let name = parts.nth(1).unwrap_or_default();
        let full = format!("{login}/{name}");
        if self.viewers.get(token).is_none_or(|viewer| viewer != login)
            || self.named.values().any(|repo| repo.eq_ignore_ascii_case(&full))
        {
            return Answer::status(422, Vec::new());
        }
        let id = format!("R_{full}");
        self.named.insert(id.clone(), full);
        if query.contains("visibility:PRIVATE") {
            self.private.insert(id.clone());
            self.only_to.insert(id.clone(), token.to_owned());
        }
        answered(json!({"createRepository":{"repository":self.repository(&id)}}))
    }

    fn shows(&self, id: &str, token: &str) -> bool {
        !self.hidden.iter().any(|hidden| hidden == id) && self.only_to.get(id).is_none_or(|only| only == token)
    }

    fn seen_by(&self, token: &str, query: &str) -> Value {
        let number = |after: &str| after.chars().take_while(char::is_ascii_digit).collect::<String>().parse().ok();
        let first: usize = query.split("first:").nth(1).and_then(number).unwrap_or(100);
        let after: usize = query.split("after:\"").nth(1).and_then(number).unwrap_or(0);
        let mut seen: Vec<(&String, &String)> = self.named.iter().filter(|(id, _)| self.shows(id, token)).collect();
        seen.sort_by_key(|(_, name)| name.to_lowercase());
        let page: Vec<Value> = seen
            .iter()
            .skip(after)
            .take(first)
            .map(|(id, _)| {
                let mut node = self.repository(id);
                if query.contains("avatarUrl")
                    && let Some(url) = self.pictures.get(*id)
                {
                    node["owner"] = json!({"avatarUrl":url});
                }
                node["isPrivate"] = json!(self.private.contains(*id));
                node
            })
            .collect();
        let has_next = seen.len() > after + first;
        let page_info = json!({"hasNextPage": has_next, "endCursor": (after + first).to_string()});
        json!({"viewer": {"repositories": {"nodes": page, "pageInfo": page_info}}})
    }
}

impl Set {
    fn repository(&self, id: &str) -> Value {
        let named = self.named.get(id).map_or("", String::as_str);
        let url = self.served_at.get(id).cloned().unwrap_or_else(|| format!("https://github.com/{named}"));
        json!({"id": id, "nameWithOwner": named, "url": url, "sshUrl": format!("git@github.com:{named}.git")})
    }
}
