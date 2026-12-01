const SPEC: [&str; 2] = [include_str!("../../../docs/spec/look.md"), include_str!("../../../docs/spec/components.md")];

/// The first `N` cells of every row of the table after the line that starts with `title`, each out of its backticks. A
/// row written another way than the app's name is read as it is, and fails the test that reads it.
pub(crate) fn rows<const N: usize>(title: &str) -> Vec<[String; N]> {
    let lines = SPEC.iter().flat_map(|file| file.lines());
    let after = lines.skip_while(|line| !line.starts_with(title)).skip(1);
    let table = after.skip_while(|line| !line.starts_with('|')).take_while(|line| line.starts_with('|'));
    table
        .skip(2)
        .map(|row| {
            let mut cells = row.trim_start_matches('|').split('|').map(|cell| cell.trim().trim_matches('`'));
            std::array::from_fn(|_| cells.next().unwrap_or_default().to_string())
        })
        .collect()
}
