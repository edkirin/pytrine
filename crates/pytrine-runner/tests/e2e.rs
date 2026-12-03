//! End-to-end: runs real pytest with the plugin.
//!
//! Needs a Python with pytest: `PYTRINE_TEST_PYTHON=/path/to/python cargo test`.
//! Skipped (passes trivially) when the variable is not set.

use std::path::PathBuf;

use pytrine_runner::{RunMessage, RunModel, RunRequest, RunState, TestStatus, start};

fn python() -> Option<PathBuf> {
    std::env::var_os("PYTRINE_TEST_PYTHON").map(PathBuf::from)
}

#[test]
fn streams_results_from_pytest() {
    let Some(python) = python() else {
        eprintln!("PYTRINE_TEST_PYTHON not set; skipping");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("tests")).unwrap();
    std::fs::write(
        dir.path().join("tests/test_sample.py"),
        r#"
import pytest

def test_ok():
    print("out")

def test_bad():
    assert 1 == 2

@pytest.mark.parametrize("x", [1, 2])
def test_p(x):
    assert x == 1

@pytest.mark.skip
def test_skip():
    pass

@pytest.fixture
def boom():
    raise RuntimeError("x")

def test_err(boom):
    pass

class TestK:
    @pytest.mark.xfail
    def test_xf(self):
        assert False
"#,
    )
    .unwrap();

    let handle = start(&RunRequest {
        python,
        cwd: dir.path().to_path_buf(),
        args: vec![],
        env: vec![],
    })
    .unwrap();

    let mut model = RunModel::new();
    let mut output = Vec::new();
    loop {
        match handle.messages.recv_blocking().unwrap() {
            RunMessage::Output(bytes) => output.extend(bytes),
            RunMessage::Event(event) => model.apply(event),
            RunMessage::ProtocolError(err) => panic!("protocol error: {err}"),
            RunMessage::Exited(code) => {
                model.finish(code);
                break;
            }
        }
    }
    let output = String::from_utf8_lossy(&output);
    assert!(output.contains("test_sample.py"), "{output}");
    assert_eq!(model.state, RunState::Finished { exit_code: Some(1) });
    assert_eq!(model.exitstatus, Some(1));

    let status = |id: &str| {
        model
            .node(model.find(id).unwrap_or_else(|| panic!("{id}")))
            .status
    };
    assert_eq!(status("tests/test_sample.py::test_ok"), TestStatus::Passed);
    assert_eq!(status("tests/test_sample.py::test_bad"), TestStatus::Failed);
    assert_eq!(
        status("tests/test_sample.py::test_p[1]"),
        TestStatus::Passed
    );
    assert_eq!(
        status("tests/test_sample.py::test_p[2]"),
        TestStatus::Failed
    );
    assert_eq!(
        status("tests/test_sample.py::test_skip"),
        TestStatus::Skipped
    );
    assert_eq!(status("tests/test_sample.py::test_err"), TestStatus::Error);
    assert_eq!(
        status("tests/test_sample.py::TestK::test_xf"),
        TestStatus::XFailed
    );

    let ok = model.node(model.find("tests/test_sample.py::test_ok").unwrap());
    assert_eq!(ok.report.as_ref().unwrap().stdout, "out\n");
    assert_eq!(ok.location.as_ref().unwrap().1, 3);
    let bad = model.node(model.find("tests/test_sample.py::test_bad").unwrap());
    let report = bad.report.as_ref().unwrap();
    assert!(
        report.longrepr.contains("assert 1 == 2"),
        "{}",
        report.longrepr
    );
    assert_eq!(report.crash_line, Some(8));

    assert_eq!(model.counts().total(), 7);
    assert_eq!(model.failed_nodeids().len(), 3);
    assert_eq!(
        model.rootdir.as_deref().map(|p| p.canonicalize().unwrap()),
        Some(dir.path().canonicalize().unwrap())
    );
}

#[test]
fn stop_interrupts_the_run() {
    let Some(python) = python() else { return };
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("test_slow.py"),
        "import time\n\ndef test_a():\n    pass\n\ndef test_slow():\n    time.sleep(30)\n",
    )
    .unwrap();
    let handle = start(&RunRequest {
        python,
        cwd: dir.path().to_path_buf(),
        args: vec![],
        env: vec![],
    })
    .unwrap();
    let started = std::time::Instant::now();
    let mut model = RunModel::new();
    loop {
        match handle.messages.recv_blocking().unwrap() {
            RunMessage::Event(event) => {
                let slow_started = matches!(&event, pytrine_runner::Event::TestStarted { nodeid } if nodeid.ends_with("test_slow"));
                model.apply(event);
                if slow_started {
                    handle.stop();
                }
            }
            RunMessage::Exited(code) => {
                model.finish(code);
                break;
            }
            _ => {}
        }
    }
    assert!(started.elapsed().as_secs() < 20);
    assert_eq!(
        model
            .node(model.find("test_slow.py::test_a").unwrap())
            .status,
        TestStatus::Passed
    );
}

/// With pytest-xdist the controller reports for its workers. Skipped when
/// the test Python has no xdist.
#[test]
fn reports_through_xdist_workers() {
    let Some(python) = python() else {
        eprintln!("PYTRINE_TEST_PYTHON not set; skipping");
        return;
    };
    let has_xdist = std::process::Command::new(&python)
        .args(["-c", "import xdist"])
        .status()
        .is_ok_and(|s| s.success());
    if !has_xdist {
        eprintln!("pytest-xdist not installed; skipping");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("test_par.py"),
        r#"
import pytest

@pytest.mark.parametrize("i", range(6))
def test_p(i):
    assert i != 4
"#,
    )
    .unwrap();
    let handle = start(&RunRequest {
        python,
        cwd: dir.path().to_path_buf(),
        args: pytrine_runner::Workers::Count(2).args().into(),
        env: vec![],
    })
    .unwrap();
    let mut model = RunModel::new();
    loop {
        match handle.messages.recv_blocking().unwrap() {
            RunMessage::Event(event) => model.apply(event),
            RunMessage::ProtocolError(err) => panic!("protocol error: {err}"),
            RunMessage::Exited(code) => {
                model.finish(code);
                break;
            }
            RunMessage::Output(_) => {}
        }
    }
    let counts = model.counts();
    assert_eq!(counts.total(), 6);
    assert_eq!(counts.get(TestStatus::Failed), 1);
    assert_eq!(counts.get(TestStatus::Passed), 5);
    assert!(model.running_nodes().is_empty());
}
