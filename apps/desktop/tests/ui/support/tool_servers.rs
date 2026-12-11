//! The test does what the browser would: opening the page the app opens, and going where that sends them back.

#![cfg(test)]

use desktop::browsing::{Fetched, fetch};
use hub::{ToolServerScript, ToolServerStandIn};
use url::Url;

pub(crate) struct Serving {
    pub(crate) stand_in: ToolServerStandIn,
    _serving: tokio::runtime::Runtime,
}

impl Serving {
    pub(crate) fn with(script: ToolServerScript) -> Self {
        let serving = tokio::runtime::Runtime::new().unwrap();
        let stand_in = serving.block_on(ToolServerStandIn::with(script));
        Self { stand_in, _serving: serving }
    }

    pub(crate) fn url(&self) -> String {
        self.stand_in.server().as_str().to_string()
    }
}

pub(crate) struct SentBack {
    pub(crate) to: String,
    pub(crate) query: String,
}

impl SentBack {
    pub(crate) fn follow(&self) -> Fetched {
        fetch(&format!("{}?{}", self.to, self.query))
    }
}

pub(crate) fn redirect_of(page: &str) -> String {
    let page = Url::parse(page).unwrap();
    page.query_pairs().find(|(name, _)| name == "redirect_uri").unwrap().1.into_owned()
}
