//! `agy` puts lines about a command before its output, as `docs/reference/antigravity-cli.md` says. This takes them
//! off and keeps what they say.

use protocol::capability::calls::output::Truncated;

const HEADERS: [&str; 3] = ["Created At: ", "Completed At: ", DURATION];
const DURATION: &str = "Duration: ";
const EXITED: &str = "Command exited with code ";
const STOPPED: &str = "Command was terminated by signal or canceled.";
const OUTPUT: &str = "Command output:";
const NO_OUTPUT: &str = "No output from the command.";
const TRUNCATED: &str = "The tool's output was truncated due to being too long.";
const FULL_AT: &str = " You can find the full output in a file at ";
const PREVIEW: &str = "Here is a preview with the middle of the output truncated:\n";

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Envelope {
    pub(super) output: String,
    pub(super) exit_code: Option<i32>,
    pub(super) stopped: bool,
    pub(super) took_ms: Option<u64>,
    pub(super) truncated: Option<Truncated>,
}

/// Text with none of `agy`'s lines before it, such as why a command couldn't start, is all output.
pub(super) fn read(raw: &str) -> Envelope {
    let (truncated, rest) = truncation(raw);
    let whole = |truncated| Envelope { output: rest.to_owned(), truncated, ..Envelope::default() };
    let mut envelope = Envelope::default();
    let mut left = rest;
    for line in rest.split_inclusive('\n') {
        let said = line.trim_end_matches('\n');
        if let Some(code) = said.strip_prefix(EXITED).and_then(|code| code.strip_suffix('.')) {
            envelope.exit_code = code.parse().ok();
        } else if said == STOPPED {
            envelope.stopped = true;
        } else if let Some(took) = said.strip_prefix(DURATION) {
            envelope.took_ms = duration_ms(took);
        } else if !HEADERS.iter().any(|header| said.starts_with(header)) {
            break;
        }
        left = &left[line.len()..];
    }
    if left.len() == rest.len() {
        return whole(truncated);
    }
    let body = left.strip_prefix('\n').unwrap_or(left);
    match body.strip_prefix(OUTPUT) {
        Some(output) => output.strip_prefix('\n').unwrap_or(output).clone_into(&mut envelope.output),
        None if body.trim_end() == NO_OUTPUT => {}
        None => return whole(truncated),
    }
    Envelope { truncated, ..envelope }
}

fn truncation(raw: &str) -> (Option<Truncated>, &str) {
    let Some(after) = raw.strip_prefix(TRUNCATED) else { return (None, raw) };
    let (said, rest) = after.split_once('\n').unwrap_or((after, ""));
    let full_at = said.strip_prefix(FULL_AT).map(|at| {
        let at = at.strip_suffix('.').unwrap_or(at);
        at.strip_prefix("file://").unwrap_or(at).to_owned()
    });
    let rest = rest.trim_start_matches('\n');
    (Some(Truncated { full_at }), rest.strip_prefix(PREVIEW).unwrap_or(rest))
}

/// `agy` writes how long a command took as Go does, such as `42s` or `1m5s`.
fn duration_ms(took: &str) -> Option<u64> {
    let mut total = 0_u64;
    let mut rest = took;
    while !rest.is_empty() {
        let digits = rest.find(|c: char| !c.is_ascii_digit()).filter(|&at| at > 0)?;
        let count: u64 = rest[..digits].parse().ok()?;
        rest = &rest[digits..];
        let (unit, unit_ms) = [("ms", 1), ("s", 1000), ("m", 60_000), ("h", 3_600_000)]
            .into_iter()
            .find(|(unit, _)| rest.starts_with(unit))?;
        total = total.checked_add(count.checked_mul(unit_ms)?)?;
        rest = &rest[unit.len()..];
    }
    Some(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn output(output: &str) -> Envelope {
        Envelope { output: output.into(), ..Envelope::default() }
    }

    #[test]
    fn the_lines_before_a_commands_output_are_taken_off_and_what_they_say_is_kept() {
        let timed = "Created At: 2026-01-01T00:00:00Z\nCompleted At: 2026-01-01T00:00:01Z\nCommand exited with code 0.";
        for (raw, expected) in [
            (
                "Command exited with code 7.\n\nCommand output:\nboom\n",
                Envelope { exit_code: Some(7), ..output("boom\n") },
            ),
            (&format!("{timed}\n\nCommand output:\nhi\n"), Envelope { exit_code: Some(0), ..output("hi\n") }),
            (&format!("{timed}\n\nNo output from the command."), Envelope { exit_code: Some(0), ..output("") }),
            (
                "Duration: 1m5s\nCommand exited with code 1.\n\nCommand output:\nslow\n",
                Envelope { exit_code: Some(1), took_ms: Some(65_000), ..output("slow\n") },
            ),
            (
                "Command was terminated by signal or canceled.\n\nCommand output:\nstart\r\n",
                Envelope { stopped: true, ..output("start\r\n") },
            ),
            (
                "Command was terminated by signal or canceled.\n\nNo output from the command.",
                Envelope { stopped: true, ..output("") },
            ),
        ] {
            assert_eq!(read(raw), expected, "{raw}");
        }
    }

    #[test]
    fn a_truncated_output_says_so_and_where_the_whole_of_it_is() {
        let preview =
            "Here is a preview with the middle of the output truncated:\nDuration: 6s\nCommand exited with code 0.";
        let filed = format!(
            "The tool's output was truncated due to being too long. You can find the full output in a file at \
             file:///brain/steps/9/output.txt.\n\n{preview}\n\nCommand output:\nfirst\n<truncated 9 lines>\nlast\n"
        );
        let unfiled =
            format!("The tool's output was truncated due to being too long.\n\n{preview}\n\nCommand output:\nx\n");

        let (filed, unfiled) = (read(&filed), read(&unfiled));

        assert_eq!(filed.truncated, Some(Truncated { full_at: Some("/brain/steps/9/output.txt".into()) }));
        assert_eq!(filed.output, "first\n<truncated 9 lines>\nlast\n");
        assert_eq!((filed.exit_code, filed.took_ms), (Some(0), Some(6000)));
        assert_eq!(
            unfiled,
            Envelope {
                truncated: Some(Truncated { full_at: None }),
                took_ms: Some(6000),
                exit_code: Some(0),
                ..output("x\n")
            }
        );
    }

    #[test]
    fn output_that_only_looks_like_agys_lines_is_left_whole() {
        for raw in [
            "exec: \"nope\": executable file not found in $PATH",
            "\nCommand output:\nnot after a line about the command",
            "Duration: unknown\nand more",
            "Command exited with code 0.\nand then something else",
        ] {
            assert_eq!(read(raw), output(raw));
        }
        assert_eq!(duration_ms("1h2m3s"), Some(3_723_000));
        assert_eq!(duration_ms("250ms"), Some(250));
        assert_eq!(duration_ms("soon"), None);
    }
}
