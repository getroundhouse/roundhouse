#![cfg(test)]

use process::testing::WholeEnvironment;

use super::Stack;
use super::hub_ahead::HubAhead;

/// Goes with the test, even a failed one.
pub(crate) struct StandInGh {
    _hub: HubAhead,
}

impl Stack {
    /// `also` is a line of shell, and the stand-in fails at everything else.
    pub(super) fn start_hub_with_gh(&self, environment: &mut WholeEnvironment, also: &str) -> StandInGh {
        let bin = self.dir.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let gh = bin.join("gh");
        process::testing::write_program(&gh, format!("#!/bin/sh\n{also}\nexit 1\n")).unwrap();
        // Workers get this PATH.
        let hub = self.start_hub_ahead(environment.put_first_on_path(&bin));
        StandInGh { _hub: hub }
    }
}
