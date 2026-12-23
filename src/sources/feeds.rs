//! Feeds: any tool can put agents on the screen by writing a small JSON file (see docs/API.md).

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::signals::{millis, SETTLED};
use crate::json::{self, JsonVal};
use crate::model::{norm_epoch_s, AgentRecord};

const MAX_FEED_BYTES: u64 = 2 * 1024 * 1024;
const MAX_FEED_AGENTS: usize = 200;

struct Seen {
    changed: Option<SystemTime>,
    len: u64,
    /// It was read long enough after its last change, so the same time means the same file.
    settled: bool,
    agents: Vec<AgentRecord>,
}

/// Reads feed files, and reads one again only after it changed.
#[derive(Default)]
pub struct FeedReader {
    files: HashMap<PathBuf, Seen>,
}

impl FeedReader {
    pub fn read_all(
        &mut self,
        folder: &Path,
        extra: Option<&Path>,
        host_id: &str,
        host_label: &str,
        now_s: u64,
    ) -> Vec<AgentRecord> {
        let mut paths: Vec<PathBuf> = fs::read_dir(folder)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "json"))
            .collect();
        paths.sort();
        paths.extend(extra.map(Path::to_path_buf));

        let now = SystemTime::now();
        let mut fresh = HashMap::new();
        let mut out = Vec::new();
        for path in paths {
            let Ok(meta) = fs::metadata(&path) else {
                continue;
            };
            let changed = meta.modified().ok();
            let known = self
                .files
                .remove(&path)
                .filter(|s| s.settled && s.changed == changed && s.len == meta.len());
            let seen = known.unwrap_or_else(|| Seen {
                changed,
                len: meta.len(),
                settled: changed
                    .and_then(|t| now.duration_since(t).ok())
                    .is_some_and(|age| age > SETTLED),
                agents: if meta.len() <= MAX_FEED_BYTES {
                    read_feed(&path, changed, host_id, host_label, now_s)
                } else {
                    Vec::new()
                },
            });
            out.extend(seen.agents.iter().cloned());
            fresh.insert(path, seen);
        }
        self.files = fresh;
        out
    }
}

fn read_feed(
    path: &Path,
    changed: Option<SystemTime>,
    host_id: &str,
    host_label: &str,
    now_s: u64,
) -> Vec<AgentRecord> {
    let Some(feed) = fs::read_to_string(path)
        .ok()
        .and_then(|raw| json::parse(&raw).ok())
    else {
        return Vec::new();
    };
    // An agent without a time of its own is as old as the feed.
    let written_s = ["updated_s", "updated"]
        .iter()
        .find_map(|key| feed.get(key).and_then(JsonVal::as_u64).filter(|&x| x > 0))
        .map(norm_epoch_s)
        .or(changed.map(|t| millis(t) / 1000).filter(|&s| s > 0))
        .unwrap_or(now_s);
    feed.get("agents")
        .and_then(JsonVal::as_arr)
        .unwrap_or_default()
        .iter()
        .take(MAX_FEED_AGENTS)
        .filter_map(|item| AgentRecord::from_json(item, host_id, host_label, written_s))
        .map(|mut rec| {
            if rec.source == "mesh" {
                rec.source = "feed".to_string();
            }
            rec
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AgentActivity, AgentState, Why};
    use crate::prove::TempFolder;
    use std::time::Duration;

    #[test]
    fn a_feed_is_as_old_as_its_file_and_is_read_again_only_after_a_change() {
        let home = TempFolder::new("feeds");
        let path = home.path().join("jobs.json");
        fs::write(
            &path,
            r#"{"agents":[{"id":"job-1","name":"CI Watcher","state":"working","line":"Running pytest","runs":35}]}"#,
        )
        .unwrap();
        let mut feeds = FeedReader::default();
        let empty = home.path().join("feeds");
        let recs = feeds.read_all(&empty, Some(&path), "box-a", "Box A", 1_797_700_000);
        assert_eq!(recs.len(), 1);
        assert_eq!(recs[0].name, "CI Watcher");
        assert_eq!(recs[0].tier(), 3);
        assert_eq!(recs[0].activity, AgentActivity::Run);
        assert_eq!(recs[0].source, "feed");
        assert_ne!(recs[0].updated_s, 1_797_700_000);

        // Same time and length: the old content is still used, so the file was not opened again. Only right after a change
        // it is, because a second change can come within the same tick of the clock.
        let first = fs::read_to_string(&path).unwrap();
        for (age_s, expected) in [(0, "Not Read!!"), (10, "CI Watcher")] {
            let changed = SystemTime::now() - Duration::from_secs(age_s);
            let mut write = |text: &str, now_s| {
                fs::write(&path, text).unwrap();
                let file = fs::File::options().write(true).open(&path).unwrap();
                file.set_modified(changed).unwrap();
                feeds.read_all(&empty, Some(&path), "box-a", "Box A", now_s)
            };
            write(&first, 1_797_700_002);
            let recs = write(&first.replace("CI Watcher", "Not Read!!"), 1_797_700_003);
            assert_eq!(recs[0].name, expected, "changed {age_s} s ago");
        }

        fs::write(&path, r#"{"agents":[{"id":"job-1","name":"Next"}]}"#).unwrap();
        let recs = feeds.read_all(&empty, Some(&path), "box-a", "Box A", 1_797_700_006);
        assert_eq!(recs[0].name, "Next");
    }

    #[test]
    fn a_feed_may_give_a_link_and_a_command_but_not_any_link() {
        let folder = TempFolder::new("feed-links");
        fs::write(
            folder.path().join("a.json"),
            r#"{"agents":[
                {"id":"1","state":"needs","why":"question","open_url":"https://ci.example.com/run/1","open_cmd":"ci logs 1"},
                {"id":"2","open":{"kind":"t3","env":"env-1","thread":"thread-9"}},
                {"id":"3","open_url":"file:///etc/passwd","open_cmd":"one\ntwo"},
                {"id":"4","open":{"kind":"other","env":"a","thread":"b"}},
                {"id":"5","open":{"kind":"t3","env":"../b","thread":"b"}},
                {"no":"id"}
            ]}"#,
        )
        .unwrap();
        let recs =
            FeedReader::default().read_all(folder.path(), None, "box-a", "Box A", 1_797_700_000);
        let links: Vec<&str> = recs.iter().map(|r| r.open_url.as_str()).collect();
        assert_eq!(
            links,
            [
                "https://ci.example.com/run/1",
                "t3code://threads/env-1/thread-9",
                "",
                "",
                ""
            ]
        );
        assert_eq!(
            (recs[0].state, recs[0].why),
            (AgentState::Needs, Some(Why::Question))
        );
        assert_eq!(recs[0].open_cmd, "ci logs 1");
        assert_eq!(
            recs[2].open_cmd, "",
            "a second line would run by itself when pasted"
        );
    }
}
