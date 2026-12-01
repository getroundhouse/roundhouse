//! A hub's login shell runs the daemon to print its environment, rather than `env -0`, which macOS's and `BusyBox`'s
//! may lack.

use std::ffi::OsString;
use std::io::{self, Write};

pub const PRINTS_ENVIRONMENT: &str = "print-environment";

/// Gives the login shell the printer's path, so the path isn't written into the shell's command, which each shell
/// quotes its own way.
pub const ENVIRONMENT_PRINTER: &str = "ROUNDHOUSE_ENVIRONMENT_PRINTER";

/// Printed at each end of the environment, since rc files can print anything around it. Only the program prints it,
/// never the shell, since dash keeps a command's last word in `_`, which a profile can export.
const MARKER: &str = "__ROUNDHOUSE_PROFILE_ENVIRONMENT__";

pub fn print_environment(vars: impl IntoIterator<Item = (OsString, OsString)>, out: &mut impl Write) -> io::Result<()> {
    out.write_all(MARKER.as_bytes())?;
    for (name, value) in vars.into_iter().filter(|(name, _)| name != ENVIRONMENT_PRINTER) {
        out.write_all(name.as_encoded_bytes())?;
        out.write_all(b"=")?;
        out.write_all(value.as_encoded_bytes())?;
        out.write_all(b"\0")?;
    }
    out.write_all(MARKER.as_bytes())?;
    out.flush()
}

/// `None` until both markers are there. A variable that isn't UTF-8 is left out.
pub fn printed_environment(printed: &[u8]) -> Option<Vec<(String, String)>> {
    let entries = marked(printed)?.split(|byte| *byte == 0).filter_map(|entry| std::str::from_utf8(entry).ok());
    let variable = |entry: &str| {
        let (name, value) = entry.split_once('=')?;
        (!name.is_empty()).then(|| (name.to_string(), value.to_string()))
    };
    Some(entries.filter_map(variable).collect())
}

/// The second marker counts only where a variable would start, so a value that holds the marker doesn't end it early.
fn marked(printed: &[u8]) -> Option<&[u8]> {
    let marker = MARKER.as_bytes();
    let marks = |at: usize| printed.get(at..).is_some_and(|rest| rest.starts_with(marker));
    let start = (0..printed.len()).find(|&at| marks(at))? + marker.len();
    let starts_a_variable = |at: usize| at == start || printed.get(at - 1) == Some(&0);
    let end = (start..=printed.len()).find(|&at| starts_a_variable(at) && marks(at))?;
    printed.get(start..end)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars(vars: &[(&str, &str)]) -> Vec<(String, String)> {
        vars.iter().map(|(name, value)| ((*name).to_string(), (*value).to_string())).collect()
    }

    /// `_` holds the marker, as dash's can.
    #[test]
    fn what_is_printed_reads_back_but_for_where_the_printer_is() {
        let given = [("_", MARKER), ("NOTE", "two\nlines"), (ENVIRONMENT_PRINTER, "/app/roundhoused")];
        let mut printed = b"what an rc file printed\n".to_vec();

        print_environment(given.map(|(name, value)| (name.into(), value.into())), &mut printed).unwrap();
        printed.extend_from_slice(b"bye\n");

        assert_eq!(printed_environment(&printed), Some(vars(&[("_", MARKER), ("NOTE", "two\nlines")])));
    }

    #[test]
    fn nothing_is_read_before_both_markers() {
        assert_eq!(printed_environment(b"no markers"), None);
        assert_eq!(printed_environment(format!("{MARKER}PATH=/a\0").as_bytes()), None);
        assert_eq!(printed_environment(format!("{MARKER}{MARKER}").as_bytes()), Some(Vec::new()));
    }
}
