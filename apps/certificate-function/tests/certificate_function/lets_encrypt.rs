use certificate_function::{Authority as _, AuthorityError, CertificateId, OrderUrl, Progress};
use public_address::CertificateRequest;
use serde_json::{Value, json};

use crate::acme::AcmeServer;

fn hostnames() -> [String; 2] {
    ["hub.hubs.example", "*.hub.hubs.example"].map(str::to_owned)
}

fn order() -> OrderUrl {
    OrderUrl("https://acme.example/order".to_owned())
}

fn request() -> CertificateRequest {
    CertificateRequest(b"request".to_vec())
}

#[tokio::test]
async fn an_order_goes_from_its_record_to_its_certificate() {
    let server = AcmeServer::new();
    let lets_encrypt = server.as_lets_encrypt();

    assert_eq!(lets_encrypt.order(&hostnames(), None).await.unwrap(), order());
    assert_eq!(
        server.state().ordered[0]["identifiers"],
        json!(hostnames().map(|name| json!({"type": "dns", "value": name})))
    );

    let Progress::NeedsRecord(proofs) = lets_encrypt.progress(&order()).await.unwrap() else {
        panic!("it needs a record first")
    };
    let [own, wildcard] = &proofs[..] else { panic!("each hostname has a proof: {proofs:?}") };
    assert_eq!((own.len(), wildcard.len()), (43, 43), "a SHA-256 hash in base64");
    assert_ne!(own, wildcard);
    lets_encrypt.record_is_there(&order()).await.unwrap();

    assert_eq!(lets_encrypt.progress(&order()).await.unwrap(), Progress::Ready);
    lets_encrypt.finish(&order(), &request()).await.unwrap();
    assert_eq!(server.state().finished_with, Some(json!("cmVxdWVzdA")), "the request in base64");

    assert_eq!(lets_encrypt.progress(&order()).await.unwrap(), Progress::Issued);
    let issued = lets_encrypt.certificate(&order()).await.unwrap();
    assert!(issued.chain.starts_with("-----BEGIN CERTIFICATE-----"));
    let serial = issued.id.0.split_once('.').unwrap().1;
    assert_eq!(serial, "AQID", "010203 in base64");
}

#[tokio::test]
async fn a_hostname_lets_encrypt_remembers_proving_needs_no_record() {
    let server = AcmeServer::new();
    let lets_encrypt = server.as_lets_encrypt();
    server.state().unproved = vec![1];

    let progress = lets_encrypt.progress(&order()).await.unwrap();
    assert!(matches!(&progress, Progress::NeedsRecord(proofs) if proofs.len() == 1), "{progress:?}");
    lets_encrypt.record_is_there(&order()).await.unwrap();

    assert_eq!(lets_encrypt.progress(&order()).await.unwrap(), Progress::Ready);
}

#[tokio::test]
async fn an_order_over_or_forgotten_has_failed() {
    let server = AcmeServer::new();
    let lets_encrypt = server.as_lets_encrypt();
    server.state().order_status = "invalid";
    assert!(matches!(lets_encrypt.progress(&order()).await, Ok(Progress::Failed(_))));

    server.state().refuses.insert("/order", (404, "malformed"));
    assert!(matches!(lets_encrypt.progress(&order()).await, Ok(Progress::Failed(_))));

    server.state().refuses.insert("/order", (500, "serverInternal"));
    assert!(matches!(lets_encrypt.progress(&order()).await, Err(AuthorityError::Failed(_))));
}

#[tokio::test]
async fn a_replacement_is_ordered_as_new_if_its_refused() {
    let server = AcmeServer::new();
    let lets_encrypt = server.as_lets_encrypt();
    let last = CertificateId("YXV0aG9yaXR5.AQID".to_owned());

    lets_encrypt.order(&hostnames(), Some(&last)).await.unwrap();
    server.state().replaced_already = true;
    lets_encrypt.order(&hostnames(), Some(&last)).await.unwrap();

    let ordered = server.state().ordered.iter().map(|order| order["replaces"].clone()).collect::<Vec<_>>();
    assert_eq!(ordered, [json!(last.0), Value::Null]);
}

#[tokio::test]
async fn a_limit_and_a_bad_certificate_request_are_told_from_other_failures() {
    let server = AcmeServer::new();
    let lets_encrypt = server.as_lets_encrypt();

    server.state().refuses.insert("/new-order", (429, "rateLimited"));
    assert!(matches!(lets_encrypt.order(&hostnames(), None).await, Err(AuthorityError::Limited(_))));
    server.state().refuses.insert("/new-order", (500, "serverInternal"));
    assert!(matches!(lets_encrypt.order(&hostnames(), None).await, Err(AuthorityError::Failed(_))));

    for (status, kind) in [(400, "badCSR"), (403, "unauthorized")] {
        server.state().refuses.insert("/finalize", (status, kind));
        assert!(
            matches!(lets_encrypt.finish(&order(), &request()).await, Err(AuthorityError::BadRequest(_))),
            "{kind}"
        );
    }
    server.state().refuses.insert("/finalize", (403, "orderNotReady"));
    assert!(matches!(lets_encrypt.finish(&order(), &request()).await, Err(AuthorityError::Failed(_))));
}
