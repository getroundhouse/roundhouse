//! A `.res` is a list of resources, each with a header saying its kind, number and language, starting with an empty
//! one that says the file is for 32-bit Windows.

use crate::icon::NotAnIcon;

/// When a resource's kind and its name are both numbers.
pub(crate) const HEADER: u32 = 32;
/// Neutral, since nothing here is in a language, and Windows falls back to neutral whatever the user's is.
const LANGUAGE: u16 = 0;

#[derive(Clone, Copy)]
pub(crate) enum Kind {
    Empty,
    /// `RT_ICON`, one picture.
    Picture,
    /// `RT_GROUP_ICON`, which lists the pictures.
    Icon,
    /// `RT_VERSION`, which holds the program's name and version.
    Version,
}

impl Kind {
    pub(crate) fn type_id(self) -> u16 {
        match self {
            Self::Empty => 0,
            Self::Picture => 3,
            Self::Icon => 14,
            Self::Version => 16,
        }
    }

    /// Moveable, discardable for an icon's parts, and pure but for its pictures, as `rc.exe` writes them, though
    /// Windows ignores them.
    fn flags(self) -> u16 {
        match self {
            Self::Empty => 0,
            Self::Picture => 0x1010,
            Self::Icon => 0x1030,
            Self::Version => 0x0030,
        }
    }
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum Unwritable {
    #[error("the icon isn't one, since {0}")]
    NotAnIcon(#[from] NotAnIcon),
    #[error("a resource, or a part of one, would be longer than its length can say")]
    TooLong,
}

pub(crate) fn add(res: &mut Vec<u8>, kind: Kind, id: u16, data: &[u8]) -> Result<(), Unwritable> {
    res.extend(u32::try_from(data.len()).map_err(|_| Unwritable::TooLong)?.to_le_bytes());
    res.extend(HEADER.to_le_bytes());
    // 0xFFFF before each says it's a number rather than a name.
    for word in [0xffff, kind.type_id(), 0xffff, id] {
        res.extend(word.to_le_bytes());
    }
    // The data's version, which `rc.exe` leaves at 0 too.
    res.extend(0u32.to_le_bytes());
    res.extend(kind.flags().to_le_bytes());
    res.extend(LANGUAGE.to_le_bytes());
    // The resource's version and characteristics, for tools that read resource files, which `rc.exe` leaves at 0 too.
    res.extend([0; 8]);
    res.extend(data);
    res.resize(res.len().next_multiple_of(4), 0);
    Ok(())
}
