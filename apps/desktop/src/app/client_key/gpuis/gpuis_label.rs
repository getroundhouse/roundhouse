//! GPUI found its key on Linux by the label it gave the item, among those with the key's attributes.

use device_key::StoreError;

pub(super) const GPUIS_LABEL: &str = "zed-github-account";

/// The one item GPUI would have read, or `None` where none has GPUI's label. A label that can't be read, or more than
/// one item with GPUI's, stops, since either may hide the app's key.
pub(super) fn gpuis<T>(
    items: impl IntoIterator<Item = T>,
    label: impl Fn(&T) -> Result<String, StoreError>,
) -> Result<Option<T>, StoreError> {
    let mut found = None;
    for item in items {
        if label(&item)? == GPUIS_LABEL && found.replace(item).is_some() {
            return Err(StoreError::Ambiguous);
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An item numbered for the test, with its label, or why its label can't be read.
    type Item = (Result<&'static str, StoreError>, u8);
    /// The number of the item chosen.
    type Chosen = Result<Option<u8>, StoreError>;

    #[test]
    fn gpuis_item_is_the_one_with_its_label() {
        let refused = || StoreError::Refused { why: "locked".to_string() };
        let label = |item: &Item| item.0.clone().map(str::to_string);
        let cases: [(Vec<Item>, Chosen); 6] = [
            (vec![], Ok(None)),
            (vec![(Ok("another app's"), 1)], Ok(None)),
            (vec![(Ok(GPUIS_LABEL), 1)], Ok(Some(1))),
            (vec![(Ok("another app's"), 1), (Ok(GPUIS_LABEL), 2)], Ok(Some(2))),
            (vec![(Ok(GPUIS_LABEL), 1), (Ok(GPUIS_LABEL), 2)], Err(StoreError::Ambiguous)),
            (vec![(Err(refused()), 1), (Ok(GPUIS_LABEL), 2)], Err(refused())),
        ];

        for (items, found) in cases {
            let said = format!("{items:?}");

            let chosen = gpuis(items, label).map(|item| item.map(|(_, number)| number));

            assert_eq!(chosen, found, "{said}");
        }
    }
}
