//! The offer of a newer published `ix-flow` before a command runs.

use std::ffi::OsString;
use std::io::{BufRead, IsTerminal, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use ix_cli_kit::self_update::{
    detect_source, run_for_source, Action, InstallSource, SelfUpdateConfig, SelfUpdateOpts,
};
use ix_trace_rs::implements;
use serde_json::{json, Map, Value};

const PACKAGE: &str = "@agent-ix/ix-flow";

const CONFIG: SelfUpdateConfig = SelfUpdateConfig {
    npm_package: PACKAGE,
    cargo_git: "https://github.com/agent-ix/ix-flow",
    releases_url: "https://github.com/agent-ix/ix-flow/releases",
    update_command: "npm install -g @agent-ix/ix-flow@latest",
};

/// How long one registry check stands.
const CHECK_INTERVAL_MS: i64 = 24 * 60 * 60 * 1000;

/// What the offer depends on outside its cache: the process it runs in, the
/// registry and the package manager.
struct Host<'a> {
    var: &'a dyn Fn(&str) -> Option<OsString>,
    /// Whether stdin, stdout and stderr are each a terminal.
    terminals: [bool; 3],
    program: PathBuf,
    now_ms: i64,
    latest: &'a dyn Fn() -> Option<String>,
    install: &'a dyn Fn() -> Result<(), String>,
    /// Hands the command to the program at the path, returning only on
    /// failure.
    restart: &'a dyn Fn(&Path, &str) -> String,
}

/// Offers a newer release to a person at a terminal running the npm
/// installation. An accepted update restarts the command on the new program.
/// Nothing here fails the command.
#[implements("FR-023-AC-17")]
pub(crate) fn offer(config_root: &Path, current: &str, err: &mut dyn Write) {
    let Ok(program) = std::env::current_exe() else {
        return;
    };
    let npm = |check| {
        let opts = SelfUpdateOpts {
            check,
            registry: None,
        };
        run_for_source(&CONFIG, &opts, InstallSource::Npm)
    };
    let host = Host {
        var: &|name| std::env::var_os(name),
        terminals: [
            std::io::stdin().is_terminal(),
            std::io::stdout().is_terminal(),
            std::io::stderr().is_terminal(),
        ],
        program,
        now_ms: chrono::Utc::now().timestamp_millis(),
        latest: &|| match npm(true).ok()?.action {
            Action::Checked { latest } => latest,
            _ => None,
        },
        install: &|| npm(false).map(|_| ()).map_err(|e| e.to_string()),
        restart: &|program, installed| {
            Command::new(program)
                .args(std::env::args_os().skip(1))
                .env("IX_FLOW_VERSION", installed)
                .exec()
                .to_string()
        },
    };
    run_offer(
        &host,
        config_root,
        current,
        &mut std::io::stdin().lock(),
        err,
    );
}

#[implements("FR-023-AC-17")]
fn run_offer(
    host: &Host<'_>,
    config_root: &Path,
    current: &str,
    input: &mut dyn BufRead,
    err: &mut dyn Write,
) {
    let set = |name| (host.var)(name).is_some_and(|v| !v.is_empty());
    if set("CI")
        || set("NO_UPDATE_NOTIFIER")
        || host.terminals.contains(&false)
        || detect_source(&host.program) != InstallSource::Npm
    {
        return;
    }
    let cache = config_root.join("cache").join("update-check.json");
    let Some(installed) = ask(host, &cache, current, input, err) else {
        return;
    };
    // The running file was replaced, so the new one takes over the command.
    let failure = (host.restart)(&host.program, &installed);
    let _ = writeln!(err, "could not restart after the update: {failure}");
}

/// The version installed, when one was offered, accepted and installed.
#[implements("FR-023-AC-17")]
fn ask(
    host: &Host<'_>,
    cache: &Path,
    current: &str,
    input: &mut dyn BufRead,
    err: &mut dyn Write,
) -> Option<String> {
    let mut checks: Map<String, Value> = std::fs::read_to_string(cache)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    let previous = checks.get(PACKAGE);
    let checked = previous.and_then(|p| p.get("lastCheck")?.as_i64());
    if checked.is_some_and(|at| host.now_ms.saturating_sub(at) < CHECK_INTERVAL_MS) {
        return None;
    }
    let found = (host.latest)();
    // A failed check is remembered too, so it is not repeated on every command.
    let remembered = found.clone().unwrap_or_else(|| {
        previous
            .and_then(|p| p.get("latest")?.as_str())
            .unwrap_or_default()
            .to_owned()
    });
    checks.insert(
        PACKAGE.to_owned(),
        json!({ "lastCheck": host.now_ms, "latest": remembered }),
    );
    // A cache that cannot be written only means the next command checks again.
    if let Some(parent) = cache.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(cache, Value::Object(checks).to_string());

    let latest = found.filter(|latest| newer(latest, current))?;
    let _ = write!(
        err,
        "Update available: {PACKAGE} {} → {latest}. Update now? [Y/n] ",
        current
    );
    let _ = err.flush();
    let mut answer = String::new();
    if input.read_line(&mut answer).unwrap_or(0) == 0
        || !matches!(answer.trim().to_lowercase().as_str(), "" | "y" | "yes")
    {
        return None;
    }
    match (host.install)() {
        Ok(()) => Some(latest),
        Err(failure) => {
            let _ = writeln!(err, "update failed: {failure}");
            None
        }
    }
}

/// Whether the leading `major.minor.patch` of `candidate` is above that of
/// `current`. A version that does not start with one is never newer.
fn newer(candidate: &str, current: &str) -> bool {
    fn triple(version: &str) -> Option<[u64; 3]> {
        let mut parts = version.trim().splitn(3, '.');
        let mut next = || {
            let part = parts.next()?;
            let digits = part.find(|c: char| !c.is_ascii_digit());
            part[..digits.unwrap_or(part.len())].parse().ok()
        };
        Some([next()?, next()?, next()?])
    }
    matches!((triple(candidate), triple(current)), (Some(a), Some(b)) if a > b)
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::ffi::OsString;
    use std::path::{Path, PathBuf};

    use ix_trace_rs::trace;

    use super::{newer, run_offer, Host, CHECK_INTERVAL_MS};

    const INSTALLED: &str = "/usr/lib/node_modules/@agent-ix/ix-flow/dist/native/x/ix-flow";

    /// One invocation: by default an npm installation on a terminal, asked
    /// with a newer release published.
    struct Case {
        set: Option<&'static str>,
        terminals: [bool; 3],
        program: &'static str,
        now_ms: i64,
        published: Option<&'static str>,
        answer: &'static str,
        install: Result<(), &'static str>,
    }

    impl Default for Case {
        fn default() -> Self {
            Self {
                set: None,
                terminals: [true; 3],
                program: INSTALLED,
                now_ms: 1000,
                published: Some("1.3.0"),
                answer: "\n",
                install: Ok(()),
            }
        }
    }

    #[derive(Debug, Default, PartialEq)]
    struct Seen {
        reads: u32,
        installs: u32,
        restarts: Vec<(PathBuf, String)>,
        shown: String,
    }

    fn once(root: &Path, case: Case) -> Seen {
        let (reads, installs) = (Cell::new(0), Cell::new(0));
        let restarts = RefCell::new(Vec::new());
        let host = Host {
            var: &|name| (case.set == Some(name)).then(|| OsString::from("1")),
            terminals: case.terminals,
            program: case.program.into(),
            now_ms: case.now_ms,
            latest: &|| {
                reads.set(reads.get() + 1);
                case.published.map(str::to_owned)
            },
            install: &|| {
                installs.set(installs.get() + 1);
                case.install.map_err(str::to_owned)
            },
            restart: &|program, installed| {
                restarts
                    .borrow_mut()
                    .push((program.to_owned(), installed.to_owned()));
                "stand-in".to_owned()
            },
        };
        let mut shown = Vec::new();
        run_offer(
            &host,
            root,
            "1.2.3",
            &mut case.answer.as_bytes(),
            &mut shown,
        );
        Seen {
            reads: reads.get(),
            installs: installs.get(),
            restarts: restarts.take(),
            shown: String::from_utf8_lossy(&shown).into(),
        }
    }

    fn root() -> tempfile::TempDir {
        tempfile::tempdir().expect("temporary directory")
    }

    #[trace("FR-023-AC-17")]
    #[test]
    fn an_accepted_update_is_installed_and_takes_over_the_command() {
        let root = root();
        let seen = once(root.path(), Case::default());
        assert!(seen.shown.contains("1.2.3 → 1.3.0. Update now? [Y/n]"));
        assert_eq!(seen.installs, 1);
        assert_eq!(seen.restarts, [(INSTALLED.into(), "1.3.0".to_owned())]);
        assert!(root.path().join("cache/update-check.json").is_file());
    }

    #[trace("FR-023-AC-17")]
    #[test]
    fn a_failed_install_is_reported_and_the_command_goes_on() {
        let root = root();
        let seen = once(
            root.path(),
            Case {
                install: Err("no permission"),
                ..Case::default()
            },
        );
        assert!(seen.shown.contains("update failed: no permission"));
        assert!(seen.restarts.is_empty());
    }

    #[trace("FR-023-AC-17")]
    #[test]
    fn nothing_is_read_or_written_outside_an_npm_installation_on_a_terminal() {
        for (name, case) in [
            (
                "ci",
                Case {
                    set: Some("CI"),
                    ..Case::default()
                },
            ),
            (
                "opted out",
                Case {
                    set: Some("NO_UPDATE_NOTIFIER"),
                    ..Case::default()
                },
            ),
            (
                "stdin",
                Case {
                    terminals: [false, true, true],
                    ..Case::default()
                },
            ),
            (
                "stdout",
                Case {
                    terminals: [true, false, true],
                    ..Case::default()
                },
            ),
            (
                "stderr",
                Case {
                    terminals: [true, true, false],
                    ..Case::default()
                },
            ),
            (
                "cargo",
                Case {
                    program: "/h/.cargo/bin/ix-flow",
                    ..Case::default()
                },
            ),
        ] {
            let root = root();
            assert_eq!(once(root.path(), case), Seen::default(), "{name}");
            assert!(!root.path().join("cache").exists(), "{name}");
        }
    }

    #[trace("FR-023-AC-17")]
    #[test]
    fn the_registry_is_read_once_a_day() {
        let root = root();
        let at = |now_ms| {
            let case = Case {
                now_ms,
                answer: "n\n",
                ..Case::default()
            };
            once(root.path(), case).reads
        };
        assert_eq!(at(1000), 1);
        assert_eq!(at(999 + CHECK_INTERVAL_MS), 0);
        assert_eq!(at(1000 + CHECK_INTERVAL_MS), 1);
    }

    #[trace("FR-023-AC-17")]
    #[test]
    fn nothing_is_installed_without_a_newer_release_and_a_yes() {
        for (name, published, answer) in [
            ("same", Some("1.2.3"), "y\n"),
            ("unreachable", None, "y\n"),
            ("closed input", Some("2.0.0"), ""),
            ("no", Some("2.0.0"), "n\n"),
        ] {
            let root = root();
            let case = |now_ms| Case {
                published,
                answer,
                now_ms,
                ..Case::default()
            };
            assert_eq!(once(root.path(), case(1000)).installs, 0, "{name}");
            // Every outcome is remembered for the day.
            assert_eq!(once(root.path(), case(1001)).reads, 0, "{name}");
        }
    }

    #[trace("FR-023-AC-17")]
    #[test]
    fn versions_compare_by_their_leading_numbers() {
        assert!(newer("0.3.10", "0.3.9"));
        assert!(newer("1.0.0", "0.9.9"));
        assert!(!newer("0.3.5", "0.3.5"));
        assert!(!newer("0.3.5-rc.1", "0.3.5"));
        assert!(!newer("next", "0.3.5"));
    }
}
