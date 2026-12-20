//! Run contract scenarios by hand on a local CLI or the one `--cli` names, optionally recording fixtures.
//!
//! ```sh
//! cargo run -p agents --example conformance -- [--agent KIND] [--paid] [--save] [--out DIR] [--cli PATH] [SCENARIO ...]
//! ```
//!
//! `docs/reference/agent-contract-tests.md` says what each option does.

#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a program for developers, which stops at what it can't do"
)]

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use agents::conformance::scenario::{Against, Scenario};
use agents::conformance::scenarios::ALL;
use agents::conformance::trial::Live;
use agents::conformance::{scripted, vendor};
use agents::{AgentOptions, BinaryLookup};
use protocol::model::{AgentKind, AgentLogin, LoginToken};

struct Args {
    agent: AgentKind,
    paid: bool,
    save: bool,
    out: Option<PathBuf>,
    cli: Option<PathBuf>,
    only: Vec<String>,
}

impl Default for Args {
    fn default() -> Self {
        Self { agent: AgentKind::Claude, paid: false, save: false, out: None, cli: None, only: Vec::new() }
    }
}

impl Args {
    fn parse() -> Args {
        let mut args = Args::default();
        let mut given = std::env::args().skip(1);
        while let Some(arg) = given.next() {
            match arg.as_str() {
                "--agent" => {
                    let name = given.next().expect("--agent takes claude, codex or antigravity");
                    args.agent = AgentKind::parse(&name).expect("--agent takes claude, codex or antigravity");
                }
                "--paid" => args.paid = true,
                "--save" => args.save = true,
                "--cli" => args.cli = Some(given.next().expect("--cli takes a path").into()),
                "--out" => args.out = Some(given.next().expect("--out takes a directory").into()),
                name => args.only.push(name.to_string()),
            }
        }
        args
    }

    fn scenarios(&self) -> impl Iterator<Item = &'static Scenario> {
        let unknown: Vec<_> = self.only.iter().filter(|name| !ALL.iter().any(|s| s.name == name.as_str())).collect();
        assert!(unknown.is_empty(), "no scenario is called {unknown:?}");
        ALL.iter()
            .copied()
            .filter(|scenario| self.only.is_empty() || self.only.iter().any(|name| name == scenario.name))
    }
}

#[tokio::main]
pub(super) async fn run() -> ExitCode {
    let args = Args::parse();
    let lookup = BinaryLookup {
        explicit: args.cli.clone(),
        path: std::env::var_os("PATH"),
        home: std::env::var_os("HOME").map(PathBuf::from),
    };
    let mut options = AgentOptions { binary: lookup, ..AgentOptions::default() };
    let passed = play(&args, Against::ScriptedModel, &options).await;
    if !args.paid {
        return exit(passed);
    }
    if args.agent == AgentKind::Claude {
        options.login = std::env::var("ROUNDHOUSE_CONFORMANCE_TOKEN")
            .ok()
            .map(|value| AgentLogin { token: LoginToken::new(value) });
    }
    let paid = play(&args, Against::RealModel, &options).await;
    exit(passed && paid)
}

fn exit(passed: bool) -> ExitCode {
    if passed { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

async fn play(args: &Args, against: Against, options: &AgentOptions) -> bool {
    let mut passed = true;
    for scenario in args.scenarios().filter(|scenario| scenario.against.contains(&against)) {
        let Live { report, fixture, requests } = match against {
            Against::ScriptedModel => {
                scripted(args.agent, scenario, |environment| AgentOptions { environment, ..options.clone() }).await
            }
            Against::RealModel => vendor(args.agent, scenario, options).await,
        };
        println!("{report}");
        passed &= report.passed();
        let Some(fixture) = fixture else { continue };
        let file = format!("{}.scripted.jsonl", scenario.name);
        let keep = |dir: &Path| {
            std::fs::create_dir_all(dir).unwrap();
            std::fs::write(dir.join(&file), &fixture).unwrap();
            println!("        saved {}", dir.join(&file).display());
        };
        if args.save && report.passed() {
            keep(&Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/fixtures/{}", args.agent.as_str())));
        }
        if let Some(out) = &args.out {
            keep(out);
            let asked = out.join(format!("{}.scripted.requests.json", scenario.name));
            std::fs::write(asked, serde_json::to_string_pretty(&requests).unwrap()).unwrap();
        }
    }
    passed
}
