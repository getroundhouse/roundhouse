//! The version resource, `VS_VERSIONINFO`, as `rc.exe` compiles a `VERSIONINFO` statement. Its strings are what
//! Windows shows of a program, such as in Task Manager, and in Settings' list of apps that used the microphone.

use crate::program::{PRODUCT, Program};
use crate::res::Unwritable;

const SIGNATURE: u32 = 0xfeef_04bd;
/// The layout of the numbers, 1.0.
const LAYOUT: u32 = 0x0001_0000;
/// Every flag Windows defines, as Visual Studio's template has it, though none is set.
const FLAGS_MASK: u32 = 0x3f;
/// `VOS_NT_WINDOWS32`.
const OS: u32 = 0x0004_0004;
/// `VFT_APP`, a program rather than a library or a driver.
const APP: u32 = 1;
/// US English in UTF-16, as Visual Studio's template has it, which `TRANSLATION` says too.
const STRINGS: &str = "040904b0";
const TRANSLATION: [u16; 2] = [0x0409, 1200];

/// With no version, since a build script that read the build's stamp would compile its package again for each one, as
/// `crates/protocol/src/build.rs` says. Without `FileVersion`, .NET's `FileVersionInfo`, which PowerShell's
/// `VersionInfo` is, reads none of the strings, though Windows reads them all.
pub(crate) fn version_info(program: &Program) -> Result<Vec<u8>, Unwritable> {
    // The file's version and the product's, each as two halves, all 0.
    let numbers = [SIGNATURE, LAYOUT, 0, 0, 0, 0, FLAGS_MASK, 0, OS, APP, 0, 0, 0];
    let numbers: Vec<u8> = numbers.into_iter().flat_map(u32::to_le_bytes).collect();
    let file = format!("{}.exe", program.name);
    // In the order Visual Studio's template has them.
    let strings = [
        ("FileDescription", program.description),
        ("InternalName", program.name),
        ("OriginalFilename", file.as_str()),
        ("ProductName", PRODUCT),
    ];
    let strings =
        strings.into_iter().map(|(key, text)| block(key, Value::Text(text), &[])).collect::<Result<Vec<_>, _>>()?;
    let string_info = block("StringFileInfo", Value::None, &[block(STRINGS, Value::None, &strings)?])?;
    let translation: Vec<u8> = TRANSLATION.into_iter().flat_map(u16::to_le_bytes).collect();
    let var_info = block("VarFileInfo", Value::None, &[block("Translation", Value::Binary(&translation), &[])?])?;
    block("VS_VERSION_INFO", Value::Binary(&numbers), &[string_info, var_info])
}

#[derive(Clone, Copy)]
enum Value<'a> {
    None,
    Text(&'a str),
    Binary(&'a [u8]),
}

/// One of the blocks the resource nests: its length, its value's length, whether the value is text, its key, its
/// value, then its children. Each part after the key starts at a multiple of 4 bytes, and the length leaves out what
/// pads the last child.
fn block(key: &str, value: Value<'_>, children: &[Vec<u8>]) -> Result<Vec<u8>, Unwritable> {
    let (bytes, length, text) = match value {
        Value::None => (Vec::new(), 0, true),
        // A text's length is in UTF-16 units, its 0 included.
        Value::Text(text) => {
            let bytes = utf16(text);
            let units = bytes.len() / 2;
            (bytes, units, true)
        }
        Value::Binary(bytes) => (bytes.to_vec(), bytes.len(), false),
    };
    let mut out = vec![0; 2];
    out.extend(u16::try_from(length).map_err(|_| Unwritable::TooLong)?.to_le_bytes());
    out.extend(u16::from(text).to_le_bytes());
    out.extend(utf16(key));
    pad(&mut out);
    out.extend(bytes);
    for child in children {
        pad(&mut out);
        out.extend(child);
    }
    let total = u16::try_from(out.len()).map_err(|_| Unwritable::TooLong)?;
    out[..2].copy_from_slice(&total.to_le_bytes());
    Ok(out)
}

/// Ending in a 0.
fn utf16(text: &str) -> Vec<u8> {
    text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}

fn pad(out: &mut Vec<u8>) {
    out.resize(out.len().next_multiple_of(4), 0);
}
