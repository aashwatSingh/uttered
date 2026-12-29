//! Asks GitHub once a day whether there is a newer release. Nothing about the
//! person or the computer is sent, and nothing is downloaded.
use crate::model::{AppError, Result, UpdateInfo};
use std::path::Path;
use std::time::Duration;

const API: &str = "https://api.github.com/repos/aashwatSingh/uttered/releases/latest";
pub const PAGE: &str = "https://github.com/aashwatSingh/uttered/releases/latest";
const DAY_MS: u64 = 24 * 3_600_000;

pub fn check() -> Result<UpdateInfo> {
    let failed = |_| AppError::new("network", "Uttered could not ask GitHub for updates. Check your internet connection.");
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(15)))
        .http_status_as_error(false)
        .user_agent(crate::USER_AGENT)
        .tls_config(crate::tls())
        .build()
        .into();
    let mut r = agent.get(API).header("accept", "application/vnd.github+json").call().map_err(failed)?;
    let latest = match r.status().as_u16() {
        200 => {
            let v: serde_json::Value = r.body_mut().with_config().limit(1024 * 1024).read_json().map_err(failed)?;
            v["tag_name"].as_str().map(|t| t.trim_start_matches('v').to_string())
        }
        404 => None, // No release yet.
        403 | 429 => return Err(AppError::new("busy", "GitHub is busy. Try again in an hour.")),
        _ => return Err(AppError::new("network", "GitHub did not answer as expected. Try again later.")),
    };
    Ok(compare(env!("CARGO_PKG_VERSION"), latest))
}

fn compare(current: &str, latest: Option<String>) -> UpdateInfo {
    let newer = latest.as_deref().and_then(numbers).zip(numbers(current)).is_some_and(|(l, c)| l > c);
    // The address is ours, never the one in the answer.
    UpdateInfo { current: current.into(), latest, newer, url: PAGE.into() }
}

/// `1.2.3`; test versions such as `1.2.3-beta` are never offered.
fn numbers(v: &str) -> Option<[u32; 3]> {
    let mut parts = v.split('.').map(|p| p.parse().ok());
    let out = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(out)
}

/// True once a day. Remembers it in `stamp`, so restarts do not ask again.
pub fn is_due(stamp: &Path) -> bool {
    let now = crate::session::runner::unix_ms();
    let last = std::fs::read_to_string(stamp).ok().and_then(|s| s.trim().parse::<u64>().ok());
    if last.is_some_and(|l| l <= now && now - l < DAY_MS) {
        return false;
    }
    let _ = crate::files::write_atomic(stamp, now.to_string().as_bytes());
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_higher_finished_version_is_newer() {
        let newer = |v: &str| compare("0.9.10", Some(v.into())).newer;
        assert!(newer("0.10.0") && newer("1.0.0") && newer("0.9.11"));
        assert!(!newer("0.9.10") && !newer("0.9.9") && !newer("1.0.0-beta") && !newer("junk") && !newer("1.0"));
        assert!(!compare("0.1.0", None).newer);
    }

    /// Run by hand: `cargo test -p uttered-core real_github -- --ignored`.
    #[test]
    #[ignore = "uses the network"]
    fn real_github() {
        let info = check().unwrap();
        assert_eq!((info.current.as_str(), info.url.as_str()), (env!("CARGO_PKG_VERSION"), PAGE));
    }

    #[test]
    fn asks_once_a_day() {
        let dir = tempfile::tempdir().unwrap();
        let stamp = dir.path().join("t");
        assert!(is_due(&stamp));
        assert!(!is_due(&stamp));
        std::fs::write(&stamp, "5").unwrap();
        assert!(is_due(&stamp));
        std::fs::write(&stamp, u64::MAX.to_string()).unwrap();
        assert!(is_due(&stamp), "a clock that was wrong does not stop it for ever");
    }
}
