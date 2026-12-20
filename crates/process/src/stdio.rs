/// On Windows every child inherits this process's input and output, if it was started with them, and so does
/// everything those start, so whatever reads this process's output to the end would wait for all of them to exit. A
/// child given them, as with `Stdio::inherit`, still gets them. It reaches only what's started after it.
pub fn keep_stdio_from_children() {
    crate::sys::keep_stdio_from_children();
}
