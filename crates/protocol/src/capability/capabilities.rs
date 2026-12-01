use serde::{Deserialize, Serialize};

use super::{
    account, approvals, asking, background, calls, context, conversation, output, prompts, settings, setup, turns,
};

/// Names each area of capabilities along with its claims, so an area can't be named without them.
macro_rules! areas {
    ($($area:ident => $variant:ident,)+) => {
        /// It's only ever compared, so it has no form on the wire.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Capability {
            $(#[doc = concat!("One of [`", stringify!($area), "`]'s.")]
            $variant($area::Capability),)+
        }

        $(impl From<$area::Capability> for Capability {
            fn from(capability: $area::Capability) -> Self {
                Capability::$variant(capability)
            }
        })+

        /// What an agent claims it can do, as a run's adapter reports it, or as its kind claims until the run reports.
        /// A claim missing, from an older hub, or in an area or of a capability this build doesn't know, is one the
        /// agent doesn't make.
        #[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
        #[serde(default)]
        pub struct Capabilities {
            $(#[doc = concat!("What it claims of [`", stringify!($area), "`].")]
            pub $area: $area::Claims,)+
        }

        impl Capabilities {
            pub fn has(&self, capability: impl Into<Capability>) -> bool {
                match capability.into() {
                    $(Capability::$variant(capability) => self.$area.has(capability),)+
                }
            }

            pub fn has_all(&self, capabilities: impl IntoIterator<Item = Capability>) -> bool {
                capabilities.into_iter().all(|capability| self.has(capability))
            }
        }
    };
}

areas! {
    conversation => Conversation,
    prompts => Prompts,
    output => Output,
    calls => Calls,
    approvals => Approvals,
    asking => Asking,
    settings => Settings,
    turns => Turns,
    context => Context,
    account => Account,
    background => Background,
    setup => Setup,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Claimed {}
