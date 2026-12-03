"""Pytrine pytest plugin.

Streams test events to Pytrine as JSON lines over a loopback TCP socket.
Loaded with ``-p pytrine_plugin``; the port comes from ``PYTRINE_PORT``.
Without that variable the plugin does nothing.

Supports Python 3.8+ and pytest 7+.
"""

import json
import os
import socket
import sys
import time

import pytest

_PROTOCOL_VERSION = 1


class _Reporter:
    def __init__(self, config, port):
        self.config = config
        self.sock = socket.create_connection(("127.0.0.1", port))
        self.reports = {}  # nodeid -> list of reports (setup/call/teardown)
        self.started = {}  # nodeid -> start time
        self.xdist_collected = False

    def send(self, event, **data):
        data["event"] = event
        line = json.dumps(data, default=str) + "\n"
        try:
            self.sock.sendall(line.encode("utf-8", "replace"))
        except OSError:
            pass

    def close(self):
        try:
            self.sock.close()
        except OSError:
            pass

    # -- hooks -------------------------------------------------------------

    def pytest_sessionstart(self, session):
        self.send(
            "session_started",
            protocol=_PROTOCOL_VERSION,
            rootdir=str(self.config.rootpath),
            pytest_version=pytest.__version__,
            python_version=sys.version.split()[0],
        )

    def pytest_collectreport(self, report):
        if report.failed:
            self.send(
                "collect_error",
                nodeid=report.nodeid,
                longrepr=_longrepr_text(report),
            )

    def pytest_collection_finish(self, session):
        items = []
        for item in session.items:
            path, lineno, _domain = item.location
            items.append({"nodeid": item.nodeid, "path": path, "line": lineno})
        self.send("collected", items=items)

    @pytest.hookimpl(optionalhook=True)
    def pytest_xdist_node_collection_finished(self, node, ids):
        # With xdist the controller does not collect; every worker reports the
        # same ids, so the first report is enough. Locations come later.
        if self.xdist_collected:
            return
        self.xdist_collected = True
        items = [{"nodeid": i, "path": i.split("::")[0], "line": None} for i in ids]
        self.send("collected", items=items)

    def pytest_runtest_logstart(self, nodeid, location):
        self.started[nodeid] = time.time()
        self.reports[nodeid] = []
        self.send("test_started", nodeid=nodeid)

    def pytest_runtest_logreport(self, report):
        self.reports.setdefault(report.nodeid, []).append(report)

    def pytest_runtest_logfinish(self, nodeid, location):
        reports = self.reports.pop(nodeid, [])
        self.started.pop(nodeid, None)
        outcome, failed_report = _outcome(reports)
        data = {
            "nodeid": nodeid,
            "outcome": outcome,
            "duration": sum(getattr(r, "duration", 0.0) for r in reports),
            "path": location[0],
            "line": location[1],
            "stdout": "",
            "stderr": "",
            "log": "",
            "longrepr": "",
        }
        # Captured output is cumulative across phases; the last report has all.
        if reports:
            last = reports[-1]
            data["stdout"] = getattr(last, "capstdout", "") or ""
            data["stderr"] = getattr(last, "capstderr", "") or ""
            data["log"] = getattr(last, "caplog", "") or ""
        if failed_report is not None:
            data["longrepr"] = _longrepr_text(failed_report)
            crash = _crash_location(failed_report)
            if crash:
                data["crash_path"], data["crash_line"], data["message"] = crash
        else:
            for r in reports:
                if r.skipped:
                    data["longrepr"] = _skip_reason(r)
                    break
        self.send("test_finished", **data)

    def pytest_sessionfinish(self, session, exitstatus):
        self.send("session_finished", exitstatus=int(exitstatus))


def _outcome(reports):
    """Combines setup/call/teardown reports into one outcome.

    Returns (outcome, report_with_failure_or_None).
    """
    outcome = "passed"
    failed = None
    for r in reports:
        wasxfail = hasattr(r, "wasxfail")
        if r.when == "call":
            if r.passed:
                outcome = "xpassed" if wasxfail else "passed"
            elif r.skipped:
                outcome = "xfailed" if wasxfail else "skipped"
            elif r.failed:
                outcome = "failed"
                failed = r
        else:
            if r.failed:
                # Failure in setup/teardown is an error, unless call already failed.
                if outcome != "failed":
                    outcome = "error"
                    failed = r
            elif r.skipped and r.when == "setup":
                outcome = "xfailed" if wasxfail else "skipped"
    return outcome, failed


def _longrepr_text(report):
    try:
        return report.longreprtext or ""
    except Exception:  # pragma: no cover - defensive
        return str(getattr(report, "longrepr", ""))


def _skip_reason(report):
    longrepr = getattr(report, "longrepr", None)
    if isinstance(longrepr, tuple) and len(longrepr) == 3:
        return str(longrepr[2])
    return _longrepr_text(report)


def _crash_location(report):
    crash = getattr(getattr(report, "longrepr", None), "reprcrash", None)
    if crash is None:
        return None
    return str(crash.path), int(crash.lineno), str(crash.message)


_reporter = None


def pytest_configure(config):
    global _reporter
    port = os.environ.get("PYTRINE_PORT")
    # xdist workers report through the controller; only the controller sends.
    if not port or hasattr(config, "workerinput"):
        return
    try:
        _reporter = _Reporter(config, int(port))
    except (OSError, ValueError) as exc:
        sys.stderr.write("pytrine: cannot connect to Pytrine: %s\n" % exc)
        return
    config.pluginmanager.register(_reporter, "pytrine_reporter")


def pytest_unconfigure(config):
    global _reporter
    if _reporter is not None:
        _reporter.close()
        _reporter = None
