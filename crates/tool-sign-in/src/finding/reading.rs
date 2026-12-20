use serde::de::DeserializeOwned;
use tool_server_http::Challenge;
use url::Url;

use super::metadata::{AuthorizationServerMetadata, ServerMetadata};
use super::well_known::{of_authorization_server, of_server, root_of};
use crate::Failure;
use crate::fetch::{Caller, json};

pub(super) enum Read<T> {
    Right(T),
    /// It says it's of this, rather than of what was asked after.
    OfAnother(String),
    Nothing,
    Unread(Failure),
}

pub(super) async fn server_metadata(
    calls: &Caller<'_>,
    server: &Url,
    challenge: &Challenge,
) -> Result<Read<ServerMetadata>, Failure> {
    let root = root_of(server);
    let said = challenge.resource_metadata.as_ref().map(|said| calls.address(said)).transpose()?;
    // Metadata at the host's well-known place may describe only the host, by RFC 9728, section 3.3, and is taken the
    // same way when a 401 points there, as some servers' do.
    let roots = of_server(&root);
    let places = said.map_or_else(|| of_server(server), |said| vec![said]);
    let is_right = |place: &Url, metadata: &ServerMetadata| {
        metadata.is_of(server) || (roots.contains(place) && metadata.is_of(&root))
    };
    Ok(first_right(calls, places, is_right, |metadata| metadata.resource).await)
}

pub(super) async fn authorization_server_metadata(
    calls: &Caller<'_>,
    issuer: &str,
) -> Result<Read<AuthorizationServerMetadata>, Failure> {
    let places = of_authorization_server(&calls.address(issuer)?);
    let is_right = |_: &Url, metadata: &AuthorizationServerMetadata| metadata.issuer == issuer;
    Ok(first_right(calls, places, is_right, |metadata| metadata.issuer).await)
}

/// Where none is right, whose the first is, by `of`, or else why the first unread one wasn't, since it may have been
/// right.
async fn first_right<T: DeserializeOwned>(
    calls: &Caller<'_>,
    places: Vec<Url>,
    is_right: impl Fn(&Url, &T) -> bool,
    of: impl Fn(T) -> String,
) -> Read<T> {
    let (mut another, mut unread) = (None, None);
    for place in places {
        let answer = match calls.get(&place).await {
            Ok(answer) if answer.refused() => continue,
            Ok(answer) if answer.succeeded() => Ok(answer),
            Ok(answer) => Err(answer.failure()),
            Err(failure) => Err(failure),
        };
        match answer.map(|answer| json(&answer)) {
            Ok(Some(metadata)) if is_right(&place, &metadata) => return Read::Right(metadata),
            Ok(Some(metadata)) => {
                another.get_or_insert(of(metadata));
            }
            // A site may answer every path, with a page where there's no metadata.
            Ok(None) => {}
            Err(failure) => {
                unread.get_or_insert(failure);
            }
        }
    }
    match (another, unread) {
        (Some(another), _) => Read::OfAnother(another),
        (None, Some(failure)) => Read::Unread(failure),
        (None, None) => Read::Nothing,
    }
}
