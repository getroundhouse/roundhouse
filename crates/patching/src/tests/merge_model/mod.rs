//! An independent model of the three-way merge in `merging.rs`, written from its rules rather than its code, with the
//! generators that make texts for it and the checks that hold `merged` and `kept_over` to it.
//!
//! The rules the model keeps:
//!
//! 1. **Every line has an ending.** A text whose last line has none has it given one: the ending of the line before it,
//!    or where it's the only line, the ending the base's lines have, or `\n` where they have none. So ended, it's the
//!    same line as one that had that ending, unless it ends in a CR: `a\r` given `\n` isn't the line `a` with a CRLF,
//!    and it's the same `a\r` whatever the line before it ends with. The three texts so ended are merged by rules 2 to
//!    5, which know nothing of endings.
//! 2. **A side's change is found against the base as runs.** A run is what a side did between two base lines it kept:
//!    the base lines it took away there, and the lines it put in. With every line unique, as the generators below make
//!    them, that is exactly the diff.
//! 3. **A run that replaces n lines with n is n one-line changes.** Any other run is one change: lines put in at a
//!    place, lines taken away, or lines replaced by more or fewer.
//! 4. **Two changes, one from each side, touch** where both change a base line; where both put lines in at the same
//!    place; or where one puts lines in strictly inside a run the other took away or replaced by more or fewer. Lines
//!    put in where the other's change starts or ends don't touch it, and go before or after it.
//! 5. **Changes that touch, and the changes touching those, make one run of the merge.** Where only one side changed a
//!    run, its version goes in. Where both did and their versions are the same, that version. Otherwise `merged`
//!    clashes, and `kept_over` takes mine's version of the whole run: the base's lines across it, with mine's changes.
//! 6. **Whether the result ends with a line ending is decided apart from its lines,** by the side that changed it from
//!    the base, and where both did, they agree. An empty text has no last line, so it changes nothing about the ending.
//!    Where the base is empty and both sides have lines, each set the ending, and where they set it differently,
//!    `merged` clashes and `kept_over` takes mine's.
//! 7. **A result with no last ending has its last line's ending taken off:** the one rule 1 gave it, where it was given
//!    one, and its whole ending otherwise, `\r\n` included. An empty result is empty. The two differ only for a last
//!    line that ends in a CR, which the generators make now and then.

mod generators;
mod laws;
mod model;
