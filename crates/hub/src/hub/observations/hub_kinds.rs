use std::collections::BTreeSet;

use protocol::model::{InstanceId, Observation, ObservationKey, Observed, ProviderDeclaration, ProviderName, Rev};

use super::keepers::Unkept;
use super::kept::Table;
use super::kinds::{Form, Kind};
use super::tables::Tables;

/// Each connection reports its capabilities when the hub starts.
pub(crate) struct ProviderDeclared;

impl Kind for ProviderDeclared {
    type Of = ProviderName;
    type Value = ProviderDeclaration;

    const FORM: Form = Form { table: "provider_declared", version: 1 };
    const IN_MEMORY_ALONE: bool = true;
    const UNKEPT: Unkept = Unkept::AsOfItsLastRead;

    fn observation(name: &ProviderName, declaration: Observed<ProviderDeclaration>, rev: Rev) -> Option<Observation> {
        Some(Observation::ProviderDeclared { name: name.clone(), declaration, rev })
    }

    fn key(name: &ProviderName) -> Option<ObservationKey> {
        Some(ObservationKey::ProviderDeclared { name: name.clone() })
    }

    fn table(tables: &mut Tables) -> &mut Table<Self> {
        &mut tables.provider_declared
    }
}

/// The base images the provider listed for this hub. Like its declaration, the list belongs to this
/// configuration of the provider. Only the hub needs the inventory to choose an image to copy.
pub(crate) struct ProviderImages;

impl Kind for ProviderImages {
    type Of = ProviderName;
    type Value = BTreeSet<InstanceId>;

    const FORM: Form = Form { table: "provider_images", version: 1 };
    const IN_MEMORY_ALONE: bool = true;
    const UNKEPT: Unkept = Unkept::AsOfItsLastRead;

    fn observation(_: &ProviderName, _: Observed<Self::Value>, _: Rev) -> Option<Observation> {
        None
    }

    fn key(_: &ProviderName) -> Option<ObservationKey> {
        None
    }

    fn table(tables: &mut Tables) -> &mut Table<Self> {
        &mut tables.provider_images
    }
}
