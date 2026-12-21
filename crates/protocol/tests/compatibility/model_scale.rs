use protocol::capability::settings::Effort;
use protocol::client::sessions::SessionSelect;
use protocol::model::{AgentKind, ModelName, NewWorkspaceDraft, NewWorkspaceDraftToKeep, Rev};
use protocol::model_scale::{ModelChoice, ModelPreferences, ScaleLevel, ScaleLevelId};
use protocol::prompt::SelectionOrigin;

use crate::keeps_its_form;

#[test]
fn the_starting_level_and_the_origin_keep_the_stable_id() {
    let id = ScaleLevelId(42);
    let choice = ModelChoice { agent: AgentKind::Codex, model: ModelName::named("orchard"), effort: Effort::High };
    let prefs = ModelPreferences {
        rev: Rev::new(3),
        levels: vec![ScaleLevel { id, choices: vec![choice] }],
        custom: true,
        start_level_id: id,
        speeds: Vec::new(),
    };
    keeps_its_form(
        &prefs,
        concat!(
            r#"{"rev":3,"levels":[{"id":42,"choices":[{"agent":"codex","model":"orchard","effort":"high"}]}],"#,
            r#""custom":true,"start":42,"speeds":[]}"#,
        ),
    );
    keeps_its_form(&SelectionOrigin::Level(id), r#""level-42""#);
}

#[test]
fn the_composer_and_both_forms_of_a_workspace_draft_send_the_id_as_level() {
    let level_id = Some(ScaleLevelId(42));
    let pick = SessionSelect {
        id: "s".into(),
        agent: AgentKind::Codex,
        model: Some(ModelName::named("orchard")),
        effort: Some(Effort::High),
        level_id,
        speed: None,
    };
    keeps_its_form(&pick, r#"{"id":"s","agent":"codex","model":"orchard","effort":"high","level":42}"#);
    keeps_its_form(&NewWorkspaceDraftToKeep { level_id, ..Default::default() }, r#"{"text":"","level":42}"#);
    keeps_its_form(
        &NewWorkspaceDraft { level_id, rev: Rev::new(3), ..Default::default() },
        r#"{"text":"","level":42,"rev":3}"#,
    );
}
