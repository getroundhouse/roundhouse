#![cfg(test)]

use agents::conformance::scenario::Scenario;
use agents_managed::AgentClis;
use protocol::model::AgentKind;

async fn check(agent: AgentKind, scenario: &'static Scenario) {
    let clis = AgentClis::for_tests();
    let cli = clis.prepare(agent).await.unwrap();
    let trial = agents::conformance::scripted(agent, scenario, |env| cli.options(None, env)).await;
    trial.report.assert_passed();
    assert!(!trial.requests.is_empty(), "the harness never reached the scripted model");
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
