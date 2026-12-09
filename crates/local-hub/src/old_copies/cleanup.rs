use protocol::StampedBuild;
use protocol::paths::{Paths, hub_copy_files};

use super::super::temporary_prefix;

/// Leaves `own`'s copy, as well as any a process runs from, as [`process::Builds::remove_unused`] says.
pub(in super::super) fn remove_unused(paths: &Paths, own: &StampedBuild) {
    let own = paths.hub_copy(own).parent().map(Into::into);
    let copies = process::Builds {
        dir: &paths.daemons_dir,
        is_build: StampedBuild::is_dir_name,
        programs: &hub_copy_files(),
        temporary_prefix: &temporary_prefix(),
    };
    copies.remove_unused(&Vec::from_iter(own));
}
