use serde::{Deserialize, Serialize};

use super::{Budgets, LiveChanges, ModelCatalog, ModelOffer};
use crate::capability::Claimed;
use crate::capability::area::area;
use crate::model::{ModelName, ModelService};

area! { "a chat's settings";
    /// The models [`Models::offered`] lists can be chosen, and so can a model named by its full ID, which the agent
    /// says whether it knows.
    Models => 1 models: Models,
    /// A running agent can report a replacement catalog, and answer
    /// [`Control::ListModels`](crate::capability::Control::ListModels).
    DiscoveredModels => 2 discovered_models: Claimed,
    /// How hard the model thinks can be chosen, from the efforts each model offers.
    Effort => 3 effort: Claimed,
    /// How fast the model answers can be chosen, from the speeds each model offers. The agent reports the speed it runs
    /// at whenever that isn't the one chosen, and again once it is, and the hub keeps it on the session's record.
    Speed => 4 speed: Claimed,
    /// A persona, the agent's set of instructions, tools and rules, can be chosen from those the agent lists.
    Personas => 5 personas: Claimed,
    /// A style for the agent's replies can be chosen, from those the agent lists whole whenever they change.
    Styles => 6 styles: Claimed,
    /// How much the agent's replies say can be chosen, from little to a lot.
    Verbosity => 7 verbosity: Claimed,
    /// A chat can be given a budget, and the agent ends the turn as over budget once it's spent.
    Budgets => 8 budgets: Budgets,
    /// A stronger model can be chosen for the agent to ask for advice, and each time it asks is one more call.
    Advisor => 9 advisor: Claimed,
    /// A change of a setting [`LiveChanges`] has reaches a running agent, which agrees before the hub saves it, and
    /// takes it when [`Takes`](super::Takes) says. A change of any other waits for the next launch.
    LiveChanges => 10 live_changes: LiveChanges,
}

#[rrpc::message]
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(from = "CatalogSource", into = "CatalogSource")]
pub enum Models {
    /// The hub can find out what the agent offers before a chat starts.
    #[n(1)]
    Discoverable {
        /// A service that supplies the whole catalog for compatible logins. Other logins need the agent's CLI.
        #[n(1)]
        direct: Option<ModelService>,
    },
    /// The same everywhere.
    #[n(2)]
    Static(#[n(1)] ModelCatalog),
}

// Older peers read the offered field of both forms, including an empty list before discovery.
#[derive(Serialize, Deserialize)]
struct CatalogSource {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    discoverable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    direct: Option<ModelService>,
    offered: Vec<ModelOffer>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    default_model: Option<ModelName>,
}

impl From<CatalogSource> for Models {
    fn from(source: CatalogSource) -> Self {
        let CatalogSource { discoverable, direct, offered, default_model } = source;
        if discoverable { Self::Discoverable { direct } } else { Self::Static(ModelCatalog { offered, default_model }) }
    }
}

impl From<Models> for CatalogSource {
    fn from(models: Models) -> Self {
        match models {
            Models::Static(ModelCatalog { offered, default_model }) => {
                Self { discoverable: false, direct: None, offered, default_model }
            }
            Models::Discoverable { direct } => {
                Self { discoverable: true, direct, offered: Vec::new(), default_model: None }
            }
        }
    }
}

impl Models {
    pub fn offered(&self) -> &[ModelOffer] {
        self.catalog().map_or(&[], |catalog| &catalog.offered)
    }

    /// `None` until discovery supplies the catalog.
    pub fn catalog(&self) -> Option<&ModelCatalog> {
        match self {
            Self::Static(catalog) => Some(catalog),
            Self::Discoverable { .. } => None,
        }
    }
}
