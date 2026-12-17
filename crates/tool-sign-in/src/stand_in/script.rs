use serde_json::Value;
use waiting::Gate;

#[derive(Clone, Debug)]
pub struct Script {
    pub asks: Asks,
    /// The MCP method its server refuses with a 400 before it asks for a sign-in, as one on other versions of MCP may.
    pub refuses_method: Option<&'static str>,
    pub server_metadata_at: ServerMetadataAt,
    pub challenge_scope: Option<&'static str>,
    /// What its server refuses calls for the lack of, with a 403 that says so.
    pub wants: Vec<Wants>,
    pub server_scopes: Option<Vec<&'static str>>,
    pub query: Query,
    pub resource: Says,
    /// The path its authorization server's name ends in, such as `/tenant`, or nothing.
    pub issuer_path: &'static str,
    pub metadata_at: MetadataAt,
    pub issuer: Says,
    pub client_documents: bool,
    pub registers: Registers,
    pub client_auth_methods: Option<Vec<&'static str>>,
    pub s256: bool,
    pub authorization_scopes: Option<Vec<&'static str>>,
    pub iss: Iss,
    pub person: Person,
    /// What its authorization server allows, whatever it's asked for. `None` where that's what it's asked for.
    pub allows: Option<&'static str>,
    pub says_allowed: SaysAllowed,
    /// How many seconds each access token is said to last.
    pub lasts: Option<u64>,
    /// Whether each renewal gives a new refresh token, with the last refused from then on.
    pub rotates: bool,
    pub refreshing: Refreshing,
    /// Some token endpoints return errors in a 200 response.
    pub token_answer: Option<Value>,
    pub server_after: Option<Gate>,
    pub metadata_after: Option<Gate>,
    /// Holds back each answer for tokens and for registering only after the authorization server has acted on it, so a
    /// replaced refresh token is already refused.
    pub answers_after: Option<Gate>,
}

impl Default for Script {
    fn default() -> Self {
        Self {
            asks: Asks::SignIn,
            refuses_method: None,
            server_metadata_at: ServerMetadataAt::Said,
            challenge_scope: Some("read write"),
            wants: vec![],
            server_scopes: None,
            query: Query::None,
            resource: Says::Itself,
            issuer_path: "",
            metadata_at: MetadataAt::Oauth,
            issuer: Says::Itself,
            client_documents: true,
            registers: Registers::Nobody,
            client_auth_methods: None,
            s256: true,
            authorization_scopes: None,
            iss: Iss::Said,
            person: Person::Approves,
            allows: None,
            says_allowed: SaysAllowed::Nothing,
            lasts: Some(3600),
            rotates: true,
            refreshing: Refreshing::Works,
            token_answer: None,
            server_after: None,
            metadata_after: None,
            answers_after: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wants {
    pub tool: &'static str,
    pub scope: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asks {
    SignIn,
    Nothing,
    /// It answers this status to anyone. A 307 sends a request to `/moved`.
    Answers(u16),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerMetadataAt {
    /// Where its 401 says, which is none of the well-known places.
    Said,
    ItsPath,
    /// The well-known place for its host, holding metadata of the host rather than the server.
    ItsHost,
    /// Where `ItsHost` is, with its 401 naming the place.
    SaidAtItsHost,
    Nowhere,
    /// Nowhere, with this status at the well-known places.
    Answers(u16),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MetadataAt {
    Oauth,
    OpenId,
    /// Where OIDC's own spec has it, for a name that ends in a path.
    OpenIdAppended,
    Nowhere,
    /// Nowhere, with this status at each.
    Answers(u16),
    NeverAnswers,
}

/// The query a server's address has, such as `tools=a`, and whether its metadata repeats it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Query {
    None,
    Repeated(&'static str),
    LeftOut(&'static str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Says {
    Itself,
    ItsHost,
    Another,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Registers {
    /// It has nowhere to ask.
    Nobody,
    /// Registers anyone at `/register`, with an ID, a secret and a token to change the registration with.
    Anyone,
    Says(u16, Value),
    /// It names this address as the place to ask, though it doesn't listen there.
    At(String),
}

/// Who its authorization server says it is as it sends the person back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Iss {
    /// Itself, as its metadata says it will.
    Said,
    SaidUnannounced,
    /// Nothing, as its metadata says.
    Unsaid,
    /// Nothing, though its metadata says it will.
    Missing,
    Another,
    AnotherUnannounced,
}

impl Iss {
    pub(super) fn is_announced(self) -> bool {
        matches!(self, Iss::Said | Iss::Missing | Iss::Another)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Person {
    Approves,
    Refuses,
}

/// What its authorization server says it allows as it gives tokens.
#[derive(Clone, Debug, PartialEq)]
pub enum SaysAllowed {
    Nothing,
    WhatItAllows,
    Else(Value),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refreshing {
    Works,
    Refused(&'static str),
    /// Answers this status, with no more. A 307 sends a request to `/moved`.
    Answers(u16),
}
