//! Bytes carried per access key this month, kept in a file so a restart
//! doesn't give anyone a fresh allowance.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};

#[derive(Default, Serialize, Deserialize)]
struct Counts {
    /// The month counted, as 2026-11.
    month: String,
    bytes: HashMap<String, u64>,
}

#[derive(Clone, Default)]
pub struct Usage(Arc<Mutex<Counts>>);

fn this_month() -> String {
    chrono::Utc::now().format("%Y-%m").to_string()
}

impl Usage {
    pub fn load(path: &Path) -> Self {
        let counts = std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Self(Arc::new(Mutex::new(counts)))
    }

    fn counts(&self) -> std::sync::MutexGuard<'_, Counts> {
        let mut counts = self.0.lock().unwrap();
        let month = this_month();
        if counts.month != month {
            *counts = Counts { month, bytes: HashMap::new() };
        }
        counts
    }

    pub fn used(&self, key: &str) -> u64 {
        self.counts().bytes.get(key).copied().unwrap_or(0)
    }

    /// Counts `bytes` against `key`; what it has used now.
    pub fn add(&self, key: &str, bytes: usize) -> u64 {
        let mut counts = self.counts();
        let used = counts.bytes.entry(key.to_owned()).or_default();
        *used += bytes as u64;
        *used
    }

    pub fn save(&self, path: &Path) {
        let bytes = serde_json::to_vec(&*self.counts()).expect("the counts serialize");
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let aside = path.with_extension("tmp");
        if std::fs::write(&aside, bytes).is_ok() {
            let _ = std::fs::rename(aside, path);
        }
    }
}

/// Writes the counts down every minute.
pub async fn keep(usage: Usage, path: PathBuf) {
    loop {
        tokio::time::sleep(Duration::from_secs(60)).await;
        usage.save(&path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_month_is_counted_per_key() {
        let usage = Usage::default();
        assert_eq!(usage.add("ana", 100), 100);
        assert_eq!(usage.add("ana", 50), 150);
        assert_eq!((usage.used("ana"), usage.used("bob")), (150, 0));
    }
}
