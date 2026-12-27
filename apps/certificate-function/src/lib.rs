//! Gives a hub its public address: the DNS records that lead to it, and the certificate it serves there. It runs as an
//! AWS Lambda that hubs call, and only ever changes what the hub that signed the request asked for.

#![warn(clippy::wildcard_enum_match_arm)]

mod authority;
mod certificates;
mod dns;
mod dynamo;
mod function;
mod http;
mod lets_encrypt;
mod network;
mod route53;
mod run;
mod stopped;
mod table;

pub use authority::{Authority, AuthorityError, CertificateId, Issued, OrderUrl, Progress};
pub use certificates::{AFTER_A_FAILURE_MS, AFTER_AN_ORDER_MS};
pub use dns::{ChangeId, Dns, Record, Value};
pub use function::Function;
pub use http::respond;
pub use lets_encrypt::LetsEncrypt;
pub use network::{Day, NEW_HUBS_A_DAY, Network};
pub use run::{Settings, run};
pub use table::{Known, Order, RequestHash, Table};
