//! The offer of a newer published `ix-flow` before a command runs.

use std::io::{BufRead, IsTerminal, Write};
use std::os::unix::process::CommandExt;
use std::path::Path;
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

/// One invocation's view of the check: where it is remembered, what runs now
/// and how to reach the registry.
struct Offer<'a> {
    cache: &'a Path,
    now_ms: i64,
    current: &'a str,
    latest: &'a dyn Fn() -> Option<String>,
    install: &'a dyn Fn() -> Result<(), String>,
}

/// Offers a newer release to a person at a terminal running the npm
/// installation. An accepted update restarts the command on the new program.
/// Nothing here fails the command.
#[implements("FR-023-AC-17")]
pub(crate) fn offer(config_root: &Path, current: &str, err: &mut dyn Write) {
    let set = |name: &str| std::env::var_os(name).is_some_and(|v| !v.is_empty());
    let terminal = std::io::stdin().is_terminal() && std::io::stdout().is_terminal();
    if set("CI") || set("NO_UPDATE_NOTIFIER") || !terminal {
        return;
    }
    let Ok(program) = std::env::current_exe() else {
        return;
    };
    if detect_source(&program) != InstallSource::Npm {
        return;
    }
    let npm = |check| {
        let opts = SelfUpdateOpts {
            check,
            registry: None,
        };
        run_for_source(&CONFIG, &opts, InstallSource::Npm)
    };
    let offer = Offer {
        cache: &config_root.join("cache").join("update-check.json"),
        now_ms: chrono::Utc::now().timestamp_millis(),
        current,
        latest: &|| match npm(true).ok()?.action {
            Action::Checked { latest } => latest,
            _ => None,
        },
        install: &|| npm(false).map(|_| ()).map_err(|e| e.to_string()),
    };
    let Some(installed) = ask(&offer, &mut std::io::stdin().lock(), err) else {
        return;
    };
    // The running file was replaced, so the new one takes over the command.
    let failure = Command::new(&program)
        .args(std::env::args_os().skip(1))
        .env("IX_FLOW_VERSION", installed)
        .exec();
    let _ = writeln!(err, "could not restart after the update: {failure}");
}

/// The version installed, when one was offered, accepted and installed.
#[implements("FR-023-AC-17")]
fn ask(offer: &Offer<'_>, input: &mut dyn BufRead, err: &mut dyn Write) -> Option<String> {
    let mut checks: Map<String, Value> = std::fs::read_to_string(offer.cache)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    let previous = checks.get(PACKAGE);
    let checked = previous.and_then(|p| p.get("lastCheck")?.as_i64());
    if checked.is_some_and(|at| offer.now_ms.saturating_sub(at) < CHECK_INTERVAL_MS) {
        return None;
    }
    let found = (offer.latest)();
    // A failed check is remembered too, so it is not repeated on every command.
    let remembered = found.clone().unwrap_or_else(|| {
        previous
            .and_then(|p| p.get("latest")?.as_str())
            .unwrap_or_default()
            .to_owned()
    });
    checks.insert(
        PACKAGE.to_owned(),
        json!({ "lastCheck": offer.now_ms, "latest": remembered }),
    );
    // A cache that cannot be written only means the next command checks again.
    if let Some(parent) = offer.cache.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(offer.cache, Value::Object(checks).to_string());

    let latest = found.filter(|latest| newer(latest, offer.current))?;
    let _ = write!(
        err,
        "Update available: {PACKAGE} {} → {latest}. Update now? [Y/n] ",
        offer.current
    );
    let _ = err.flush();
    let mut answer = String::new();
    if input.read_line(&mut answer).unwrap_or(0) == 0
        || !matches!(answer.trim().to_lowercase().as_str(), "" | "y" | "yes")
    {
        return None;
    }
    match (offer.install)() {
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
    use std::cell::Cell;

    use ix_trace_rs::trace;

    use super::{ask, newer, Offer, CHECK_INTERVAL_MS};

    /// Asks once at `now_ms` with `answer` typed; returns what was installed,
    /// what was shown and how often the registry was read.
    fn once(
        cache: &std::path::Path,
        now_ms: i64,
        published: Option<&str>,
        answer: &str,
    ) -> (Option<String>, String, u32) {
        let reads = Cell::new(0);
        let offer = Offer {
            cache,
            now_ms,
            current: "1.2.3",
            latest: &|| {
                reads.set(reads.get() + 1);
                published.map(str::to_owned)
            },
            install: &|| Ok(()),
        };
        let mut shown = Vec::new();
        let installed = ask(&offer, &mut answer.as_bytes(), &mut shown);
        (
            installed,
            String::from_utf8_lossy(&shown).into(),
            reads.get(),
        )
    }

    #[trace("FR-023-AC-17")]
    #[test]
    fn a_newer_release_is_offered_once_a_day_and_installed_on_yes() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let cache = directory.path().join("cache/update-check.json");

        let (installed, shown, reads) = once(&cache, 1000, Some("1.3.0"), "\n");
        assert_eq!(installed.as_deref(), Some("1.3.0"));
        assert!(shown.contains("1.2.3 → 1.3.0. Update now? [Y/n]"));
        assert_eq!(reads, 1);

        let within = once(&cache, 999 + CHECK_INTERVAL_MS, Some("1.3.0"), "y\n");
        assert_eq!(within, (None, String::new(), 0));

        let after = once(&cache, 1000 + CHECK_INTERVAL_MS, Some("1.3.0"), "n\n");
        assert_eq!((after.0, after.2), (None, 1));
    }

    #[trace("FR-023-AC-17")]
    #[test]
    fn nothing_is_installed_without_a_newer_release_and_an_answer() {
        let directory = tempfile::tempdir().expect("temporary directory");
        for (name, published, answer) in [
            ("same", Some("1.2.3"), "y\n"),
            ("unreachable", None, "y\n"),
            ("closed-input", Some("2.0.0"), ""),
        ] {
            let cache = directory.path().join(name);
            assert_eq!(once(&cache, 1000, published, answer).0, None, "{name}");
            // Every outcome is remembered for the day.
            assert_eq!(once(&cache, 1001, published, answer).2, 0, "{name}");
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
