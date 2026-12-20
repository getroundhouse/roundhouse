use crate::collections::Connection;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ProviderSet {
    SameHost,
    Mixed,
    LongNames,
}

type Field = (&'static str, &'static str);

fn connection(name: &str, kind: &str, fields: &[Field]) -> Connection {
    Connection {
        id: name.into(),
        name: name.into(),
        kind: (!kind.is_empty()).then(|| kind.to_owned()),
        fields: fields.iter().map(|&(k, v)| (k.to_owned(), v.to_owned())).collect(),
        status: "Connected",
    }
}

impl ProviderSet {
    pub(super) fn entries(self) -> Vec<Connection> {
        let local = connection("Local", "", &[]);
        let named = connection("Linux sandbox", "Microsandbox", &[("Host", "Build Studio")]);
        let default = connection("Microsandbox", "Microsandbox", &[("Host", "Build Studio")]);
        match self {
            Self::SameHost => vec![
                local,
                named,
                Connection {
                    id: "provider-4b27".into(),
                    ..connection("Microsandbox", "Microsandbox", &[("Host", "Build Studio")])
                },
                Connection {
                    id: "provider-9a03".into(),
                    ..connection("Microsandbox", "Microsandbox", &[("Host", "Build Studio")])
                },
            ],
            Self::Mixed => vec![
                local,
                connection("AWS", "AWS", &[("Account", "Engineering"), ("Region", "us-east-1")]),
                connection("AWS", "AWS", &[("Account", "Engineering"), ("Region", "us-west-2")]),
                connection("Development", "AWS", &[("Account", "Platform"), ("Region", "us-west-2")]),
                connection("Development", "OpenStack", &[("Account", "Platform"), ("Region", "us-west-2")]),
                named,
                default,
            ],
            Self::LongNames => vec![
                local,
                connection("CI", "AWS", &[("Account", "Platform"), ("Region", "us-east-1")]),
                connection("CI", "AWS", &[("Account", "Platform"), ("Region", "us-west-2")]),
                connection("CI", "AWS", &[("Account", "Tools"), ("Region", "us-west-2")]),
                connection("Integration runners east", "Microsandbox", &[("Host", "integration-builder-01")]),
                connection("Integration runners west", "Microsandbox", &[("Host", "integration-builder-02")]),
            ],
        }
    }
}
