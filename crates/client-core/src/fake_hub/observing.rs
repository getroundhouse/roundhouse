use std::collections::HashMap;

use protocol::model::{Level, Observation, ObservationKey};

use super::world::World;

impl World {
    pub fn observe(&mut self, observation: Observation) {
        let key = observation.key();
        self.observations.retain(|held| held.key() != key);
        self.observations.push(observation);
    }

    pub fn observed(&self, key: &ObservationKey) -> Option<&Observation> {
        self.observations.iter().rev().find(|observation| observation.key() == *key)
    }

    pub(super) fn observations_at(&self, level: &Level) -> Vec<Observation> {
        let mut kept: HashMap<ObservationKey, Observation> = HashMap::new();
        for workspace in self.diffs.keys() {
            kept.extend(self.summary_of_diff(workspace).map(|summary| (summary.key(), summary)));
        }
        for named in &self.observations {
            kept.insert(named.key(), named.clone());
        }
        let mut at_level: Vec<Observation> =
            kept.into_values().filter(|observation| observation.key().level().as_ref() == Some(level)).collect();
        at_level.sort_by_key(|observation| format!("{:?}", observation.key()));
        at_level
    }
}
