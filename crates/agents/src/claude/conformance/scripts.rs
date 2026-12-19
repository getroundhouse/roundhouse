use serde_json::json;

use super::messages::{Block, Reply, Script};
use crate::conformance::scenario::Scenario;
use crate::conformance::scenarios::{
    ASKED, CANCEL_COMMAND, ECHO, PLAIN_TURN, PLAN, PLAN_APPROVED, READY, RESUME, SLOW, THINKING, THOUGHT, WORD,
};

static SCRIPTS: &[(&Scenario, Script)] = &[
    (&PLAIN_TURN, |request| match request.tool_result() {
        Some(printed) => Reply::text(format!("It printed: {}", printed.trim())),
        None if request.offers("Bash") => {
            Reply::call("Bash", json!({"command": ECHO, "description": "Print a greeting"}))
        }
        None => Reply::text("There's no Bash tool."),
    }),
    (&CANCEL_COMMAND, |request| {
        if request.last_text().contains(READY) {
            Reply::text("ready")
        } else if request.tool_result().is_some() {
            Reply::text("Stopped.")
        } else {
            Reply::call("Bash", json!({"command": SLOW, "description": "Wait"}))
        }
    }),
    (&RESUME, |request| {
        // Ask once in each process. The driver declines the question and the turn continues.
        if request.tool_result().is_none() {
            Reply::call(
                "AskUserQuestion",
                json!({"questions": [{
                    "header": "Format", "question": "How should I format the word?", "multiSelect": false,
                    "options": [
                        {"label": "Plain", "description": "No decoration"},
                        {"label": "Bold", "description": "Use bold text"}
                    ]
                }]}),
            )
        } else if !request.says(ASKED) {
            Reply::text("noted")
        } else if request.says(WORD) {
            Reply::text(WORD)
        } else {
            Reply::text("I don't know.")
        }
    }),
    (&THINKING, |_| Reply(vec![Block::Thinking(THOUGHT.into()), Block::Text("Answer.".into())])),
    // The CLI reads the plan from the file plan mode names, and offers `ExitPlanMode` only once the model has loaded
    // it with `ToolSearch`, so the model does both first, as a real one does.
    (&PLAN_APPROVED, |request| {
        if request.called("ExitPlanMode") {
            Reply::text("approved")
        } else if request.offers("ExitPlanMode") {
            Reply::call("ExitPlanMode", json!({}))
        } else if request.called("Write") {
            Reply::call("ToolSearch", json!({"query": "select:ExitPlanMode", "max_results": 1}))
        } else if let Some(path) = plan_path(&request.last_text()) {
            Reply::call("Write", json!({"file_path": path, "content": PLAN}))
        } else {
            Reply::text("Plan mode named no plan file.")
        }
    }),
];

fn plan_path(text: &str) -> Option<&str> {
    let (_, rest) = text.split_once("create your plan at ")?;
    let (path, _) = rest.split_once(" using the Write tool")?;
    Some(path)
}

pub(super) fn script(scenario: &Scenario) -> Option<Script> {
    SCRIPTS.iter().find(|(scripted, _)| std::ptr::eq(*scripted, scenario)).map(|(_, script)| *script)
}

#[cfg(test)]
mod tests {
    use crate::conformance::scenario::Against;
    use crate::conformance::scenarios::ALL;

    #[test]
    fn a_plan_path_can_contain_spaces_and_backslashes() {
        let path = r"C:\Test User\.claude\plans\example.md";
        let text = format!("You should create your plan at {path} using the Write tool.");
        assert_eq!(super::plan_path(&text), Some(path));
    }

    #[test]
    fn every_scenario_on_the_scripted_model_has_a_script() {
        let missing: Vec<_> = ALL
            .iter()
            .filter(|scenario| scenario.against.contains(&Against::ScriptedModel) && super::script(scenario).is_none())
            .map(|scenario| scenario.name)
            .collect();

        assert!(missing.is_empty(), "{missing:?}");
    }
}
