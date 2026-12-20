//! Fetch the pinned packages before CI starts timing the individual contract tests.

use std::error::Error;

use agents_managed::AgentClis;
use protocol::model::AgentKind;

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let clis = AgentClis::for_tests();
    let [claude, codex, antigravity] = AgentKind::ALL.map(|agent| clis.prepare(agent));
    tokio::try_join!(claude, codex, antigravity)?;
    Ok(())
}
