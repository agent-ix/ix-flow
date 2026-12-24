//! The check that the npm package is not published without a binary for every
//! platform it says it runs on.

use std::fs::File;
use std::io::{Read as _, Seek as _, SeekFrom};
use std::path::Path;

use ix_trace_rs::implements;

/// The `<process.platform>-<process.arch>` directories a release carries.
const PLATFORMS: [&str; 6] = [
    "linux-x64",
    "linux-arm64",
    "darwin-x64",
    "darwin-arm64",
    "win32-x64",
    "win32-arm64",
];

fn bytes<const N: usize>(file: &mut File, at: u64) -> Option<[u8; N]> {
    let mut found = [0; N];
    file.seek(SeekFrom::Start(at)).ok()?;
    file.read_exact(&mut found).ok()?;
    Some(found)
}

/// Whether the file is an executable of the platform it is filed under.
fn runs_on(path: &Path, platform: &str) -> Option<bool> {
    let mut file = File::open(path).ok()?;
    let arm = platform.ends_with("arm64");
    Some(match platform.split('-').next()? {
        "linux" => {
            let machine: u16 = if arm { 0xB7 } else { 0x3E };
            bytes(&mut file, 0)? == *b"\x7fELF"
                && u16::from_le_bytes(bytes(&mut file, 18)?) == machine
        }
        "darwin" => {
            let cpu: u32 = if arm { 0x0100_000C } else { 0x0100_0007 };
            bytes(&mut file, 0)? == [0xCF, 0xFA, 0xED, 0xFE]
                && u32::from_le_bytes(bytes(&mut file, 4)?) == cpu
        }
        _ => {
            let machine: u16 = if arm { 0xAA64 } else { 0x8664 };
            let header = u64::from(u32::from_le_bytes(bytes(&mut file, 0x3C)?));
            bytes(&mut file, 0)? == *b"MZ"
                && bytes(&mut file, header)? == *b"PE\0\0"
                && u16::from_le_bytes(bytes(&mut file, header + 4)?) == machine
        }
    })
}

/// The platforms `directory` has no usable binary for.
#[implements("FR-023-AC-13")]
pub(crate) fn missing(directory: &Path) -> Vec<&'static str> {
    PLATFORMS
        .into_iter()
        .filter(|platform| {
            let name = if platform.starts_with("win32") {
                "ix-flow.exe"
            } else {
                "ix-flow"
            };
            runs_on(&directory.join(platform).join(name), platform) != Some(true)
        })
        .collect()
}
