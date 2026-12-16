#![cfg(test)]

use std::path::PathBuf;

use agents::conformance::scenario::Scenario;
use agents_managed::AgentClis;
use protocol::model::AgentKind;

async fn check(agent: AgentKind, scenario: &'static Scenario) {
    let home = PathBuf::from(std::env::var_os("HOME").expect("need HOME to exclude it from the sandbox"));
    let clis = AgentClis::for_tests();
    let cli = clis.prepare(agent).await.unwrap();
    let trial = agents::conformance::scripted(agent, scenario, |env| cli.options(Some(&home), env)).await;
    trial.report.assert_passed();
}

macro_rules! cases {
    ($($name:ident => $scenario:ident,)*) => {
        $(
            #[tokio::test]
            async fn $name() {
                super::check(AGENT, &agents::conformance::scenarios::$scenario).await;
            }
        )*
    };
}

macro_rules! agent {
    ($name:ident, $kind:ident) => {
        mod $name {
            const AGENT: super::AgentKind = super::AgentKind::$kind;
            agents::agent_contract_scenarios!(cases);
        }
    };
}

agent!(claude, Claude);
agent!(codex, Codex);
agent!(antigravity, Antigravity);
