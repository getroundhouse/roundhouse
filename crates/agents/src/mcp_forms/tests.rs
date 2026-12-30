use protocol::capability::asking::{FieldKind, ServerAnswer, ServerRequest, ServerWants};
use serde_json::{Value, json};

fn form(params: &Value) -> Result<ServerRequest, &'static str> {
    super::Elicitation {
        mode: params.get("mode"),
        server: Some("work_mail"),
        message: params["message"].as_str(),
        schema: &params["schema"],
        raw_bytes: serde_json::to_vec(params).unwrap().len(),
    }
    .parse()
}

fn accepted(values: Value) -> ServerAnswer {
    ServerAnswer::Accept { values: serde_json::from_value(values).unwrap() }
}

#[test]
fn only_the_servers_choice_values_are_valid_answers() {
    let request = form(&json!({
        "mode":"form", "message":"**Send** the draft?",
        "schema":{"type":"object","required":["delivery"],"properties":{
            "delivery":{"type":"string","title":"Send?", "enum":["save","send"],
                "enumNames":["Save draft","Send now"]}
        }}
    }))
    .unwrap();
    let round_trip = serde_json::from_value::<ServerRequest>(serde_json::to_value(&request).unwrap()).unwrap();
    assert_eq!(round_trip, request);
    let ServerWants::Form { fields } = &request.wants else { panic!() };
    let FieldKind::Choice { options, .. } = &fields[0].kind else { panic!() };
    assert_eq!(options[1].label, "Send now");
    assert!(request.takes(&accepted(json!({"delivery":"save"}))));
    for choice in ["other", "Send now"] {
        assert!(!request.takes(&accepted(json!({"delivery":choice}))));
    }
    assert!(!request.takes(&accepted(json!({"delivery":"send", "more":true}))));
    assert!(!request.takes(&accepted(json!({}))));
    assert!(request.takes(&ServerAnswer::Cancel));
    assert!(request.takes(&ServerAnswer::Decline));
    assert!(!request.takes(&ServerAnswer::Unknown));
}

#[test]
fn ordered_fields_keep_typed_defaults_and_distinguish_missing_from_false() {
    let request = form(&json!({"message":"Export", "schema":{
        "type":"object","required":["send","format","sections"],"properties":{
            "send":{"type":"boolean","default":false},
            "format":{"type":"string","oneOf":[{"const":"pdf","title":"Print"}]},
            "sections":{"type":"array","items":{"anyOf":[{"const":"a","title":"Attendance"},
                {"const":"b","title":"Budget"},{"const":"c","title":"Costs"}]},"minItems":1,"maxItems":2,"default":["b"]},
            "notes":{"type":"string","minLength":1,"maxLength":2}
        }
    }}))
    .unwrap();
    let ServerWants::Form { fields } = &request.wants else { panic!() };
    assert!(matches!(fields[0].kind, FieldKind::YesOrNo { default: Some(false) }));
    for (field, label) in fields[1..3].iter().zip(["Print", "Attendance"]) {
        let FieldKind::Choice { options, .. } = &field.kind else { panic!() };
        assert_eq!(options[0].label, label);
    }
    assert!(fields[3].check(None).is_ok());
    assert!(fields[3].check(Some(&json!("éé"))).is_ok());
    assert!(fields[3].check(Some(&json!("abc"))).is_err());
    let mut data = json!({"send":false,"format":"pdf","sections":["a"]});
    assert!(request.takes(&accepted(data.clone())));
    assert!(!request.takes(&accepted(json!({"format":"pdf","sections":["a"]}))));
    data["sections"] = json!(["a", "b"]);
    assert!(request.takes(&accepted(data.clone())));
    for items in [json!([]), json!(["a", "b", "c"]), json!(["a", "a"]), json!(["Attendance"]), json!("a")] {
        data["sections"] = items;
        assert!(!request.takes(&accepted(data.clone())));
    }
}

#[test]
fn blank_required_text_defaults_can_be_edited_but_not_submitted() {
    for blank in ["", "  "] {
        let request = form(&json!({"message":"Contact", "schema":{
            "type":"object","required":["email"],"properties":{
                "email":{"type":"string","format":"email","default":blank}
            }
        }}))
        .unwrap();
        assert!(!request.takes(&accepted(json!({"email":blank}))));
        assert!(request.takes(&accepted(json!({"email":"maya@example.com"}))));
    }
}

#[test]
fn the_encoded_form_counts_both_the_label_and_the_value_of_an_unnamed_choice() {
    let choice = "a".repeat(256 * 1024);
    let result = form(&json!({"message":"Choose", "schema":{
        "type":"object","properties":{"item":{"type":"string","enum":[choice]}}
    }}));
    assert!(result.is_err());
}

#[test]
fn the_answer_limit_counts_json_escapes_across_all_fields() {
    let request = form(&json!({"message":"Send", "schema":{
        "type":"object","properties":{"first":{"type":"string"},"second":{"type":"string"}}
    }}))
    .unwrap();
    let draft = "\"".repeat(128 * 1024);
    assert!(request.takes(&accepted(json!({"first":draft}))));
    assert!(!request.takes(&accepted(json!({"first":draft,"second":draft}))));
}

#[test]
fn field_corrections_and_the_hub_check_the_same_limits() {
    let request = form(&json!({"message":"Book", "schema":{
        "type":"object","properties":{
            "seats":{"type":"integer","minimum":1,"maximum":8},
            "cost":{"type":"number","minimum":0.5},
            "day":{"type":"string","format":"date"},
            "start":{"type":"string","format":"date-time"},
            "email":{"type":"string","format":"email"},
            "link":{"type":"string","format":"uri"}
        }
    }}))
    .unwrap();
    let ServerWants::Form { fields } = &request.wants else { panic!() };
    let examples = [
        ("8", "1.5"),
        ("0.5", "-1"),
        ("2028-02-29", "2027-02-29"),
        ("2027-01-15T14:00:00-08:00", "2027-01-15T14:00:00"),
        ("person@example.com", "person@"),
        ("https://example.com", "/relative"),
    ];
    for (field, (valid, invalid)) in fields.iter().zip(examples) {
        let value = |s: &str| {
            if matches!(field.kind, FieldKind::Number { .. }) { serde_json::from_str(s).unwrap() } else { json!(s) }
        };
        assert!(request.takes(&accepted(json!({&field.key: value(valid)}))));
        assert!(field.check(Some(&value(invalid))).is_err());
    }
    for value in [json!(0), json!(9), json!(1.5), json!("1")] {
        assert!(!request.takes(&accepted(json!({"seats":value}))));
    }
}

#[test]
fn unsupported_schemas_cannot_turn_into_empty_confirmations() {
    assert!(form(&json!({"mode":"url","message":"Visit","url":"https://example.com"})).is_err());
    for field in [
        json!({"type":"object"}),
        json!({"type":"array","items":{"type":"string"}}),
        json!({"type":"string","format":"password"}),
        json!({"type":"boolean","writeOnly":true}),
        json!({"type":"string","enum":["one","two"],"enumNames":["one"]}),
        json!({"type":"integer","default":"4"}),
    ] {
        assert!(
            form(&json!({"message":"Fill in", "schema":{
                "type":"object","properties":{"value":field}
            }}))
            .is_err()
        );
    }
    let empty = form(&json!({"message":"Continue?", "schema":{"type":"object","properties":{}}})).unwrap();
    assert!(empty.takes(&accepted(json!({}))));
}
