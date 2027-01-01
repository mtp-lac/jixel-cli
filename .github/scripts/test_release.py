import os
from fnmatch import fnmatch
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import tarfile
from types import SimpleNamespace
import unittest
import zipfile

import yaml


WORKFLOW = Path(__file__).resolve().parents[1] / "workflows" / "release.yml"


class ReleaseBuildTests(unittest.TestCase):
    def setUp(self):
        self.jobs = yaml.safe_load(WORKFLOW.read_text(encoding="utf-8"))["jobs"]
        self.build = self.jobs["build"]
        self.platforms = self.build["strategy"]["matrix"]["include"]

    def test_native_windows_and_linux_builds_gate_the_release(self):
        self.assertEqual(
            {(p["platform"], p["target"]) for p in self.platforms},
            {("windows-x86_64", "x86_64-pc-windows-msvc"),
             ("linux-x86_64", "x86_64-unknown-linux-gnu")},
        )
        self.assertEqual(self.build["runs-on"], "${{ matrix.os }}")
        self.assertEqual(self.build["defaults"]["run"]["shell"], "pwsh")
        self.assertIn("build", self.jobs["release"]["needs"])
        for platform in self.platforms:
            with self.subTest(platform=platform["platform"]):
                expected_os = "windows-" if platform["platform"].startswith("windows-") else "ubuntu-"
                self.assertTrue(platform["os"].startswith(expected_os))

    def run_packaging(self, directory, platform, channel):
        step = next(s for s in self.build["steps"] if s.get("name") == "Package executable")
        # Exercise each platform branch even when these checks run on one OS.
        script = step["run"].replace("$IsWindows", "$true" if platform.startswith("windows-") else "$false")
        return subprocess.run(
            ["pwsh", "-NoProfile", "-NonInteractive", "-Command",
             "$ErrorActionPreference = 'Stop'\n" + script],
            cwd=directory, capture_output=True, text=True, timeout=30,
            env={**os.environ, "VERSION": "0.6.0", "CHANNEL": channel, "PLATFORM": platform},
        )

    def test_stable_and_nightly_archives_reach_the_release(self):
        upload = next(s["with"] for s in self.build["steps"]
                      if s.get("uses", "").startswith("actions/upload-artifact@"))
        download = next(s["with"] for s in self.jobs["release"]["steps"]
                        if s.get("uses", "").startswith("actions/download-artifact@"))
        publish = next(s["with"] for s in self.jobs["release"]["steps"]
                       if s.get("uses", "").startswith("softprops/action-gh-release@"))
        self.assertTrue(download["merge-multiple"])
        self.assertNotIn("name", download)
        self.assertEqual(upload["if-no-files-found"], "error")
        artifact_names = set()
        for platform in self.platforms:
            name = platform["platform"]
            artifact_name = upload["name"].replace("${{ matrix.platform }}", name)
            self.assertNotIn(artifact_name, artifact_names)
            artifact_names.add(artifact_name)
            self.assertTrue(fnmatch(artifact_name, download["pattern"]))
            for channel in ("stable", "nightly"):
                with self.subTest(platform=name, channel=channel), tempfile.TemporaryDirectory() as directory:
                    root = Path(directory)
                    binary = root / "target" / "release" / platform["executable"]
                    binary.parent.mkdir(parents=True)
                    binary.write_bytes(b"synthetic CLI binary\n")
                    binary.chmod(0o755)
                    result = self.run_packaging(root, name, channel)
                    self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
                    suffix = "-nightly" if channel == "nightly" else ""
                    extension = "zip" if name.startswith("windows-") else "tar.gz"
                    archive = root / f"jixel-cli-jxl-0.6.0{suffix}-{name}.{extension}"
                    self.assertTrue(archive.is_file(), list(root.iterdir()))
                    self.assertTrue(fnmatch(archive.name, upload["path"].replace("${{ matrix.platform }}", name)))
                    self.assertTrue(any(fnmatch(f"./release/{archive.name}", pattern)
                                        for pattern in publish["files"].splitlines()))
                    if extension == "zip":
                        with zipfile.ZipFile(archive) as package:
                            self.assertEqual(package.namelist(), [binary.name])
                            self.assertEqual(package.read(binary.name), binary.read_bytes())
                    else:
                        with tarfile.open(archive) as package:
                            self.assertEqual(package.getnames(), [binary.name])
                            self.assertEqual(package.extractfile(binary.name).read(), binary.read_bytes())
                            if os.name != "nt":
                                self.assertEqual(package.getmember(binary.name).mode & 0o111, 0o111)

    def test_packaging_rejects_a_missing_binary(self):
        for platform in self.platforms:
            with self.subTest(platform=platform["platform"]), tempfile.TemporaryDirectory() as directory:
                result = self.run_packaging(directory, platform["platform"], "stable")
                self.assertNotEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_validation_uses_a_single_build_per_platform(self):
        pr_jobs = yaml.safe_load(WORKFLOW.with_name("test.yml").read_text(encoding="utf-8"))["jobs"]
        for name, job in (("Release", self.build), ("Tests", pr_jobs["test"])):
            with self.subTest(workflow=name):
                scripts = "\n".join(step.get("run", "") for step in job["steps"])
                compiles = re.findall(r"(?m)^\s*cargo (?:build|test|run)\b[^\n]*", scripts)
                self.assertEqual(len(compiles), 1, compiles)
                self.assertIn("cargo build --release --bins --tests --example verify", compiles[0])
                self.assertIn("--message-format=json-render-diagnostics", compiles[0])
                self.assertIn(".github/scripts/run-rust-tests.ps1", scripts)
                self.assertIn("./target/release/examples/verify$extension", scripts)


class PublishCrateTests(unittest.TestCase):
    def setUp(self):
        workflow = yaml.safe_load(WORKFLOW.read_text(encoding="utf-8"))
        self.assertTrue("publish-crate" in workflow["jobs"], "Release workflow must publish crates")
        self.workflow = workflow
        self.job = workflow["jobs"]["publish-crate"]

    def step(self, name):
        return next(step for step in self.job["steps"] if step.get("name") == name)

    def eligible(self, channel, prepare, release, cancelled=False, event="workflow_dispatch"):
        condition = self.job["if"].strip().removeprefix("${{").removesuffix("}}")
        # GitHub implicitly requires success() unless a status function is present.
        if not re.search(r"\b(always|cancelled|failure|success)\(", condition):
            if prepare != "success" or release != "success":
                return False
        condition = condition.replace("&&", " and ").replace("||", " or ")
        condition = re.sub(r"!(?!=)", " not ", condition)
        needs = SimpleNamespace(
            prepare=SimpleNamespace(
                result=prepare, outputs=SimpleNamespace(channel=channel)
            ),
            release=SimpleNamespace(result=release),
        )
        return bool(eval(f"({condition})", {"__builtins__": {}}, {
            "github": SimpleNamespace(event_name=event), "needs": needs, "always": lambda: True,
            "cancelled": lambda: cancelled,
            "success": lambda: prepare == release == "success",
        }))

    def test_only_manual_stable_can_publish(self):
        self.assertTrue(self.eligible("stable", "success", "success"))
        for channel in ("nightly", "stable"):
            self.assertFalse(self.eligible(channel, "success", "success", event="schedule"))

    def test_schedule_always_selects_nightly(self):
        triggers = self.workflow.get("on", self.workflow.get(True))  # PyYAML reads the unquoted key on as True.
        self.assertEqual(triggers["schedule"], [{"cron": "30 0 * * *"}])
        steps = self.workflow["jobs"]["prepare"]["steps"]
        script = next(s["run"] for s in steps if s.get("id") == "prepare")
        routing = script.split("VERSION=$(python", 1)[0]
        for event, requested, expected in [("schedule", "stable", "nightly"),
                                           ("workflow_dispatch", "stable", "stable"),
                                           ("workflow_dispatch", "nightly", "nightly")]:
            result = self.run_shell(routing + 'echo "$CHANNEL"', EVENT_NAME=event,
                                    REQUESTED_CHANNEL=requested)
            self.assertEqual(result.stdout.strip(), expected, result.stderr)

    def test_nightly_failed_and_cancelled_runs_do_not_publish(self):
        for channel, prepare, release, cancelled in [
            ("nightly", "success", "success", False),
            ("stable", "failure", "skipped", False),
            ("stable", "success", "failure", False),
            ("stable", "success", "skipped", False),
            ("stable", "success", "success", True),
        ]:
            with self.subTest(channel=channel, release=release):
                self.assertFalse(self.eligible(channel, prepare, release, cancelled))

    def test_publishes_the_release_tag(self):
        checkout = next(s for s in self.job["steps"] if s.get("uses", "").startswith("actions/checkout@"))
        self.assertEqual(checkout["with"]["ref"], "refs/tags/v${{ needs.prepare.outputs.version }}")
        self.assertIn("--expected", self.step("Check package and library versions")["run"])

    def run_shell(self, script, **environment):
        bash = shutil.which("bash")
        self.assertIsNotNone(bash, "Git Bash or bash is required")
        return subprocess.run(
            [bash, "-c", script], capture_output=True, text=True,
            env={**os.environ, **environment}, timeout=10,
        )

    def test_registry_responses(self):
        script = self.step("Check whether the crate version is published")["run"]
        mock = 'curl() { printf "%s" "$MOCK_HTTP"; return "$MOCK_EXIT"; }\n'
        self.assertIn("--user-agent", script)
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory) / "output"
            for status, transport, expected in [
                ("200", "0", "published=true"),
                ("404", "0", "published=false"),
                ("403", "0", None),
                ("500", "0", None),
                ("000", "7", None),
            ]:
                with self.subTest(status=status):
                    output.write_text("")
                    result = self.run_shell(
                        mock + script, VERSION="0.5.16", GITHUB_REPOSITORY="mtp-lac/jixel-cli",
                        GITHUB_OUTPUT=output.as_posix(), MOCK_HTTP=status, MOCK_EXIT=transport,
                    )
                    self.assertEqual(result.returncode == 0, expected is not None, result.stderr)
                    self.assertEqual(output.read_text().strip(), expected or "")

    def test_publish_requires_token_and_skips_existing_versions(self):
        publish = self.step("Publish crate")
        self.assertEqual(publish["if"], "steps.registry.outputs.published == 'false'")
        self.assertEqual(publish["env"]["CARGO_REGISTRY_TOKEN"], "${{ secrets.CARGO_REGISTRY_TOKEN }}")
        mock = 'cargo() { printf "%s\\n" "$*" >> "$MOCK_CALLS"; }\n'
        with tempfile.TemporaryDirectory() as directory:
            calls = Path(directory) / "calls"
            for token in ("", "synthetic-test-token"):
                with self.subTest(token_configured=bool(token)):
                    calls.write_text("")
                    result = self.run_shell(
                        mock + publish["run"], CARGO_REGISTRY_TOKEN=token,
                        MOCK_CALLS=calls.as_posix(),
                    )
                    self.assertEqual(result.returncode == 0, bool(token), result.stderr)
                    self.assertEqual(calls.read_text().splitlines(),
                                     ["generate-lockfile", "publish --locked"] if token else [])


if __name__ == "__main__":
    unittest.main()
