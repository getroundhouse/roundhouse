//! The checks that hold `merged` and `kept_over` to the model and to the laws every merge keeps, and the cases they
//! run on. The suite runs 20,000 random sides, 20,000 with lines put in inside a run the other replaced, and every
//! three of the 74 small texts, 405,224. Run once by hand, these generators at 200,000 cases each, and a reviewer's
//! own probe of 200,000 random sides, 200,000 inside a replaced run, 200,000 with mixed endings and lines ending in a
//! CR, and every three of 200 small texts, 8,000,000, found nothing.

use super::generators::{Rng, every_small_text, inside_a_replaced_run, random_sides};
use super::model::{Side, modelled, without_ending};
use crate::hunk::lines;
use crate::{kept_over, merged};

/// `text`'s lines, each with an ending, the last given one by rule 1 where it had none, with each as it is with no
/// ending by rule 7.
fn ended(text: &str, base: &str) -> Vec<(String, String)> {
    let of_the_base = lines(base).into_iter().find(|line| line.ends_with('\n'));
    let alone = if of_the_base.is_some_and(|line| line.ends_with("\r\n")) { "\r\n" } else { "\n" };
    let mut ended: Vec<(String, String)> =
        lines(text).into_iter().map(|line| (line.to_string(), without_ending(line).to_string())).collect();
    let before = ended.len().checked_sub(2).map(|at| ended[at].0.clone());
    let given = match before {
        Some(line) if line.ends_with("\r\n") => "\r\n",
        Some(_) => "\n",
        None => alone,
    };
    if let Some((last, unended)) = ended.last_mut()
        && !last.ends_with('\n')
    {
        *unended = last.clone();
        last.push_str(given);
    }
    ended
}

/// Every line of `result` is a whole line of one of `texts`, each ended by rule 1, endings and all, but the last,
/// which may instead be such a line with its ending taken off, by rule 7. So no two lines were joined, no line lost a
/// character, and no line ends in a lone CR that none of the texts ended in. `texts` starts with the base.
fn lines_are_theirs(result: &str, texts: [&str; 3]) -> bool {
    let known: Vec<(String, String)> = texts.iter().flat_map(|text| ended(text, texts[0])).collect();
    let result_lines = lines(result);
    result_lines.iter().enumerate().all(|(at, line)| {
        let whole = known.iter().any(|(each, _)| each == line);
        let unended = !line.ends_with('\n') && known.iter().any(|(_, unended)| unended == line);
        whole || (at + 1 == result_lines.len() && unended)
    })
}

/// The name a line the generators make goes by, before any CR or line feed.
fn name_of(line: &str) -> &str {
    line.split(['\r', '\n']).next().unwrap_or_default()
}

/// Mine's lines come out once and in order in `kept`, each exactly as mine has it, or with the ending rule 1 gives it
/// where it was mine's last line and had none, or, as the result's last line with no ending, with exactly its own
/// ending taken off. No CR is trimmed, so a line that gains or loses one fails.
fn mine_kept(kept: &str, mine: &str, base: &str) -> bool {
    let tagged = |text: &str| -> Vec<(usize, String)> {
        let each = lines(text).into_iter().enumerate().filter(|(_, line)| line.starts_with('m'));
        each.map(|(at, line)| (at, line.to_string())).collect()
    };
    let (in_kept, in_mine) = (tagged(kept), tagged(mine));
    let names =
        |tagged: &[(usize, String)]| tagged.iter().map(|(_, line)| name_of(line).to_string()).collect::<Vec<_>>();
    if names(&in_kept) != names(&in_mine) {
        return false;
    }
    let (kept_lines, mine_ended) = (lines(kept).len(), ended(mine, base));
    in_kept.iter().zip(&in_mine).all(|((kept_at, line), (mine_at, as_mine))| {
        let last_unended = kept_at + 1 == kept_lines && !line.ends_with('\n');
        let own_ending_off = as_mine.ends_with('\n') && line == without_ending(as_mine);
        line == as_mine || *line == mine_ended[*mine_at].0 || (last_unended && own_ending_off)
    })
}

/// The laws every three texts keep, whatever made them: the merge is the same with the sides swapped; a merge with
/// no clash is what keeping mine makes; and neither result has a line that isn't one of the texts'.
fn laws(base: &str, theirs: &str, mine: &str) -> Result<(), String> {
    let merge = merged(base, theirs, mine);
    let kept = kept_over(base, theirs, mine);
    let swapped = merged(base, mine, theirs);
    if merge != swapped {
        return Err(format!("the merge {merge:?} isn't the same with the sides swapped, {swapped:?}"));
    }
    if let Some(merge) = &merge
        && *merge != kept
    {
        return Err(format!("the merge {merge:?} isn't what keeping mine makes, {kept:?}"));
    }
    for (what, result) in [("merge", merge.as_deref()), ("kept", Some(kept.as_str()))] {
        if let Some(result) = result
            && !lines_are_theirs(result, [base, theirs, mine])
        {
            return Err(format!("the {what} {result:?} has a line that isn't one of the three texts'"));
        }
    }
    Ok(())
}

/// A side that changed nothing gives the other, and the same text on both sides is that text.
fn identities(base: &str, text: &str) -> Result<(), String> {
    let cases = [
        ("over an unchanged side", merged(base, base, text)),
        ("under an unchanged side", merged(base, text, base)),
        ("on both sides", merged(base, text, text)),
    ];
    for (what, got) in cases {
        if got.as_deref() != Some(text) {
            return Err(format!("{text:?} {what} gives {got:?}"));
        }
    }
    Ok(())
}

/// The model's answer, every law, and mine's lines once and in order under `kept_over`.
fn holds(base: &Side, theirs: &Side, mine: &Side) -> Result<(), String> {
    let (b, t, m) = (base.text.as_str(), theirs.text.as_str(), mine.text.as_str());
    let checked = || {
        let (want_merged, want_kept) = modelled(base, theirs, mine);
        let got_merged = merged(b, t, m);
        if got_merged != want_merged {
            return Err(format!("merged gives {got_merged:?}, and the model {want_merged:?}"));
        }
        let got_kept = kept_over(b, t, m);
        if got_kept != want_kept {
            return Err(format!("kept_over gives {got_kept:?}, and the model {want_kept:?}"));
        }
        if !mine_kept(&got_kept, m, b) {
            return Err(format!("kept_over's {got_kept:?} doesn't have mine's lines once and in order"));
        }
        laws(b, t, m)?;
        identities(b, t)?;
        identities(b, m)
    };
    checked().map_err(|why| format!("{why}\nbase   {b:?}\ntheirs {t:?}\nmine   {m:?}"))
}

/// Cases of each random generator a run of the suite tries, split evenly across a test for each of `SEEDS`.
const CASES: usize = 20_000;

/// xorshift's seeds, a test of a generator's cases for each, so each test takes a few seconds on CI.
const SEEDS: [u64; 4] = [0x9E37_79B9_7F4A_7C15, 0x2545_F491_4F6C_DD1D, 0xD1B5_4A32_D192_ED03, 0xA076_1D64_78BD_642F];

/// The model's answer and every law for `make`'s share of `CASES` from `SEEDS[seed]`.
fn holds_from_the_seed(seed: usize, make: fn(&mut Rng) -> (Side, Side, Side)) {
    let mut rng = Rng(SEEDS[seed]);
    for case in 0..CASES / SEEDS.len() {
        let (base, theirs, mine) = make(&mut rng);
        if let Err(why) = holds(&base, &theirs, &mine) {
            panic!("case {case} from seed {seed}: {why}");
        }
    }
}

#[test]
fn the_merge_is_the_model_s_for_random_sides_from_the_first_seed() {
    holds_from_the_seed(0, random_sides);
}

#[test]
fn the_merge_is_the_model_s_for_random_sides_from_the_second_seed() {
    holds_from_the_seed(1, random_sides);
}

#[test]
fn the_merge_is_the_model_s_for_random_sides_from_the_third_seed() {
    holds_from_the_seed(2, random_sides);
}

#[test]
fn the_merge_is_the_model_s_for_random_sides_from_the_fourth_seed() {
    holds_from_the_seed(3, random_sides);
}

#[test]
fn the_merge_is_the_model_s_for_lines_put_in_inside_a_run_the_other_replaced_from_the_first_seed() {
    holds_from_the_seed(0, inside_a_replaced_run);
}

#[test]
fn the_merge_is_the_model_s_for_lines_put_in_inside_a_run_the_other_replaced_from_the_second_seed() {
    holds_from_the_seed(1, inside_a_replaced_run);
}

#[test]
fn the_merge_is_the_model_s_for_lines_put_in_inside_a_run_the_other_replaced_from_the_third_seed() {
    holds_from_the_seed(2, inside_a_replaced_run);
}

#[test]
fn the_merge_is_the_model_s_for_lines_put_in_inside_a_run_the_other_replaced_from_the_fourth_seed() {
    holds_from_the_seed(3, inside_a_replaced_run);
}

/// The line a small base ends with, which splits every three small texts into a test for each, so each takes a few
/// seconds on CI. Every base is in one, since `Other` takes what the rest don't.
#[derive(PartialEq)]
enum LastLine {
    A,
    B,
    ACrlf,
    AUnended,
    CUnended,
    /// One ending in a CR, or none, as the empty text has, which are few.
    Other,
}

impl LastLine {
    fn of(base: &str) -> LastLine {
        match lines(base).last().copied() {
            Some("a\n") => LastLine::A,
            Some("b\n") => LastLine::B,
            Some("a\r\n") => LastLine::ACrlf,
            Some("a") => LastLine::AUnended,
            Some("c") => LastLine::CUnended,
            _ => LastLine::Other,
        }
    }
}

/// Every three small texts whose base ends with `last`.
fn every_merge_of_small_texts_keeps_the_laws(last: &LastLine) {
    let texts = every_small_text();
    for base in texts.iter().filter(|base| LastLine::of(base) == *last) {
        for theirs in &texts {
            if let Err(why) = identities(base, theirs) {
                panic!("{why}\nbase {base:?}");
            }
            for mine in &texts {
                if let Err(why) = laws(base, theirs, mine) {
                    panic!("{why}\nbase   {base:?}\ntheirs {theirs:?}\nmine   {mine:?}");
                }
            }
        }
    }
}

#[test]
fn every_merge_of_small_texts_over_a_base_ending_in_a_keeps_the_laws() {
    every_merge_of_small_texts_keeps_the_laws(&LastLine::A);
}

#[test]
fn every_merge_of_small_texts_over_a_base_ending_in_b_keeps_the_laws() {
    every_merge_of_small_texts_keeps_the_laws(&LastLine::B);
}

#[test]
fn every_merge_of_small_texts_over_a_base_ending_in_a_crlf_line_keeps_the_laws() {
    every_merge_of_small_texts_keeps_the_laws(&LastLine::ACrlf);
}

#[test]
fn every_merge_of_small_texts_over_a_base_ending_in_a_with_no_ending_keeps_the_laws() {
    every_merge_of_small_texts_keeps_the_laws(&LastLine::AUnended);
}

#[test]
fn every_merge_of_small_texts_over_a_base_ending_in_c_with_no_ending_keeps_the_laws() {
    every_merge_of_small_texts_keeps_the_laws(&LastLine::CUnended);
}

#[test]
fn every_merge_of_small_texts_over_any_other_base_keeps_the_laws() {
    every_merge_of_small_texts_keeps_the_laws(&LastLine::Other);
}

/// With the marker, the agent's line put in between two lines the person replaced one for one moved the agent's
/// missing last ending into the person's run, and `kept_over` took a character off mine's `m1`.
#[test]
fn a_line_put_in_between_lines_replaced_one_for_one_keeps_every_character() {
    let (base, theirs, mine) = ("L0\nL1\nL2\n", "L0\nL1\nt0\nL2", "L0\nm0\nm1");

    assert_eq!(merged(base, theirs, mine).as_deref(), Some("L0\nm0\nt0\nm1"));
    assert_eq!(kept_over(base, theirs, mine), "L0\nm0\nt0\nm1");
}

/// With the marker, the agent's lines put in at the end went after mine's missing last ending, and `kept_over` joined
/// `m3` and `t6` into one line. With the last ending its own rule, nothing touches, so it merges.
#[test]
fn lines_put_in_after_lines_replaced_one_for_one_aren_t_joined_to_them() {
    let base = "L0\nL1\nL2\nL3\nL4\nL5\nL6\nL7\nL8\nL9\n";
    let theirs = "L0\nL1\nt0\nL3\nt1\nt2\nL5\nt3\nL7\nt4\nt5\nL8\nL9\nt6\nt7";
    let mine = "L0\nm0\nL1\nL2\nL3\nL4\nL5\nL6\nm1\nm2\nm3";
    let both = "L0\nm0\nL1\nt0\nL3\nt1\nt2\nL5\nt3\nm1\nt4\nt5\nm2\nm3\nt6\nt7";

    assert_eq!(merged(base, theirs, mine).as_deref(), Some(both));
    assert_eq!(kept_over(base, theirs, mine), both);
}

/// The agent wrote the last line of an LF file with CRLF, and the person took the last ending away, which took only the
/// LF off and left a lone CR.
#[test]
fn a_last_ending_taken_away_takes_a_crlf_off_whole() {
    assert_eq!(merged("nine\nten\n", "nine\nTEN\r\n", "nine\nten").as_deref(), Some("nine\nTEN"));
}

/// The last ending is its own rule, so a change to it merges with lines put in at the end, and with a change to the
/// last line, in CRLF files as in LF ones.
#[test]
fn a_change_to_the_last_ending_merges_with_lines_put_in_and_the_last_line_changed() {
    assert_eq!(merged("a\nb\n", "a\nb", "a\nb\nc\n").as_deref(), Some("a\nb\nc"), "the ending taken away");
    assert_eq!(merged("a\nb", "a\nb\n", "a\nb\nc").as_deref(), Some("a\nb\nc\n"), "the ending put on");
    assert_eq!(merged("a\nb\n", "a\nb", "a\nB\n").as_deref(), Some("a\nB"), "and the last line changed");
    assert_eq!(merged("a\r\nb", "a\r\nb\r\n", "a\r\nB").as_deref(), Some("a\r\nB\r\n"), "in a CRLF file");
    assert_eq!(merged("a\nb\n", "a\nb", "a\nb").as_deref(), Some("a\nb"), "both took it away");
}

/// Where the final-ending rule is easy to get wrong: a last line that ends in a CR, a one-line text in a CRLF file,
/// an empty text, and both sides setting the ending from an empty base.
#[test]
fn the_final_ending_rule_where_it_reads_oddly() {
    // Rule 1 gives `y\r` an `\n`, and rule 7 then takes `\r\n` off, so a text left as it was loses its last CR, and
    // the identity law fails. Taking off only the ending rule 1 gave would keep it.
    assert_eq!(merged("x\n", "x\n", "x\ny\r").as_deref(), Some("x\ny\r"));
    // An `a\r` with no ending, given `\n`, read as `a\r\n`, the same as a CRLF line, so the diff couldn't tell
    // them apart: the merge differed with the sides swapped, a file ending in a CR merged over an unchanged side lost
    // the CR, and a CR the person took off came back. Such a line is never the same as a CRLF line.
    assert_eq!(merged("a\n", "a\r", "a\na\r\na").as_deref(), Some("a\r\na\r\na"));
    assert_eq!(merged("a\n", "a\na\r\na", "a\r").as_deref(), Some("a\r\na\r\na"));
    assert_eq!(merged("L10\nL11\r", "t\nL10\nL11\r", "L10\nL11\r").as_deref(), Some("t\nL10\nL11\r"));
    assert_eq!(merged("x\ny\r", "X\ny\r", "x\ny").as_deref(), Some("X\ny"));
    // So the agent's CRLF and the person's CR with no ending are two changes of the line, which clash.
    assert_eq!((merged("a\n", "a\r\n", "a\r"), merged("a\n", "a\r", "a\r\n")), (None, None));
    // It stays the same line whatever the line before it ends with.
    assert_eq!(merged("x\r\ny\r", "x\ny\r", "x\r\nY\r").as_deref(), Some("x\nY\r"));
    // A one-line CRLF text with no last ending is given `\n`, so taking the ending away also changes the line, and
    // clashes with the agent's change to it, though in a longer CRLF file it merges. The base's ending would do.
    assert_eq!(merged("a\r\n", "A\r\n", "a").as_deref(), Some("A"));
    // An empty text has no last ending to change. Read as having one, or as not having one, an agent emptying the
    // file decides whether the line the person put in ends.
    assert_eq!(merged("a\n", "", "a\nc\n").as_deref(), Some("c\n"));
    // From an empty base, both sides set the last ending, so where they set it differently, they clash.
    assert_eq!(merged("", "a", "a\n"), None);
}
