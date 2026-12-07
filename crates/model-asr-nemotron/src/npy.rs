//! Reads the arrays the export tool saves with `NumPy`, which tests compare with.

/// The values of a version 1 `.npy` file of `descr`, such as `<i4`, in the order it holds them: a header, then each
/// value's `N` bytes.
pub(crate) fn values<const N: usize, T>(npy: &[u8], descr: &str, from: fn([u8; N]) -> T) -> Vec<T> {
    assert!(npy.starts_with(b"\x93NUMPY\x01\x00"), "a version 1 file");
    let length = usize::from(u16::from_le_bytes([npy[8], npy[9]]));
    let header = String::from_utf8_lossy(&npy[10..10 + length]);
    assert!(header.contains(&format!("'descr': '{descr}'")), "not {descr}: {header}");
    assert!(header.contains("'fortran_order': False"), "not in C's order: {header}");
    npy[10 + length..].as_chunks::<N>().0.iter().map(|&bytes| from(bytes)).collect()
}
