//! The JavaScript side: what only JavaScript can run.

use std::cell::RefCell;
use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use ix_trace_rs::implements;
use serde_json::{json, Map, Value};

use crate::error::{CoreError, ErrorCode, Result};
use crate::json;

/// A process that answers requests about JavaScript values.
pub trait Peer {
    /// Calls `method` with the fields of `params`.
    fn call(&self, method: &str, params: Value) -> Result<Value>;
}

/// The request line of a call.
pub(crate) fn request(method: &str, params: Value) -> String {
    let mut request = match params {
        Value::Object(map) => map,
        _ => Map::new(),
    };
    request.insert("method".to_owned(), Value::from(method));
    format!("{}\n", json::compact(&Value::Object(request)))
}

/// The value or the error of a reply body.
pub(crate) fn answer(text: &str) -> Result<Value> {
    let broken = || CoreError::command_failed("unreadable reply from the JavaScript side");
    let Ok(Value::Object(mut reply)) = json::parse_stored(text) else {
        return Err(broken());
    };
    if let Some(value) = reply.remove("ok") {
        return Ok(value);
    }
    let error = reply.remove("error").ok_or_else(broken)?;
    let code = error["code"]
        .as_str()
        .and_then(ErrorCode::parse)
        .unwrap_or(ErrorCode::CommandFailed);
    let message = error["message"].as_str().unwrap_or("JavaScript failed");
    Err(CoreError::new(code, message, error["details"].clone()))
}

const SOURCE: &str = concat!(
    include_str!("../js/invariants.mjs"),
    include_str!("../js/node-host.mjs")
);

struct Running {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: BufReader<ChildStdout>,
    marker: Vec<u8>,
}

impl Drop for Running {
    fn drop(&mut self) {
        // Closing stdin ends the host; what it printed last is still passed on.
        self.stdin.take();
        let mut rest = Vec::new();
        if self.stdout.read_to_end(&mut rest).is_ok() {
            forward(&rest);
        }
        let _ = self.child.wait();
    }
}

/// Output of a skill's module, which belongs on stdout.
fn forward(bytes: &[u8]) {
    if !bytes.is_empty() {
        let mut out = std::io::stdout();
        let _ = out.write_all(bytes).and_then(|()| out.flush());
    }
}

/// The path this program is run from, for the host's calls back into it.
fn own_binary() -> String {
    std::env::var_os("IX_FLOW_BINARY")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::current_exe().ok())
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

fn start() -> Result<Running> {
    let failed = |e: std::io::Error| CoreError::command_failed(format!("node: {e}"));
    let node = std::env::var_os("IX_FLOW_NODE").unwrap_or_else(|| "node".into());
    let mut child = Command::new(node)
        .args(["--input-type=module", "-e", SOURCE])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(failed)?;
    let stdin = child.stdin.take();
    let Some(stdout) = child.stdout.take() else {
        return Err(CoreError::command_failed("node: no standard output"));
    };
    let nonce = uuid::Uuid::new_v4().simple().to_string();
    let mut running = Running {
        child,
        stdin,
        stdout: BufReader::new(stdout),
        marker: format!("\u{1e}{nonce}").into_bytes(),
    };
    let hello = json!({ "nonce": nonce, "binary": own_binary() });
    send(&mut running, &format!("{}\n", json::compact(&hello)))?;
    Ok(running)
}

fn send(running: &mut Running, line: &str) -> Result<()> {
    let stdin = running
        .stdin
        .as_mut()
        .ok_or_else(|| CoreError::command_failed("node: no standard input"))?;
    stdin
        .write_all(line.as_bytes())
        .and_then(|()| stdin.flush())
        .map_err(|e| CoreError::command_failed(format!("node: {e}")))
}

fn receive(running: &mut Running) -> Result<Value> {
    let gone = || CoreError::command_failed("the invariant host exited without answering");
    loop {
        let mut line = Vec::new();
        let read = running
            .stdout
            .read_until(b'\n', &mut line)
            .map_err(|_| gone())?;
        if read == 0 {
            return Err(gone());
        }
        let found = line
            .windows(running.marker.len())
            .position(|w| w == running.marker);
        let Some(at) = found else {
            forward(&line);
            continue;
        };
        forward(line.get(..at).unwrap_or_default());
        let body = line.get(at + running.marker.len()..).unwrap_or_default();
        return answer(std::str::from_utf8(body).map_err(|_| gone())?);
    }
}

/// What the JavaScript library that the TypeScript runner parses with says
/// about `text` (`kind` is `yaml` or `json`). `None` when it cannot be asked,
/// or finds nothing wrong.
pub(crate) fn explain(kind: &str, text: &str) -> Option<String> {
    let asked = json!({ "kind": kind, "text": json::shield(text) });
    let said = NodeHost::default().call("explain", asked).ok()?;
    said.as_str().map(str::to_owned)
}

/// A node process started on first use.
#[derive(Default)]
pub struct NodeHost {
    running: RefCell<Option<Running>>,
}

impl Peer for NodeHost {
    #[implements("FR-015-AC-2", "FR-023-AC-6")]
    fn call(&self, method: &str, params: Value) -> Result<Value> {
        let mut slot = self.running.borrow_mut();
        let running = match slot.as_mut() {
            Some(running) => running,
            None => slot.insert(start()?),
        };
        send(running, &request(method, params))?;
        receive(running)
    }
}
