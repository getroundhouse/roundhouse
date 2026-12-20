use protocol::client::ApiError;
use protocol::model::{Level, Observation, Rev};

use crate::hub::Hub;
use crate::store::Store;

impl Hub {
    pub(crate) async fn observations_at(&self, level: &Level) -> Result<(Vec<Observation>, Rev), ApiError> {
        self.observations.listed_at(level, self.blocking(Store::current_rev)).await
    }
}
