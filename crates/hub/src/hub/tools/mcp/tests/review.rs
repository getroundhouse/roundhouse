use protocol::checksum::Sha256;
use ring::digest::{SHA256, digest};
use serde_json::{Value, json};

use super::*;

const URI: &str = "skill://roundhouse-review/SKILL.md";

async fn current(server: &Server, method: &str, params: &Value) -> Value {
    let name = (method == "resources/read").then_some(URI);
    let answer = server.forward(method, headers(method, name), &request(method, params)).await;
    let result = &answer["result"];
    assert_eq!(result["resultType"], "complete", "{answer}");
    assert_eq!(result["ttlMs"], 0);
    assert_eq!(result["cacheScope"], "public");
    result.clone()
}

#[tokio::test]
async fn the_listed_review_skill_describes_the_exact_file_both_versions_serve() {
    let server = Server::new();
    let params = json!({"uri": URI});
    let listed = current(&server, "skills/list", &json!({})).await;
    let got = current(&server, "skills/get", &params).await;
    let resources = current(&server, "resources/list", &json!({})).await;
    let read = current(&server, "resources/read", &params).await;

    let skill = &got["skill"];
    assert_eq!(listed["skills"], json!([skill]));
    assert_eq!(skill["uri"], URI);
    let text = read["contents"][0]["text"].as_str().unwrap();
    let bytes: [u8; 32] = digest(&SHA256, text.as_bytes()).as_ref().try_into().unwrap();
    let hash = format!("sha256:{}", Sha256::from(bytes));
    assert_eq!(skill["resources"], json!([{"uri": URI, "size": text.len(), "digest": hash}]));
    let name = skill["frontmatter"]["name"].as_str().unwrap();
    let description = skill["frontmatter"]["description"].as_str().unwrap();
    assert_eq!(URI, format!("skill://{name}/SKILL.md"));
    assert!(text.starts_with(&format!("---\nname: {name}\ndescription: {description}\n---\n")));
    assert_eq!(read["contents"], json!([{"uri": URI, "mimeType": "text/markdown", "text": text}]));
    assert_eq!(
        resources["resources"],
        json!([{"uri": URI, "name": name, "description": description, "mimeType":"text/markdown", "size": text.len()}])
    );
    for instruction in [instructions::CURRENT, instructions::LEGACY] {
        assert!(instruction.contains(URI));
    }
    for (method, args, field, result) in [
        ("resources/list", json!({}), "resources", resources),
        ("resources/read", params, "contents", read),
        (
            "resources/templates/list",
            json!({}),
            "resourceTemplates",
            current(&server, "resources/templates/list", &json!({})).await,
        ),
    ] {
        let before = answered(&server, &said(), &body(method, &args)).await;
        assert_eq!(before.outcome.unwrap(), json!({(field):result[field]}));
    }
}

#[tokio::test]
async fn only_the_review_skill_can_be_read_and_only_the_newer_protocol_offers_skill_discovery() {
    let server = Server::new();
    for method in ["skills/list", "skills/get"] {
        let answer = answered(&server, &said(), &body(method, &json!({"uri":URI}))).await;
        assert_eq!(code(&answer), Code::MethodNotFound);
    }
    let other = "skill://roundhouse-review/../private";
    let params = json!({"uri":other});
    for method in ["skills/get", "resources/read"] {
        let answer = answered(&server, &headers(method, Some(other)), &request(method, &params)).await;
        assert_eq!(code(&answer), Code::InvalidParams);
    }
    let method = "resources/read";
    let legacy = answered(&server, &said(), &body(method, &params)).await;
    assert_eq!(code(&legacy), Code::InvalidParams);
    let mismatch = answered(&server, &headers(method, Some(other)), &request(method, &json!({"uri":URI}))).await;
    assert_eq!(code(&mismatch), Code::HeaderMismatch);
}
