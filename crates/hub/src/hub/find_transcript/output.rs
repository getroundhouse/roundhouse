use protocol::find::Needle;

// The reader can fetch any matching passage in one read. Even the longest query fits with room to advance.
pub(super) const BYTES: u64 = 64 << 10;

/// Count a prefix the client can search independently. Leave enough bytes for a match across
/// the boundary. If a match runs into that suffix, continue after it to preserve non-overlap.
pub(super) fn scan(needle: &Needle, text: &str, last: bool) -> (u64, usize) {
    // Each lowercased character can consume at most one four-byte scalar in the source.
    let overlap = needle.query().chars().flat_map(char::to_lowercase).count() * 4;
    let stop = if last { text.len() } else { text.floor_char_boundary(text.len().saturating_sub(overlap)) };
    let mut count = 0;
    let mut used = stop;
    for found in needle.ranges(text).take_while(|range| range.start < stop) {
        count += 1;
        used = used.max(found.end);
    }
    (count, used)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn searching_each_passage_alone_finds_the_same_non_overlapping_occurrences() {
        let text = "aaaaaa".repeat(100) + "ÉéÉééééÉÉééééÉÉééééÉÉééééÉÉéééé".repeat(10).as_str();
        for query in ["aa", "aaa", "aaé", "ééé", "ééééé"] {
            let needle = Needle::new(query).unwrap();
            let mut got = Vec::new();
            let mut start = 0;
            while start < text.len() {
                let end = text.floor_char_boundary((start + 65).min(text.len()));
                let (count, used) = scan(&needle, &text[start..end], end == text.len());
                assert!(used > 0);
                let passage = &text[start..start + used];
                assert_eq!(needle.ranges(passage).count() as u64, count);
                got.extend(needle.ranges(passage).map(|r| r.start + start..r.end + start));
                start += used;
            }
            assert_eq!(got, needle.ranges(&text).collect::<Vec<_>>());
        }
    }
}
