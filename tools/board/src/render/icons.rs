use std::borrow::Cow;

use gpui_kit::assets::AllAssets;
use gpui_kit::{AssetSource, SharedString};

/// `look`'s assets, then every Lucide icon the kit has, so a board draws any of Lucide's icons though the app embeds
/// only those it uses. Only a board's renderer has it, so the app is no bigger for it.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Icons;

impl AssetSource for Icons {
    fn load(&self, path: &str) -> gpui_kit::Result<Option<Cow<'static, [u8]>>> {
        match look::Assets.load(path) {
            Ok(Some(found)) => Ok(Some(found)),
            Ok(None) | Err(_) => AllAssets.load(path),
        }
    }

    fn list(&self, path: &str) -> gpui_kit::Result<Vec<SharedString>> {
        let mut listed = look::Assets.list(path)?;
        listed.extend(AllAssets.list(path)?);
        listed.sort();
        listed.dedup();
        Ok(listed)
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::assets::IconName;

    use super::*;

    #[test]
    fn every_icon_the_kit_names_is_drawn() {
        // Written as a qualified path, since the policy that finds icons by `IconName::` takes `ALL` for one.
        let missing: Vec<&IconName> =
            <IconName>::ALL.iter().filter(|icon| !matches!(Icons.load(&icon.path()), Ok(Some(_)))).collect();

        assert_eq!(missing, [] as [&IconName; 0]);
    }
}
