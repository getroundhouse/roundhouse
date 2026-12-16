use protocol::capability::asking::Question;
use protocol::model::ChatQuestion;

pub(super) fn in_chat(questions: &[ChatQuestion]) -> Vec<String> {
    let mut lines: Vec<_> = questions.iter().flat_map(|q| question(&q.question, q.context.as_deref())).collect();
    lines.push("  Answer in the app.".to_string());
    lines
}

pub(super) fn question(question: &Question, context: Option<&str>) -> Vec<String> {
    let header = question.header.as_ref().map_or_default(|header| format!("{header}: "));
    let mut lines = vec![format!("QUESTION: {header}{}", question.text)];
    if let Some(context) = context {
        lines.extend(context.lines().map(|line| format!("  {line}")));
    }
    for (number, option) in (1..).zip(&question.options) {
        let means = option.description.as_ref().map_or_default(|description| format!(": {description}"));
        lines.push(format!("  {number}. {}{means}", option.label));
    }
    if question.several() {
        lines.push("  (any number of these)".to_string());
    }
    lines
}
