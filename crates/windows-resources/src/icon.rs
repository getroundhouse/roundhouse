//! An icon's resources, as `rc.exe` compiles them from `1 ICON "AppIcon.ico"`: each of its pictures, and a list of
//! them by number.

use crate::res::{Kind, Unwritable, add};

/// The icon's number, which GPUI's Windows backend loads its windows' icon by.
const ICON: u16 = 1;

/// Reserved, then 1 for an icon rather than a cursor.
const ICO_START: [u8; 4] = [0, 0, 1, 0];
const ICO_HEADER: usize = 6;
/// The icon resource's list keeps the first `KEPT` bytes of each entry, all but where the picture starts.
const ICO_ENTRY: usize = 16;
const KEPT: usize = 12;

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum NotAnIcon {
    #[error("it doesn't start as an icon does")]
    Header,
    #[error("it lists no pictures")]
    NoPictures,
    #[error("it ends before its list does, or before a picture the list gives")]
    CutShort,
}

pub(crate) fn add_icon(res: &mut Vec<u8>, ico: &[u8]) -> Result<(), Unwritable> {
    let header = ico.get(..ICO_HEADER).ok_or(NotAnIcon::CutShort)?;
    if header[..4] != ICO_START {
        return Err(NotAnIcon::Header.into());
    }
    let count = u16::from_le_bytes([header[4], header[5]]);
    if count == 0 {
        return Err(NotAnIcon::NoPictures.into());
    }
    let entries = ico.get(ICO_HEADER..ICO_HEADER + ICO_ENTRY * usize::from(count)).ok_or(NotAnIcon::CutShort)?;
    let mut list = header.to_vec();
    for (id, entry) in (1..=count).zip(entries.as_chunks::<ICO_ENTRY>().0) {
        add(res, Kind::Picture, id, picture(ico, entry)?)?;
        list.extend(&entry[..KEPT]);
        list.extend(id.to_le_bytes());
    }
    add(res, Kind::Icon, ICON, &list)
}

fn picture<'a>(ico: &'a [u8], entry: &[u8; ICO_ENTRY]) -> Result<&'a [u8], NotAnIcon> {
    let number = |at: usize| u32::from_le_bytes([entry[at], entry[at + 1], entry[at + 2], entry[at + 3]]);
    let (Ok(len), Ok(start)) = (usize::try_from(number(8)), usize::try_from(number(12))) else {
        return Err(NotAnIcon::CutShort);
    };
    start.checked_add(len).and_then(|end| ico.get(start..end)).ok_or(NotAnIcon::CutShort)
}

#[cfg(test)]
mod tests {
    use std::fmt;

    use proptest::collection::vec;
    use proptest::prelude::*;
    use proptest::test_runner::{Config, RngSeed};

    use super::*;
    use crate::res::HEADER;

    const APP_ICON: &[u8] =
        include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../apps/desktop/icons/AppIcon.ico"));

    /// The first 8 bytes of its entry in the list, and the picture.
    type Picture = ([u8; 8], Vec<u8>);

    #[derive(Debug, PartialEq, Eq)]
    struct Resource {
        type_id: u16,
        id: u16,
        language: u16,
        data: Data,
    }

    /// Shown whole in a failure only when it's short.
    #[derive(PartialEq, Eq)]
    struct Data(Vec<u8>);

    impl fmt::Debug for Data {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            match self.0.get(..16) {
                Some(start) if self.0.len() > 64 => write!(f, "{} bytes, starting {start:?}", self.0.len()),
                _ => write!(f, "{:?}", self.0),
            }
        }
    }

    /// Laid out as `tools/package/ico.py` lays one out.
    fn ico(pictures: &[Picture]) -> Vec<u8> {
        let mut ico = ICO_START.to_vec();
        ico.extend(u16::try_from(pictures.len()).unwrap().to_le_bytes());
        let mut start = ICO_HEADER + ICO_ENTRY * pictures.len();
        for (entry, png) in pictures {
            ico.extend(entry);
            ico.extend(u32::try_from(png.len()).unwrap().to_le_bytes());
            ico.extend(u32::try_from(start).unwrap().to_le_bytes());
            start += png.len();
        }
        for (_, png) in pictures {
            ico.extend(png);
        }
        ico
    }

    fn pictures_of(ico: &[u8]) -> Vec<Picture> {
        let count = usize::from(u16::from_le_bytes([ico[4], ico[5]]));
        let number = |bytes: &[u8]| usize::try_from(u32::from_le_bytes(bytes.try_into().unwrap())).unwrap();
        let entries = ico[ICO_HEADER..][..ICO_ENTRY * count].as_chunks::<ICO_ENTRY>().0;
        let picture = |entry: &[u8; ICO_ENTRY]| ico[number(&entry[12..])..][..number(&entry[8..12])].to_vec();
        entries.iter().map(|entry| (entry[..8].try_into().unwrap(), picture(entry))).collect()
    }

    fn read_back(res: &[u8]) -> Vec<Resource> {
        let mut resources = Vec::new();
        let mut at = 0;
        while at < res.len() {
            assert_eq!(at % 4, 0, "a resource starts at {at}");
            let word = |offset: usize| u16::from_le_bytes(res[at + offset..][..2].try_into().unwrap());
            let size = usize::try_from(u32::from_le_bytes(res[at..][..4].try_into().unwrap())).unwrap();
            assert_eq!(res[at + 4..][..4], HEADER.to_le_bytes(), "the header's length, at {at}");
            assert_eq!((word(8), word(12)), (0xffff, 0xffff), "a type or a name at {at} isn't a number");
            let data = Data(res[at + 32..][..size].to_vec());
            resources.push(Resource { type_id: word(10), id: word(14), language: word(22), data });
            let end = at + 32 + size;
            at = end.next_multiple_of(4);
            let padding = res.get(end..at).expect("the last resource isn't padded");
            assert_eq!(padding, vec![0; at - end], "the padding after {end}");
        }
        resources
    }

    fn icon_alone(ico: &[u8]) -> Result<Vec<u8>, Unwritable> {
        let mut res = Vec::new();
        add_icon(&mut res, ico)?;
        Ok(res)
    }

    fn compiled(pictures: &[Picture]) -> Vec<Resource> {
        let resource = |type_id, id, data| Resource { type_id, id, language: 0, data: Data(data) };
        let mut list = ICO_START.to_vec();
        list.extend(u16::try_from(pictures.len()).unwrap().to_le_bytes());
        let mut resources = Vec::new();
        for (id, (entry, png)) in (1u16..).zip(pictures) {
            list.extend(entry);
            list.extend(u32::try_from(png.len()).unwrap().to_le_bytes());
            list.extend(id.to_le_bytes());
            resources.push(resource(3, id, png.clone()));
        }
        resources.push(resource(14, 1, list));
        resources
    }

    proptest! {
        #![proptest_config(Config { rng_seed: RngSeed::Fixed(1), failure_persistence: None, ..Config::default() })]

        #[test]
        fn an_icon_compiles_to_its_pictures_and_a_list_of_them_by_number(
            pictures in vec((any::<[u8; 8]>(), vec(any::<u8>(), 0..40)), 1..6),
        ) {
            let res = icon_alone(&ico(&pictures)).unwrap();

            prop_assert_eq!(read_back(&res), compiled(&pictures));
        }
    }

    #[test]
    fn the_apps_own_icon_compiles_as_any_icon_does() {
        let pictures = pictures_of(APP_ICON);

        let res = icon_alone(APP_ICON).unwrap();

        assert!(ico(&pictures) == APP_ICON, "it isn't laid out as the law's icons are, so the law doesn't cover it");
        assert_eq!(read_back(&res), compiled(&pictures));
    }

    #[test]
    fn a_file_that_isnt_a_whole_icon_is_refused() {
        let whole = ico(&[([16, 16, 0, 0, 1, 0, 32, 0], vec![1, 2, 3])]);

        assert_eq!(icon_alone(b"\x89PNG\r\n\x1a\n"), Err(NotAnIcon::Header.into()));
        assert_eq!(icon_alone(&ico(&[])), Err(NotAnIcon::NoPictures.into()));
        for cut in [3, ICO_HEADER + 4, whole.len() - 1] {
            assert_eq!(icon_alone(&whole[..cut]), Err(NotAnIcon::CutShort.into()), "cut to {cut} bytes");
        }
    }
}
