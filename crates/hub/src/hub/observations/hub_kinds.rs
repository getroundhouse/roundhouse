use protocol::model::{Observation, ObservationKey, Observed, ProviderDeclaration, ProviderName, ReleaseOffer, Rev};

use super::keepers::Unkept;
use super::kept::Table;
use super::kinds::{Form, Kind};
use super::tables::Tables;

/// Kept only in memory, since the hub reads the feed again as it starts.
pub(crate) struct ReleaseOffered;

impl Kind for ReleaseOffered {
    type Of = ();
    type Value = ReleaseOffer;

    const FORM: Form = Form { table: "release_offered", version: 1 };
    const IN_MEMORY_ALONE: bool = true;
    const UNKEPT: Unkept = Unkept::AsOfItsLastRead;

    fn observation((): &(), offered: Observed<ReleaseOffer>, rev: Rev) -> Option<Observation> {
        Some(Observation::ReleaseOffered { offered, rev })
    }

    fn key((): &()) -> Option<ObservationKey> {
        Some(ObservationKey::ReleaseOffered)
    }

    fn table(tables: &mut Tables) -> &mut Table<Self> {
        &mut tables.release_offered
    }
}

/// A name can refer to a different provider after the hub starts again.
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
