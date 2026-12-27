use std::collections::HashMap;
use std::pin::Pin;
use std::sync::Arc;

use certificate_function::LetsEncrypt;
use data_encoding::BASE64URL_NOPAD;
use http_body_util::{BodyExt as _, Full};
use hyper::body::Bytes;
use instant_acme::{Account, BodyWrapper, BytesResponse, Error, HttpClient, Key};
use lambda_http::http::{Request, Response};
use parking_lot::Mutex;
use rcgen::{CertificateParams, Issuer, KeyPair, SerialNumber};
use serde_json::{Value, json};

/// An ACME server with one order, which every new order gets.
#[derive(Clone)]
pub(crate) struct AcmeServer(Arc<Mutex<State>>);

pub(crate) struct State {
    pub(crate) order_status: &'static str,
    /// What each new order asked for.
    pub(crate) ordered: Vec<Value>,
    /// The certificate request that finished the order.
    pub(crate) finished_with: Option<Value>,
    /// The status and kind of error a path answers with instead.
    pub(crate) refuses: HashMap<&'static str, (u16, &'static str)>,
    /// Whether it refuses to replace a certificate, as when that one has been replaced.
    pub(crate) replaced_already: bool,
}

impl AcmeServer {
    pub(crate) fn new() -> Self {
        Self(Arc::new(Mutex::new(State {
            order_status: "pending",
            ordered: Vec::new(),
            finished_with: None,
            refuses: HashMap::new(),
            replaced_already: false,
        })))
    }

    pub(crate) fn state(&self) -> parking_lot::MutexGuard<'_, State> {
        self.0.lock()
    }

    pub(crate) fn as_lets_encrypt(&self) -> LetsEncrypt {
        let (_, key) = Key::generate_pkcs8().unwrap();
        let credentials = json!({
            "id": "https://acme.example/account",
            "key_pkcs8": BASE64URL_NOPAD.encode(key.secret_pkcs8_der()),
            "directory": "https://acme.example/directory",
        });
        let server = self.clone();
        LetsEncrypt::new(credentials.to_string(), move || Ok(Account::builder_with_http(Box::new(server.clone()))))
    }
}

impl State {
    /// The status and body a path answers with.
    fn answer(&mut self, path: &str, payload: Value) -> (u16, String) {
        let replaces = self.replaced_already && payload["replaces"].is_string();
        let refused = replaces.then_some((409, "alreadyReplaced")).or_else(|| self.refuses.get(path).copied());
        if let Some((status, kind)) = refused {
            let problem = json!({"type": format!("urn:ietf:params:acme:error:{kind}"), "status": status});
            return (status, problem.to_string());
        }
        let body = match path {
            "/directory" => json!({
                "newNonce": "https://acme.example/nonce",
                "newAccount": "https://acme.example/new-account",
                "newOrder": "https://acme.example/new-order",
                "renewalInfo": "https://acme.example/renewal-info",
            }),
            "/new-order" => {
                let mut order = self.order();
                order["replaces"] = payload["replaces"].clone();
                self.ordered.push(payload);
                return (201, order.to_string());
            }
            "/name" => json!({
                "identifier": {"type": "dns", "value": "hub.hubs.example"},
                "wildcard": true,
                "status": "pending",
                "challenges": [self.challenge()],
            }),
            "/challenge" => {
                self.order_status = "ready";
                self.challenge()
            }
            "/finalize" => {
                self.order_status = "valid";
                self.finished_with = Some(payload["csr"].clone());
                self.order()
            }
            "/certificate" => return (200, certificate()),
            _ => self.order(),
        };
        (200, body.to_string())
    }

    fn order(&self) -> Value {
        json!({
            "status": self.order_status,
            "authorizations": ["https://acme.example/name"],
            "finalize": "https://acme.example/finalize",
            "certificate": "https://acme.example/certificate",
        })
    }

    fn challenge(&self) -> Value {
        json!({
            "type": "dns-01",
            "url": "https://acme.example/challenge",
            "token": "token",
            "status": self.order_status.replace("ready", "valid"),
        })
    }
}

/// A chain whose certificate has 010203 as its serial number.
fn certificate() -> String {
    let key = KeyPair::generate().unwrap();
    let mut params = CertificateParams::new(["*.hub.hubs.example".to_owned()]).unwrap();
    params.serial_number = Some(SerialNumber::from_slice(&[1, 2, 3]));
    params.use_authority_key_identifier_extension = true;
    let issuer = Issuer::new(CertificateParams::default(), KeyPair::generate().unwrap());
    params.signed_by(&key, &issuer).unwrap().pem()
}

impl HttpClient for AcmeServer {
    fn request(
        &self,
        request: Request<BodyWrapper<Bytes>>,
    ) -> Pin<Box<dyn Future<Output = Result<BytesResponse, Error>> + Send>> {
        let server = self.clone();
        Box::pin(async move {
            let path = request.uri().path().to_owned();
            let body = request.into_body().collect().await.unwrap().to_bytes();
            // The rest of what's sent is the account's signature.
            let payload = serde_json::from_slice::<Value>(&body).ok().and_then(|signed| {
                serde_json::from_slice(&BASE64URL_NOPAD.decode(signed["payload"].as_str()?.as_bytes()).ok()?).ok()
            });
            let (status, body) = server.state().answer(&path, payload.unwrap_or_default());
            let response = Response::builder()
                .status(status)
                .header("Replay-Nonce", "nonce")
                .header("Location", "https://acme.example/order")
                .body(Full::new(Bytes::from(body)))?;
            Ok(BytesResponse::from(response))
        })
    }
}
