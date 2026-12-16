//! Last-session record shown on the dashboard ("Last session" fact) so the
//! launcher remembers the outcome of the most recent Play / Prepare Shaders /
//! NVIDIA profile run, including log-aware failure summaries.

use std::{
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

const SESSION_FILE: &str = "last-session.json";

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LastSession {
    /// "play", "shaders" or "profile".
    pub kind: String,
    pub message: String,
    pub failed: bool,
    /// Seconds since the Unix epoch when the run ended.
    pub finished_at: u64,
}

pub fn path(base: &Path) -> PathBuf {
    base.join(SESSION_FILE)
}

pub fn read(base: &Path) -> Option<LastSession> {
    let bytes = fs::read(path(base)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

pub fn write(base: &Path, kind: &str, message: &str, failed: bool) -> Result<()> {
    let record = LastSession {
        kind: kind.to_owned(),
        message: message.to_owned(),
        failed,
        finished_at: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs()),
    };
    let mut bytes = serde_json::to_vec_pretty(&record)?;
    bytes.push(b'\n');
    crate::settings::atomic_write(&path(base), &bytes).context("Saving the last session record")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn last_session_round_trips_and_tolerates_missing_or_bad_files() {
        let temp = tempfile::tempdir().unwrap();
        assert!(read(temp.path()).is_none());
        write(temp.path(), "play", "Play finished", false).unwrap();
        let record = read(temp.path()).unwrap();
        assert_eq!(record.kind, "play");
        assert_eq!(record.message, "Play finished");
        assert!(!record.failed);
        assert!(record.finished_at > 0);

        fs::write(path(temp.path()), b"not json").unwrap();
        assert!(read(temp.path()).is_none());
    }
}
