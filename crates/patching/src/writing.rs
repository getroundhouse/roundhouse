use std::fmt;

use crate::hunk::{Kind, Patch, Side};

/// As git writes a diff's hunks, which [`Patch::read`] reads back.
impl fmt::Display for Patch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (mut removed, mut added) = (0, 0);
        for hunk in &self.hunks {
            let (old, new) = (hunk.side(Side::Old).len(), hunk.side(Side::New).len());
            // Where the hunks above moved it to.
            let new_at = hunk.old_at + added - removed;
            writeln!(f, "@@ -{} +{} @@", Range(hunk.old_at, old), Range(new_at, new))?;
            for line in &hunk.lines {
                let prefix = match line.kind {
                    Kind::Same => ' ',
                    Kind::Removed => '-',
                    Kind::Added => '+',
                };
                write!(f, "{prefix}{}", line.text)?;
                if !line.text.ends_with('\n') {
                    f.write_str("\n\\ No newline at end of file\n")?;
                }
            }
            (removed, added) = (removed + old, added + new);
        }
        Ok(())
    }
}

/// A side's lines, as a hunk's `@@` line gives them: from 1, but for a side with none, which names the line before
/// where they'd be, and with a count of one left out.
struct Range(usize, usize);

impl fmt::Display for Range {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Range(at, 0) => write!(f, "{at},0"),
            Range(at, 1) => write!(f, "{}", at + 1),
            Range(at, lines) => write!(f, "{},{lines}", at + 1),
        }
    }
}
