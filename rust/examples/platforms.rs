//! Builds the binary of every platform the npm package runs on into `native/`,
//! from one Linux or macOS host, so that publishing needs no runner of each
//! platform. Zig links all of them, and needs no platform SDK.
//!
//! The host needs `rustup`, `curl`, `tar` with xz, and the network. The pinned
//! Zig and `cargo-zigbuild` are fetched into the build directory;
//! `IX_FLOW_ZIG` names a Zig to use instead.

use std::env;
use std::error::Error;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use sha2::{Digest, Sha256};

const ZIG: &str = "0.15.2";
const ZIGBUILD: &str = "0.25.1";

/// The hosts a release can be built on, with the digest of their Zig.
const HOSTS: [(&str, &str, &str); 4] = [
    (
        "linux",
        "x86_64",
        "02aa270f183da276e5b5920b1dac44a63f1a49e55050ebde3aecc9eb82f93239",
    ),
    (
        "linux",
        "aarch64",
        "958ed7d1e00d0ea76590d27666efbf7a932281b3d7ba0c6b01b0ff26498f667f",
    ),
    (
        "macos",
        "x86_64",
        "375b6909fc1495d16fc2c7db9538f707456bfc3373b14ee83fdd3e22b3d43f7f",
    ),
    (
        "macos",
        "aarch64",
        "3cc2bab367e185cdfb27501c4b30b1b0653c28d9f73df8dc91488e66ece5fa6b",
    ),
];

/// `<process.platform>-<process.arch>` and the Rust target built for it. Linux
/// is linked statically, so it does not depend on the C library it lands on.
const PLATFORMS: [(&str, &str); 6] = [
    ("linux-x64", "x86_64-unknown-linux-musl"),
    ("linux-arm64", "aarch64-unknown-linux-musl"),
    ("darwin-x64", "x86_64-apple-darwin"),
    ("darwin-arm64", "aarch64-apple-darwin"),
    ("win32-x64", "x86_64-pc-windows-gnu"),
    ("win32-arm64", "aarch64-pc-windows-gnullvm"),
];

type Done<T> = Result<T, Box<dyn Error>>;

fn run(program: impl AsRef<OsStr>, arguments: &[&str], at: &Path, zig: Option<&Path>) -> Done<()> {
    let mut command = Command::new(program.as_ref());
    command.args(arguments).current_dir(at);
    if let Some(zig) = zig {
        command.env("CARGO_ZIGBUILD_ZIG_PATH", zig);
        // A compile cache may add linker arguments zig does not take.
        command.env_remove("RUSTC_WRAPPER");
    }
    let status = command.status()?;
    if status.success() {
        Ok(())
    } else {
        let name = program.as_ref().to_string_lossy();
        Err(format!("{name} {}: {status}", arguments.join(" ")).into())
    }
}

/// The pinned Zig for this host, downloaded and checked once.
fn zig(tools: &Path) -> Done<PathBuf> {
    if let Some(given) = env::var_os("IX_FLOW_ZIG") {
        return Ok(given.into());
    }
    let (os, arch, digest) = HOSTS
        .into_iter()
        .find(|(os, arch, _)| *os == env::consts::OS && *arch == env::consts::ARCH)
        .ok_or("a release is built on Linux or macOS, x86_64 or aarch64")?;
    let name = format!("zig-{arch}-{os}-{ZIG}");
    let zig = tools.join(&name).join("zig");
    if zig.exists() {
        return Ok(zig);
    }
    let archive = format!("{name}.tar.xz");
    let url = format!("https://ziglang.org/download/{ZIG}/{archive}");
    run(
        "curl",
        &["-fsSL", "--retry", "3", "-o", &archive, &url],
        tools,
        None,
    )?;
    let found: String = Sha256::digest(fs::read(tools.join(&archive))?)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    if found != digest {
        return Err(format!("{archive} has digest {found}, not {digest}").into());
    }
    run("tar", &["-xJf", &archive], tools, None)?;
    Ok(zig)
}

fn main() -> Done<()> {
    let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let target =
        env::var_os("CARGO_TARGET_DIR").map_or_else(|| crate_dir.join("target"), PathBuf::from);
    let tools = target.join("platform-tools");
    fs::create_dir_all(&tools)?;
    let zig = zig(&tools)?;

    let mut add = vec!["target", "add"];
    add.extend(PLATFORMS.iter().map(|(_, rust)| *rust));
    run("rustup", &add, crate_dir, None)?;
    let root = tools.to_string_lossy();
    let install = [
        "install",
        "--locked",
        "cargo-zigbuild",
        "--version",
        ZIGBUILD,
        "--root",
        &root,
    ];
    run("cargo", &install, crate_dir, None)?;

    let native = crate_dir.join("../native");
    for (platform, rust) in PLATFORMS {
        let build = ["zigbuild", "--release", "--locked", "--target", rust];
        run(
            tools.join("bin/cargo-zigbuild"),
            &build,
            crate_dir,
            Some(&zig),
        )?;
        let program = if platform.starts_with("win32") {
            "ix-flow.exe"
        } else {
            "ix-flow"
        };
        let into = native.join(platform);
        fs::create_dir_all(&into)?;
        fs::copy(
            target.join(rust).join("release").join(program),
            into.join(program),
        )?;
    }
    Ok(())
}
