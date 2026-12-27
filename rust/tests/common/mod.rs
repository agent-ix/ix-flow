//! Drives the command line in process.
#![allow(dead_code)]

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

pub struct Run {
    pub code: u8,
    pub out: String,
    pub err: String,
}

impl Run {
    pub fn json(&self) -> Value {
        serde_json::from_str(&self.out).expect("one JSON envelope on stdout")
    }
}

pub struct Project {
    dir: tempfile::TempDir,
}

pub fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the crate is one level under the repository")
        .to_owned()
}

/// The version the npm package is released under.
pub fn package_version() -> String {
    let manifest = fs::read_to_string(repo().join("package.json")).expect("package.json");
    let manifest: Value = serde_json::from_str(&manifest).expect("JSON");
    manifest["version"].as_str().expect("version").to_owned()
}

pub fn cli(cwd: &Path, args: &[&str]) -> Run {
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = ix_flow::cli::run(
        args.iter().map(OsString::from).collect(),
        cwd.to_owned(),
        None,
        &mut out,
        &mut err,
    );
    Run {
        code,
        out: String::from_utf8(out).expect("utf-8 stdout"),
        err: String::from_utf8(err).expect("utf-8 stderr"),
    }
}

impl Project {
    pub fn new() -> Self {
        Self {
            dir: tempfile::tempdir().expect("temporary directory"),
        }
    }

    /// The canonical project root; state lives in `flows/` under it.
    pub fn root(&self) -> PathBuf {
        fs::canonicalize(self.dir.path()).expect("canonical root")
    }

    pub fn write(&self, path: &str, content: &str) {
        let path = self.root().join(path);
        fs::create_dir_all(path.parent().expect("parent")).expect("directories");
        fs::write(path, content).expect("write");
    }

    pub fn read(&self, path: &str) -> String {
        fs::read_to_string(self.root().join(path)).expect("read")
    }

    /// A one-workflow skill in `skill/`.
    pub fn skill(&self, definition: &str) {
        self.write(
            "skill/SKILL.md",
            "---\nname: s\nmetadata:\n  ix-flow-workflows: ./workflows\n---\n# s\n",
        );
        self.write("skill/workflows/w/def.yaml", definition);
    }

    pub fn flow(&self, args: &[&str]) -> Run {
        let mut all = args.to_vec();
        all.extend(["--state-dir", "flows"]);
        cli(&self.root(), &all)
    }

    pub fn flow_json(&self, args: &[&str]) -> Value {
        let mut all = args.to_vec();
        all.push("--json");
        self.flow(&all).json()
    }

    pub fn run_file(&self, id: &str) -> Value {
        serde_json::from_str(&self.read(&format!("flows/instances/{id}.json"))).expect("run file")
    }
}

pub fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).expect("directory");
    for entry in fs::read_dir(from).expect("read directory") {
        let entry = entry.expect("entry");
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).expect("copy");
        }
    }
}
