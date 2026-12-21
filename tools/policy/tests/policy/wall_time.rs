//! Look at tokens, including arguments to macros such as `assert!` and `select!`. This checks common spellings,
//! without resolving types, following imports across files or expanding macros.

use std::collections::{BTreeMap, BTreeSet};

use proc_macro2::{Delimiter, TokenStream, TokenTree};

const FIXED: &str = "for_what_mustnt_happen";

pub(super) fn waits(path: &str, source: &str) -> Vec<String> {
    if ![FIXED, "elapsed", "duration_since", "Instant", "timeout", "until", "up_to"]
        .iter()
        .any(|word| source.contains(word))
    {
        return Vec::new();
    }
    let tests = path.split('/').any(|part| matches!(part, "tests" | "tests.rs" | "testing" | "testing.rs"))
        || path.ends_with("_tests.rs");
    let mut found = Vec::new();
    let code = source.parse().unwrap_or_else(|error| panic!("{path}: {error}"));
    items(code, tests, &Scope::default(), &mut found);
    found
}

#[derive(Clone, Default)]
struct Scope {
    durations: BTreeMap<String, String>,
    measured: BTreeSet<String>,
    aliases: BTreeSet<String>,
    paused: bool,
    system: BTreeSet<String>,
    std_instant: bool,
}

fn items(code: TokenStream, mut tests: bool, outer: &Scope, found: &mut Vec<String>) {
    let tokens: Vec<_> = code.into_iter().collect();
    let mut scope = outer.clone();
    scope.declarations(&tokens);
    let mut start = 0;
    for (at, token) in tokens.iter().enumerate() {
        if punct(token, ';') {
            start = at + 1;
        }
        let TokenTree::Group(group) = token else { continue };
        if group.delimiter() == Delimiter::Bracket
            && at >= 2
            && punct(&tokens[at - 1], '!')
            && punct(&tokens[at - 2], '#')
        {
            tests |= compact(&group.stream().into_iter().collect::<Vec<_>>()) == "cfg(test)";
        }
        if group.delimiter() != Delimiter::Brace {
            continue;
        }
        let header = &tokens[start..at];
        start = at + 1;
        let attrs: String = header
            .iter()
            .filter_map(|token| match token {
                TokenTree::Group(attr) if attr.delimiter() == Delimiter::Bracket => {
                    Some(compact(std::slice::from_ref(token)))
                }
                _ => None,
            })
            .collect();
        let test = tests
            || attrs.contains("[cfg(test)]")
            || attrs.contains("[test]")
            || attrs.contains("[cfg(all(test,")
            || attrs.contains("[cfg(any(test,")
            || attrs.contains("::test(")
            || attrs.contains("::test]");
        let function = header.windows(2).find_map(|pair| match pair {
            [TokenTree::Ident(keyword), TokenTree::Ident(name)] if keyword == "fn" => Some(name),
            _ => None,
        });
        if let Some(name) = function {
            if test {
                let mut body = scope.clone();
                body.paused = attrs.contains("start_paused=true");
                let mut calls = Vec::new();
                body.inspect(&group.stream().into_iter().collect::<Vec<_>>(), &mut calls);
                found.extend(calls.into_iter().map(|call| format!("{name} {call}")));
            }
        } else {
            items(group.stream(), test, &scope, found);
        }
    }
}

fn punct(token: &TokenTree, mark: char) -> bool {
    matches!(token, TokenTree::Punct(p) if p.as_char() == mark)
}

fn compact(tokens: &[TokenTree]) -> String {
    let mut text = String::new();
    for token in tokens {
        match token {
            TokenTree::Literal(literal) if literal.to_string().contains('"') => text.push_str("\"\""),
            TokenTree::Group(group) => {
                let (open, close) = match group.delimiter() {
                    Delimiter::Parenthesis => ('(', ')'),
                    Delimiter::Bracket => ('[', ']'),
                    Delimiter::Brace => ('{', '}'),
                    Delimiter::None => continue,
                };
                text.push(open);
                text.push_str(&compact(&group.stream().into_iter().collect::<Vec<_>>()));
                text.push(close);
            }
            other => text.push_str(&other.to_string()),
        }
    }
    text
}

impl Scope {
    fn declarations(&mut self, tokens: &[TokenTree]) {
        for (at, token) in tokens.iter().enumerate() {
            let TokenTree::Ident(word) = token else { continue };
            if word == FIXED
                && let [TokenTree::Ident(as_), TokenTree::Ident(alias), ..] = &tokens[at + 1..]
                && as_ == "as"
            {
                self.aliases.insert(alias.to_string());
            }
            if word == "use" {
                let path = compact(tokens[at + 1..].split(|t| punct(t, ';')).next().unwrap());
                if let Some(names) = path.strip_prefix("std::time::") {
                    self.std_instant |= names.trim_matches(['{', '}']).split(',').any(|name| name == "Instant");
                }
            }
            if word == "const" {
                self.bind(&tokens[at + 1..]);
            }
        }
    }

    fn bind(&mut self, tokens: &[TokenTree]) {
        let [TokenTree::Ident(name), rest @ ..] = tokens else { return };
        let statement = rest.split(|t| punct(t, ';')).next().unwrap();
        let Some(eq) = statement.iter().position(|t| punct(t, '=')) else { return };
        let rhs = &statement[eq + 1..];
        let value = compact(rhs);
        let name = name.to_string();
        self.measured.remove(&name);
        self.durations.remove(&name);
        self.system.remove(&name);
        if duration(&value) {
            self.durations.insert(name, value);
        } else if value == "std::time::Instant::now()" || (self.std_instant && value == "Instant::now()") {
            self.system.insert(name);
        } else if self.wall_clock(rhs, &value) && stopwatch(&value) {
            self.measured.insert(name);
        }
    }

    fn wall_clock(&self, tokens: &[TokenTree], text: &str) -> bool {
        !self.paused
            || text.contains("std::time::Instant")
            || mentions(tokens, &self.system)
            || (self.std_instant && text.contains("Instant::now") && !text.contains("tokio::time::Instant"))
    }

    fn system_now(&self, before: &[TokenTree]) -> bool {
        // At most the path `std::time::Instant::now`.
        let path = compact(&before[before.len().saturating_sub(10)..]);
        path.ends_with("std::time::Instant::now") || (self.std_instant && !path.ends_with("tokio::time::Instant::now"))
    }

    fn inspect(&mut self, tokens: &[TokenTree], found: &mut Vec<String>) {
        self.declarations(tokens);
        for (at, token) in tokens.iter().enumerate() {
            // A measurement can be taken while paused and asserted after resuming.
            if matches!(token, TokenTree::Ident(name) if name == "let") {
                self.bind(&tokens[at + 1..]);
            }
            let TokenTree::Group(group) = token else { continue };
            let before = &tokens[..at];
            let args: Vec<_> = group.stream().into_iter().collect();
            match before {
                [.., TokenTree::Ident(name), bang] if punct(bang, '!') && name.to_string().contains("assert") => {
                    self.assertion(&name.to_string(), &args, found);
                }
                [.., TokenTree::Ident(name)] if group.delimiter() == Delimiter::Parenthesis => {
                    let module = match before {
                        [.., TokenTree::Ident(module), a, b, _] if punct(a, ':') && punct(b, ':') => module.to_string(),
                        _ => String::new(),
                    };
                    let argument = usize::from(name == "wait_timeout");
                    if let Some(bound) = args.split(|t| punct(t, ',')).nth(argument) {
                        self.call(&module, &name.to_string(), bound, found);
                    }
                    if name == "now"
                        && module == "Instant"
                        && (!self.paused || self.system_now(before))
                        && let [plus, rest @ ..] = &tokens[at + 1..]
                        && punct(plus, '+')
                    {
                        let bound = rest.split(|t| punct(t, ',') || punct(t, ';')).next().unwrap();
                        self.deadline("Instant::now()+", &compact(bound), found);
                    }
                }
                _ => {}
            }
            if !args.is_empty() {
                self.clone().inspect(&args, found);
            }
        }
    }

    fn assertion(&self, name: &str, args: &[TokenTree], found: &mut Vec<String>) {
        // Ignore diagnostic arguments. A test can report how long it took.
        let operands = if name.ends_with("_eq") || name.ends_with("_ne") { 2 } else { 1 };
        for operand in args.split(|t| punct(t, ',')).take(operands) {
            let text = compact(operand);
            if mentions(operand, &self.measured) || (self.wall_clock(operand, &text) && stopwatch(&text)) {
                found.push(format!("assert {text}"));
                break;
            }
        }
    }

    fn call(&mut self, module: &str, name: &str, bound: &[TokenTree], found: &mut Vec<String>) {
        match name {
            "pause" if module == "time" => self.paused = true,
            "resume" if module == "time" => self.paused = false,
            FIXED if module == "task" && self.paused => {}
            FIXED => found.push(format!("{module}::{FIXED} {}", compact(bound))),
            _ if self.aliases.contains(name) => found.push(format!("{FIXED} {}", compact(bound))),
            "timeout" if !self.paused => self.deadline(name, &compact(bound), found),
            "recv_timeout" | "send_timeout" | "wait_timeout" => self.deadline(name, &compact(bound), found),
            "until" | "until_ok" | "until_ok_async" | "until_or_say" | "up_to"
                if !self.paused || module == "thread" =>
            {
                self.deadline(name, &compact(bound), found);
            }
            _ => {}
        }
    }

    fn deadline(&self, call: &str, first: &str, found: &mut Vec<String>) {
        let value = self.durations.get(first).map_or(first, String::as_str);
        if duration(value) {
            found.push(format!("{call} {value}"));
        }
    }
}

fn mentions(tokens: &[TokenTree], names: &BTreeSet<String>) -> bool {
    tokens.iter().any(|t| matches!(t, TokenTree::Ident(id) if names.contains(&id.to_string())))
}

fn duration(value: &str) -> bool {
    value
        .strip_prefix("std::time::")
        .or_else(|| value.strip_prefix("tokio::time::"))
        .unwrap_or(value)
        .starts_with("Duration::")
}

fn stopwatch(value: &str) -> bool {
    value.contains(".elapsed()")
        || value.contains("Instant::now().duration_since(")
        || value.contains("Instant::now()-")
        || value.contains("Instant::now()<")
        || value.contains("Instant::now()>")
}

#[test]
fn waits_in_tests_include_their_helpers_and_macro_arguments() {
    let source = r#"
        use waiting::thread::for_what_mustnt_happen as delay;
        fn production() { timeout(Duration::from_secs(3), job()); assert!(started.elapsed() < LIMIT); }
        #[cfg(test)] mod checks {
            const LOCAL: Duration = Duration::from_secs(1);
            fn helper() { delay(LOCAL); rx.recv_timeout(LOCAL); }
            #[test] fn check() {
                waiting::thread::for_what_mustnt_happen(short);
                let limit = Duration::from_millis(9);
                assert!(timeout(limit, job()).is_ok());
                let deadline = Instant::now() + limit;
                waiting::thread::until(limit, "ready", ready);
            }
        }
        #[tokio::test] async fn runs() {
            tokio::select! { _ = waiting::task::for_what_mustnt_happen(long) => {} }
            tokio::time::timeout(std::time::Duration::from_secs(2), read()).await;
        }
    "#;
    assert_eq!(
        waits("src/lib.rs", source),
        [
            "helper for_what_mustnt_happen LOCAL",
            "helper recv_timeout Duration::from_secs(1)",
            "check thread::for_what_mustnt_happen short",
            "check timeout Duration::from_millis(9)",
            "check Instant::now()+ Duration::from_millis(9)",
            "check until Duration::from_millis(9)",
            "runs task::for_what_mustnt_happen long",
            "runs timeout std::time::Duration::from_secs(2)",
        ]
    );
}

#[test]
fn a_stopwatch_in_an_assertion_includes_a_local_measurement_but_excludes_diagnostics() {
    let source = r#"
        fn check() {
            assert!(start.elapsed() < LIMIT, "late: {:?}", start.elapsed());
            let took = start.elapsed();
            assert_eq!(expected, took.as_millis());
            assert!(Instant::now().duration_since(start) >= LIMIT);
            assert!(ready, "elapsed: {:?}", start.elapsed());
            assert_eq!("start.elapsed()", text);
            // timeout(Duration::from_secs(2), job());
        }
    "#;
    assert_eq!(
        waits("tests/suite/check.rs", source),
        [
            "check assert start.elapsed()<LIMIT",
            "check assert took.as_millis()",
            "check assert Instant::now().duration_since(start)>=LIMIT",
        ]
    );
}

#[test]
fn a_paused_clock_controls_tasks_but_a_thread_still_waits_in_real_time() {
    let source = r#"
        #[tokio::test(start_paused = true)] async fn check() {
            tokio::time::advance(interval).await;
            waiting::task::for_what_mustnt_happen(interval).await;
            timeout(Duration::from_secs(1), task).await;
            assert_eq!(start.elapsed(), interval);
            use std::time::{Duration, Instant};
            let real = Instant::now();
            let watchdog = std::time::Instant::now() + Duration::from_secs(1);
            assert!(real.elapsed() < interval);
            waiting::thread::for_what_mustnt_happen(interval);
            rx.recv_timeout(Duration::from_secs(2));
            let measured = start.elapsed();
            tokio::time::resume();
            assert_eq!(measured, interval);
            timeout(Duration::from_secs(3), task).await;
        }
        #[gpui::test] fn window() {
            cx.advance_clock(interval);
            clock.advance(interval);
            assert_eq!(clock.now(), expected);
            ui.wait("the prompt", visible);
            waiting::thread::wait("the file", exists);
            rx.recv_timeout(waiting::LIMIT).expect("the reply");
        }
    "#;
    assert_eq!(
        waits("src/check.rs", source),
        [
            "check Instant::now()+ Duration::from_secs(1)",
            "check assert real.elapsed()<interval",
            "check thread::for_what_mustnt_happen interval",
            "check recv_timeout Duration::from_secs(2)",
            "check timeout Duration::from_secs(3)",
        ]
    );
}
