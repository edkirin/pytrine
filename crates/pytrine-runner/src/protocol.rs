//! JSON-lines events sent by `python/pytrine_plugin.py`.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    Passed,
    Failed,
    Error,
    Skipped,
    Xfailed,
    Xpassed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CollectedItem {
    pub nodeid: String,
    /// Path relative to the rootdir.
    pub path: String,
    /// Zero-based line of the test definition.
    pub line: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TestReport {
    pub nodeid: String,
    pub outcome: Outcome,
    /// Seconds, summed over setup, call and teardown.
    pub duration: f64,
    pub path: String,
    pub line: Option<usize>,
    #[serde(default)]
    pub stdout: String,
    #[serde(default)]
    pub stderr: String,
    #[serde(default)]
    pub log: String,
    /// Failure traceback, or skip reason.
    #[serde(default)]
    pub longrepr: String,
    /// Absolute path of the line that raised.
    pub crash_path: Option<String>,
    /// One-based line number that raised.
    pub crash_line: Option<usize>,
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    SessionStarted {
        rootdir: PathBuf,
        pytest_version: String,
        python_version: String,
    },
    CollectError {
        nodeid: String,
        longrepr: String,
    },
    Collected {
        items: Vec<CollectedItem>,
    },
    TestStarted {
        nodeid: String,
    },
    TestFinished(Box<TestReport>),
    SessionFinished {
        exitstatus: i32,
    },
}

pub fn parse_event(line: &str) -> serde_json::Result<Event> {
    serde_json::from_str(line)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_events() {
        let e = parse_event(r#"{"event":"test_started","nodeid":"a.py::t"}"#).unwrap();
        assert_eq!(
            e,
            Event::TestStarted {
                nodeid: "a.py::t".into()
            }
        );

        let e = parse_event(
            r#"{"event":"test_finished","nodeid":"a.py::t","outcome":"failed","duration":0.5,
                "path":"a.py","line":3,"stdout":"x","stderr":"","log":"","longrepr":"boom",
                "crash_path":"/p/a.py","crash_line":5,"message":"AssertionError"}"#,
        )
        .unwrap();
        let Event::TestFinished(r) = e else { panic!() };
        assert_eq!(r.outcome, Outcome::Failed);
        assert_eq!(r.crash_line, Some(5));

        let e = parse_event(r#"{"event":"session_finished","exitstatus":1}"#).unwrap();
        assert_eq!(e, Event::SessionFinished { exitstatus: 1 });
    }
}
