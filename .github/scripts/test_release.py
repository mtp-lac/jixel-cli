import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
from types import SimpleNamespace
import unittest

import yaml


WORKFLOW = Path(__file__).resolve().parents[1] / "workflows" / "release.yml"


class PublishCrateTests(unittest.TestCase):
    def setUp(self):
        workflow = yaml.safe_load(WORKFLOW.read_text(encoding="utf-8"))
        self.assertTrue("publish-crate" in workflow["jobs"], "Release workflow must publish crates")
        self.job = workflow["jobs"]["publish-crate"]

    def step(self, name):
        return next(step for step in self.job["steps"] if step.get("name") == name)

    def eligible(self, channel, action, prepare, release, cancelled=False):
        condition = self.job["if"].strip().removeprefix("${{").removesuffix("}}")
        # GitHub implicitly requires success() unless a status function is present.
        if not re.search(r"\b(always|cancelled|failure|success)\(", condition):
            if prepare != "success" or release != "success":
                return False
        condition = condition.replace("&&", " and ").replace("||", " or ")
        condition = re.sub(r"!(?!=)", " not ", condition)
        needs = SimpleNamespace(
            prepare=SimpleNamespace(
                result=prepare, outputs=SimpleNamespace(channel=channel, action=action)
            ),
            release=SimpleNamespace(result=release),
        )
        return bool(eval(f"({condition})", {"__builtins__": {}}, {
            "needs": needs, "always": lambda: True,
            "cancelled": lambda: cancelled,
            "success": lambda: prepare == release == "success",
        }))

    def test_new_stable_and_existing_release_recovery(self):
        self.assertTrue(self.eligible("stable", "release", "success", "success"))
        self.assertTrue(self.eligible("stable", "skip", "success", "skipped"))

    def test_nightly_failed_and_cancelled_runs_do_not_publish(self):
        for channel, action, prepare, release, cancelled in [
            ("nightly", "release", "success", "success", False),
            ("stable", "release", "failure", "skipped", False),
            ("stable", "release", "success", "failure", False),
            ("stable", "release", "success", "skipped", False),
            ("stable", "skip", "success", "skipped", True),
        ]:
            with self.subTest(channel=channel, action=action, release=release):
                self.assertFalse(self.eligible(channel, action, prepare, release, cancelled))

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
