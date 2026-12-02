import json
import shutil
import io
import os
import re
import xml.etree.ElementTree as ET
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch
from pathlib import Path

import yaml


ROOT = Path(__file__).resolve().parents[2]
COMPOSE_RELEASE_NOTES = ROOT / ".github" / "scripts" / "compose_release_notes.py"


def load_workflow(name: str) -> dict:
    with (ROOT / ".github" / "workflows" / name).open(encoding="utf-8") as stream:
        return yaml.load(stream, Loader=yaml.BaseLoader)


class ReleaseWorkflowSplitTest(unittest.TestCase):
    def test_release_tag_uses_hosted_runners_with_explicit_manual_opt_in(self) -> None:
        ci_workflow = load_workflow("ci.yml")
        dispatch_input = ci_workflow["on"]["workflow_dispatch"]["inputs"][
            "use_self_hosted"
        ]
        self.assertEqual(dispatch_input["type"], "boolean")
        self.assertEqual(dispatch_input["default"], "false")

        expected_forwarding = (
            "${{ github.event_name == 'workflow_dispatch' && inputs.use_self_hosted }}"
        )
        self.assertEqual(
            ci_workflow["jobs"]["build-windows"]["with"]["use_self_hosted"],
            expected_forwarding,
        )
        for job in ("build-windows",):
            forwarding = ci_workflow["jobs"][job]["with"]["use_self_hosted"]
            for event, opt_in, expected in (
                ("push", False, False),
                ("push", True, False),
                ("workflow_dispatch", False, False),
                ("workflow_dispatch", True, True),
            ):
                with self.subTest(job=job, event=event, opt_in=opt_in):
                    expression = forwarding.removeprefix("${{").removesuffix("}}")
                    expression = expression.replace("github.event_name", repr(event))
                    expression = expression.replace("inputs.use_self_hosted", repr(opt_in))
                    expression = expression.replace("&&", "and").replace("||", "or")
                    self.assertEqual(eval(expression.strip(), {"__builtins__": {}}), expected)

        validation_workflow = load_workflow("validate-windows.yml")
        validation_input = validation_workflow["on"]["workflow_dispatch"]["inputs"][
            "use_self_hosted"
        ]
        self.assertEqual(validation_input["default"], "false")
        self.assertEqual(
            validation_workflow["jobs"]["windows"]["with"]["use_self_hosted"],
            "${{ inputs.use_self_hosted }}",
        )

        runner_cases = (
            ("ci-windows.yml", "build_windows", "windows-2022", "windows-release"),
        )
        for workflow_name, job_name, hosted_runner, self_hosted_label in runner_cases:
            workflow = load_workflow(workflow_name)
            self_hosted_input = workflow["on"]["workflow_call"]["inputs"][
                "use_self_hosted"
            ]
            self.assertEqual(self_hosted_input["type"], "boolean")
            self.assertEqual(self_hosted_input["default"], "false")
            runner_expression = workflow["jobs"][job_name]["runs-on"]
            self.assertIn("inputs.use_self_hosted", runner_expression)
            self.assertIn(hosted_runner, runner_expression)
            self.assertIn(self_hosted_label, runner_expression)

    def test_package_compilers_have_bounded_parallelism(self) -> None:
        workflow = load_workflow('ci-windows.yml')
        build = next(job for job in workflow['jobs'].values()
                     if 'CMAKE_BUILD_PARALLEL_LEVEL' in job.get('env', {}))
        self.assertEqual(build['env']['CMAKE_BUILD_PARALLEL_LEVEL'], '6')
        scripts = '\n'.join(step.get('run', '') for step in build['steps'])
        self.assertNotIn('$(nproc)', scripts)
        commands = [line for line in scripts.splitlines() if 'cmake --build ' in line]
        self.assertEqual(len(commands), 3)
        for command in commands:
            self.assertIn('--parallel "$CMAKE_BUILD_PARALLEL_LEVEL"', command)

    def test_tag_ci_builds_without_publishing(self) -> None:
        workflow = load_workflow("ci.yml")
        jobs = workflow["jobs"]
        build_inputs = jobs["build-windows"]["with"]
        awaiting_signing = jobs["awaiting-signing"]
        workflow_text = (ROOT / ".github" / "workflows" / "ci.yml").read_text(
            encoding="utf-8"
        )

        self.assertNotIn("release", jobs)
        self.assertIn("awaiting-signing", jobs)
        self.assertIn("build-windows", awaiting_signing["needs"])
        self.assertEqual(build_inputs["build_only"], "true")
        for job in ("build-windows",):
            self.assertEqual(
                jobs[job]["with"]["build_tests"],
                "${{ needs.release-candidate.outputs.should_release == 'true' }}",
            )
        self.assertNotIn("require_signpath_signing", build_inputs)
        self.assertEqual(
            build_inputs["release_artifact_retention_days"],
            "${{ needs.release-candidate.outputs.should_release == 'true' && 14 || 1 }}",
        )
        self.assertEqual(
            awaiting_signing["steps"][0]["env"]["BUILD_RUN_ID"],
            "${{ github.run_id }}",
        )
        self.assertIn("Leave \\`build_run_id\\` empty", workflow_text)
        self.assertIn("optional recovery override", workflow_text)
        self.assertIn('if tag.startswith("v"):', workflow_text)
        self.assertIn("release source tags must be v-less", workflow_text)
        self.assertIn(
            'valid_candidates.append((key, tag, "generated from published source range", release_commit,',
            workflow_text,
        )
        self.assertNotIn("vibe-test", workflow_text)
        self.assertNotIn("Linux branch candidate:", workflow_text)
        self.assertIn('metadata["stable_anchor_commit"]', workflow_text)
        self.assertIn('channel_match[1] != "stable"', workflow_text)
        self.assertIn("should_release=\"false\"", workflow_text)
        self.assertNotIn("def canonical_release_tag", workflow_text)

    def test_ci_stops_before_consumer_setup_for_validation_and_tag_builds(self) -> None:
        caller = load_workflow("ci.yml")["jobs"]["build-windows"]["with"]
        windows = load_workflow("ci-windows.yml")["jobs"]
        self.assertEqual(caller["build_only"], "true")

        def evaluate(condition, values):
            expression = condition.removeprefix("${{").removesuffix("}}")
            for key, value in values.items():
                expression = expression.replace(key, repr(value))
            expression = expression.replace("always()", "True").replace("!cancelled()", "True")
            expression = re.sub(r"\btrue\b", "True", expression)
            expression = re.sub(r"\bfalse\b", "False", expression)
            expression = expression.replace("&&", "and").replace("||", "or")
            return eval(" ".join(expression.split()), {"__builtins__": {}})

        # Evaluate the actual reusable job graph. CI (PR or tag) stops after
        # building the MSI; the independent signing/daily callers still finalize.
        for build_only, expected in ((True, False), (False, True)):
            values = {"inputs.build_only": build_only, "needs.release_artifacts.result": "success"}
            for name in ("sign_windows_msi", "package_windows", "sign_windows_installer", "finalize_windows"):
                with self.subTest(build_only=build_only, job=name):
                    selected = evaluate(windows[name]["if"], values)
                    self.assertEqual(selected, expected)
                    values[f"needs.{name}.result"] = "success" if selected else "skipped"

        steps = windows["build_windows"]["steps"]
        names = [step.get("name", "") for step in steps]
        gate = next(step for step in steps if step.get("name") == "Test packaged MSI version and validation safety")
        self.assertNotIn("if", gate)
        self.assertGreater(names.index(gate["name"]), names.index("Package Windows MSI"))
        self.assertLess(names.index(gate["name"]), names.index("Upload unsigned MSI for SignPath"))

    def test_final_windows_retention_honors_validation_without_shortening_releases(self) -> None:
        windows = load_workflow("ci-windows.yml")
        uploads = [step for step in windows["jobs"]["finalize_windows"]["steps"]
                   if step.get("uses", "").startswith("actions/upload-artifact@")]
        self.assertEqual({step["with"]["name"] for step in uploads}, {"release-provenance", "build-Windows"})
        default_days = int(windows["on"]["workflow_call"]["inputs"]["release_artifact_retention_days"]["default"])
        caller = load_workflow("ci.yml")["jobs"]["build-windows"]["with"]["release_artifact_retention_days"]
        for release, tag, expected_days in (("false", "", 1), ("true", "2.0.2", 90)):
            expression = caller.removeprefix("${{").removesuffix("}}")
            expression = expression.replace("needs.release-candidate.outputs.should_release", repr(release))
            days = eval(expression.replace("&&", "and").replace("||", "or").strip(), {"__builtins__": {}})
            for upload in uploads:
                with self.subTest(release=release, artifact=upload["with"]["name"]):
                    expression = upload["with"]["retention-days"].removeprefix("${{").removesuffix("}}")
                    expression = expression.replace("inputs.release_tag", repr(tag))
                    expression = expression.replace("inputs.release_artifact_retention_days", str(days))
                    actual = eval(expression.replace("&&", "and").replace("||", "or").strip(), {"__builtins__": {}})
                    self.assertEqual(actual, expected_days)
        cases = (("", default_days, 1), ("", 14, 14),
                 ("2.0.2-nightly.d20261022.aaaaaaaaaaaa", 7, 90), ("2.0.2", default_days, 90))
        for tag, days, expected in cases:
            for upload in uploads:
                with self.subTest(tag=tag, days=days, artifact=upload["with"]["name"]):
                    expression = upload["with"]["retention-days"].removeprefix("${{").removesuffix("}}")
                    expression = expression.replace("inputs.release_tag", repr(tag))
                    expression = expression.replace("inputs.release_artifact_retention_days", str(days))
                    actual = eval(expression.replace("&&", "and").replace("||", "or").strip(), {"__builtins__": {}})
                    self.assertEqual(actual, expected)

    def test_installer_regressions_run_after_wix_for_all_test_builds(self) -> None:
        steps = load_workflow("ci-windows.yml")["jobs"]["build_windows"]["steps"]
        named_steps = {step["name"]: step for step in steps}
        names = [step["name"] for step in steps]
        for gate in ("Test installer driver safety and rollback", "Test production bootstrap migration"):
            with self.subTest(gate=gate):
                self.assertEqual(named_steps[gate]["if"], "inputs.build_tests")
                self.assertGreater(names.index(gate), names.index("Install WiX Toolset"))
                self.assertLess(names.index(gate), names.index("Build Windows"))
                self.assertIn("$LASTEXITCODE -ne 0", named_steps[gate]["run"])
        self.assertIn("test_driver_install_safety.ps1", named_steps["Test installer driver safety and rollback"]["run"])
        migration = named_steps["Test production bootstrap migration"]["run"]
        self.assertIn("test_bootstrap_migration.ps1 -OutputDirectory $outputDirectory", migration)
        self.assertIn("Join-Path $env:RUNNER_TEMP", migration)
        daily = named_steps["Enforce unsigned daily build policy"]
        self.assertEqual(daily["if"], "inputs.daily_unsigned")
        self.assertIn("$env:SIGNPATH_ENABLED -ne 'false'", daily["run"])
        self.assertIn("$env:BUILD_TESTS -ne 'true'", daily["run"])
        self.assertNotIn("test_driver_install_safety.ps1", daily["run"])
        self.assertIn("test_daily_version_contract.cmake", daily["run"])
        self.assertIn("test_daily_gamepad_signing.ps1", daily["run"])

    def test_nonrelease_selection_skips_without_git_or_release_api_calls(self) -> None:
        workflow = load_workflow("ci.yml")
        steps = workflow["jobs"]["release-candidate"]["steps"]
        step = next(step for step in steps if step.get("id") == "release-candidate")
        script = step["run"].split("python <<'PY'\n", 1)[1].rsplit("\nPY", 1)[0]
        portable_steps = [step for step in load_workflow("ci-windows.yml")["jobs"]["build_windows"]["steps"]
                          if step.get("name", "").endswith("Windows portable ZIP (CI only)")]
        self.assertEqual(len(portable_steps), 2)
        fallback = re.fullmatch(
            r"\$\{\{ needs\.release-candidate\.outputs\.release_version \|\| '([^']+)' \}\}",
            workflow["jobs"]["build-windows"]["with"]["release_version"],
        ).group(1)
        self.assertEqual(fallback, "2.0.0-pr-validation")
        with tempfile.TemporaryDirectory() as directory:
            probe = Path(directory) / "probe-version.cmake"
            probe.write_text(
                f'include("{(ROOT / "cmake" / "prep" / "build_version.cmake").as_posix()}")\n'
                'if(NOT PROJECT_VERSION_NUMERIC STREQUAL "2.0.0")\n'
                '  message(FATAL_ERROR "PR validation numeric version changed")\n'
                'endif()\n',
                encoding="utf-8",
            )
            subprocess.run(
                ["cmake", f"-DBUILD_VERSION={fallback}", "-P", str(probe)],
                cwd=ROOT,
                check=True,
                capture_output=True,
                text=True,
            )
        for event in ("push", "pull_request"):
            with self.subTest(event=event), tempfile.TemporaryDirectory() as directory:
                output = Path(directory) / "outputs"
                environment = {
                    "EVENT_NAME": event,
                    "GITHUB_REF_TYPE": "branch",
                    "GITHUB_REF": "refs/heads/master",
                    "GITHUB_REPOSITORY": "Nonary/test",
                    "GITHUB_OUTPUT": str(output),
                }
                with patch.dict(os.environ, environment, clear=True), patch(
                    "subprocess.run", side_effect=AssertionError("nonrelease selection invoked a command")
                ), patch("sys.stdout", new=io.StringIO()), self.assertRaises(SystemExit) as stopped:
                    exec(compile(script, "ci-release-selection", "exec"), {})
                self.assertEqual(stopped.exception.code, 0)
                outputs = dict(line.split("=", 1) for line in output.read_text().splitlines())
                self.assertEqual(outputs["should_release"], "false")
                self.assertEqual(outputs["tag_name"], "")
                self.assertEqual(outputs["release_version"], "")
                if event == "pull_request":
                    for portable in portable_steps:
                        expression = portable["if"].replace("github.event_name", repr(event))
                        expression = expression.replace("inputs.release_version", repr(outputs["release_version"] or fallback))
                        expression = expression.replace("!startsWith", "not startsWith").replace("&&", "and")
                        self.assertFalse(eval(expression, {"__builtins__": {}, "startsWith": lambda a, b: a.startswith(b)}))
        for portable in portable_steps:
            for event, version, expected in (
                ("pull_request", "2.0.0", False),
                ("pull_request", "2.0.1-beta.1", False),
                ("push", "", False),
                ("push", "0.0.0", False),
                ("push", "v0.0.0-pr.1", False),
                ("push", "2.0.1-beta.1", True),
                ("workflow_dispatch", "v2.0.1-beta.1", True),
                ("schedule", "2.0.0-daily.d20261020", True),
            ):
                with self.subTest(step=portable["name"], event=event, version=version):
                    expression = portable["if"].replace("github.event_name", repr(event))
                    expression = expression.replace("inputs.release_version", repr(version))
                    expression = expression.replace("!startsWith", "not startsWith").replace("&&", "and")
                    self.assertEqual(eval(expression, {"__builtins__": {}, "startsWith": lambda a, b: a.startswith(b)}), expected)

    def test_package_builds_wait_for_tag_push(self) -> None:
        jobs = load_workflow("ci.yml")["jobs"]
        cases = (
            ("push", "branch", "false", False),
            # Even when a branch HEAD already has a release tag, only its tag event builds.
            ("push", "branch", "true", False),
            ("push", "tag", "true", True),
            ("push", "tag", "false", False),
            ("workflow_dispatch", "branch", "false", True),
            ("pull_request", "branch", "false", True),
        )
        for job in ("build-windows",):
            for event, ref_type, release, expected in cases:
                with self.subTest(job=job, event=event, ref_type=ref_type, release=release):
                    expression = jobs[job]["if"].strip().removeprefix("${{").removesuffix("}}")
                    for name, value in (
                        ("github.event_name", event),
                        ("github.ref_type", ref_type),
                        ("needs.release-candidate.outputs.should_release", release),
                    ):
                        expression = expression.replace(name, repr(value))
                    expression = expression.replace("!= true", "!= True").replace("||", "or").replace("&&", "and")
                    expression = " ".join(expression.split())
                    self.assertEqual(eval(expression, {"__builtins__": {}}), expected)

    def test_prerelease_notes_do_not_claim_to_cover_stable_releases(self) -> None:
        with tempfile.TemporaryDirectory() as temporary_dir:
            notes_dir = Path(temporary_dir) / "notes"
            notes_dir.mkdir()
            (notes_dir / "1.19.0-beta.3.md").write_text(
                "# 1.19.0-beta.3\n\n## Changes\n\n- Test prerelease notes.\n",
                encoding="utf-8",
            )
            output = Path(temporary_dir) / "release-notes.md"
            subprocess.run(
                [
                    sys.executable,
                    str(COMPOSE_RELEASE_NOTES),
                    "--release-version",
                    "1.19.0-beta.3",
                    "--notes-dir",
                    str(notes_dir),
                    "--output",
                    str(output),
                ],
                check=True,
            )
            rendered = output.read_text(encoding="utf-8")

        self.assertIn(
            "These release notes cover the 1.19.0-beta.3 prerelease.", rendered
        )
        self.assertNotIn("stable 1.19.0 releases", rendered)

    def test_manual_workflow_auto_resolves_an_exact_valid_build(self) -> None:
        workflow = load_workflow("sign-release.yml")
        jobs = workflow["jobs"]
        signing_inputs = jobs["build-windows"]["with"]
        dispatch_inputs = workflow["on"]["workflow_dispatch"]["inputs"]
        workflow_text = (ROOT / ".github" / "workflows" / "sign-release.yml").read_text(
            encoding="utf-8"
        )
        create_step = next(step for step in jobs["release"]["steps"]
                           if step.get("name") == "Create or update GitHub release")
        self.assertEqual(create_step["env"]["ALLOCATED_CHANNEL"],
                         "${{ needs.resolve_release.outputs.release_channel }}")
        if shutil.which("bash"):
            script = create_step["run"]
            start = script.index('release_id="$(jq')
            end = script.index('release_make_latest=')
            fragment = script[start:end]
            executed = subprocess.run(
                ["bash", "-euo", "pipefail", "-c",
                 'set -euo pipefail; release_match="{}";\n' + fragment + '\nprintf "channel=%s allocated_numeric=%s\\n" "$RELEASE_CHANNEL" "$allocated_numeric"'],
                env=dict(os.environ, TAG_NAME="2.1.0", RELEASE_CHANNEL="stable",
                         ALLOCATED_CHANNEL="stable", PRERELEASE="false"),
                text=True, capture_output=True, check=True)
            self.assertIn("channel=stable allocated_numeric=true", executed.stdout)

            # Execute the actual draft-resume gate with API responses that have
            # a wrong channel or wrong release body. Neither may be mutated.
            script = create_step["run"]
            start = script.index('if [[ -n "${release_id}" ]]; then',
                                 script.index("allocated_numeric=false"))
            end = script.index("\n\nrelease_make_latest=", start)
            draft_gate = script[start:end]

            def run_draft_gate(release_json: dict[str, object], notes: str) -> subprocess.CompletedProcess[str]:
                with tempfile.TemporaryDirectory() as temp:
                    root = Path(temp)
                    fake_bin = root / "bin"
                    fake_bin.mkdir()
                    fake_gh = fake_bin / "gh"
                    fake_gh.write_text("#!/bin/sh\ncat \"$MOCK_RELEASE_JSON\"\n", encoding="utf-8")
                    fake_gh.chmod(0o755)
                    response = root / "release.json"
                    response.write_text(json.dumps(release_json), encoding="utf-8")
                    notes_path = root / "notes.md"
                    notes_path.write_text(notes, encoding="utf-8")
                    env = dict(os.environ, PATH=f"{fake_bin}:{os.environ['PATH']}",
                               MOCK_RELEASE_JSON=str(response), RUNNER_TEMP=temp,
                               GITHUB_REPOSITORY="Nonary/Vibepollo", release_id="123",
                               publish_tag="2.0.7", release_title="v2.0.7",
                               PRERELEASE="false", NOTES_FILE=str(notes_path))
                    return subprocess.run(
                        ["bash", "-euo", "pipefail", "-c",
                         "set -euo pipefail;\n" + draft_gate],
                        env=env, text=True, capture_output=True, check=False)

            valid_draft = {"id": 123, "draft": True, "tag_name": "2.0.7",
                           "prerelease": False, "name": "v2.0.7", "body": "expected notes\n"}
            self.assertEqual(run_draft_gate(valid_draft, "expected notes\n").returncode, 0)
            wrong_channel = dict(valid_draft, prerelease=True)
            self.assertNotEqual(run_draft_gate(wrong_channel, "expected notes\n").returncode, 0)
            wrong_body = dict(valid_draft, body="unqualified notes\n")
            self.assertNotEqual(run_draft_gate(wrong_body, "expected notes\n").returncode, 0)

        self.assertIn("workflow_dispatch", workflow["on"])
        self.assertEqual(dispatch_inputs["build_run_id"]["required"], "false")
        self.assertIn("Optional recovery override", dispatch_inputs["build_run_id"]["description"])
        self.assertIn("Auto-resolved exact CI build", workflow_text)
        self.assertIn("source_run_is_valid", workflow_text)
        self.assertIn(".head_sha == $release_commit", workflow_text)
        self.assertIn(".head_branch == $source_tag", workflow_text)
        self.assertIn('.path == ".github/workflows/ci.yml"', workflow_text)
        self.assertIn(
            'startswith(".github/workflows/ci.yml@")',
            workflow_text,
        )
        self.assertIn(
            '"${source_path}" != ".github/workflows/ci.yml" && "${source_path}" != ".github/workflows/ci.yml@"*',
            workflow_text,
        )
        self.assertIn("Vibepollo.msi", workflow_text)
        self.assertIn("windows-versioninfo-Windows", workflow_text)
        self.assertEqual(dispatch_inputs["signed_run_id"]["required"], "false")
        self.assertIn("finalized signed artifacts", dispatch_inputs["signed_run_id"]["description"])
        self.assertEqual(dispatch_inputs["release_draft"]["type"], "boolean")
        self.assertEqual(dispatch_inputs["release_draft"]["default"], "false")
        self.assertIn('source_tag="${requested_tag#v}"', workflow_text)
        self.assertIn('tag_name="${source_tag}"', workflow_text)
        self.assertNotIn('tag_name="v${release_version}"', workflow_text)
        self.assertEqual(
            signing_inputs["artifact_source_run_id"],
            "${{ needs.resolve_release.outputs.build_run_id }}",
        )
        self.assertEqual(signing_inputs["build_only"], "false")
        self.assertEqual(signing_inputs["require_signpath_signing"], "true")
        self.assertEqual(
            signing_inputs["signpath_wait_for_completion_timeout_in_seconds"],
            "3600",
        )
        self.assertIn("release", jobs)
        self.assertEqual(
            signing_inputs["release_tag"],
            "${{ needs.resolve_release.outputs.tag_name }}",
        )
        self.assertIn('--arg source_tag "${TAG_NAME}"', workflow_text)
        self.assertIn('--arg legacy_tag "${legacy_tag}"', workflow_text)
        self.assertIn('--arg tag_name "${publish_tag}"', workflow_text)
        self.assertIn(".tag_name // $source_tag", workflow_text)
        self.assertNotIn("target_commitish", workflow_text)
        self.assertIn("signed_run_is_valid", workflow_text)
        self.assertIn("release-provenance.json", workflow_text)
        self.assertIn("Reusing explicitly requested finalized signed artifacts", workflow_text)
        self.assertIn("Auto-reusing provenance-matched signed artifacts", workflow_text)
        self.assertEqual(
            jobs["build-windows"]["if"],
            "needs.resolve_release.outputs.signed_run_id == ''",
        )
        self.assertIn("reuse-windows", jobs)
        reuse_steps = {
            step["name"]: step for step in jobs["reuse-windows"]["steps"]
        }
        self.assertEqual(
            reuse_steps["Download finalized signed artifacts"]["with"]["run-id"],
            "${{ needs.resolve_release.outputs.signed_run_id }}",
        )
        reuse_verification = reuse_steps[
            "Verify reused signed artifacts and provenance"
        ]["run"]
        self.assertIn("Get-AuthenticodeSignature", reuse_verification)
        self.assertIn("$signature.Status -ne 'Valid'", reuse_verification)
        self.assertIn("Provenance hash mismatch", reuse_verification)
        self.assertIn("reuse-windows", jobs["release"]["needs"])
        self.assertIn("needs.build-windows.result == 'success'", jobs["release"]["if"])
        self.assertIn("needs.reuse-windows.result == 'success'", jobs["release"]["if"])
        self.assertIn(
            '[[ "${asset_name}" == "release-provenance.json" ]] && continue',
            workflow_text,
        )

        release_steps = jobs["release"]["steps"]
        self.assertFalse(
            any(step["name"] == "Close fixed issues for release" for step in release_steps)
        )
        self.assertNotIn("state=closed", workflow_text)
        self.assertIn('--argjson draft "${create_as_draft}"', workflow_text)
        self.assertIn('ALLOCATED_CHANNEL: ${{ needs.resolve_release.outputs.release_channel }}', workflow_text)
        self.assertIn('Only the exact matching draft can be resumed', workflow_text)
        self.assertIn('Existing release draft asset differs from this exact build', workflow_text)
        self.assertIn('Uploaded release asset digest mismatch', workflow_text)
        self.assertIn('source_event}" != "workflow_dispatch"', workflow_text)
        self.assertIn('(.event == "push" or .event == "workflow_dispatch")', workflow_text)
        self.assertIn('New suffix-tag releases are disabled.', workflow_text)
        self.assertIn('Published releases are immutable', workflow_text)
        self.assertNotIn("--method DELETE", workflow_text)
        self.assertIn('if [[ "${RELEASE_DRAFT}" == "true" ]]', workflow_text)

    def test_daily_fixed_issue_follow_up_is_verified_and_permission_bounded(self) -> None:
        follow_up = load_workflow("fixed-issue-follow-up.yml")
        self.assertIn("issues", follow_up["on"])
        self.assertIn("release", follow_up["on"])
        self.assertIn("repository_dispatch", follow_up["on"])
        self.assertEqual(
            follow_up["on"]["repository_dispatch"]["types"],
            ["daily-release-published"],
        )
        self.assertEqual(
            follow_up["jobs"]["follow-up-verified-daily"]["permissions"],
            {"issues": "write"},
        )
        for workflow_name in ("fixed-issue-follow-up.yml", "sign-release.yml"):
            workflow_text = (ROOT / ".github" / "workflows" / workflow_name).read_text(
                encoding="utf-8"
            )
            self.assertNotIn("state=closed", workflow_text)
            self.assertNotIn("state: 'closed'", workflow_text)
            self.assertNotIn('state: "closed"', workflow_text)
            self.assertNotIn("state_reason=completed", workflow_text)

        daily = load_workflow("daily-prerelease.yml")
        if "dispatch" in daily["jobs"]:
            self.assertIn("prepare", daily["jobs"])
            self.assertIn("build", daily["jobs"])
            launcher = daily["jobs"]["dispatch"]
            self.assertEqual(launcher["permissions"], {"actions": "write"})
            for required in ("github.repository == 'Nonary/Vibepollo'", "github.ref_name == github.event.repository.default_branch", "vars.DAILY_RELEASE_SOURCE_BRANCH == 'canary'", "vars.DAILY_RELEASE_SOURCE_CONFIRMED == 'Nonary/Vibepollo:canary'"):
                self.assertIn(required, launcher["if"])
            self.assertEqual(daily["concurrency"]["group"], "vibepollo-release-version-allocation")
            self.assertIn("github.ref_name == 'canary'", daily["jobs"]["prepare"]["if"])
            self.assertIn("github.event_name == 'workflow_dispatch'", daily["jobs"]["prepare"]["if"])
            step = launcher["steps"][0]
            self.assertIn("github.event_name == 'schedule' || inputs.publish == true", step["env"]["PUBLISH"])
            self.assertIn('{ref:"canary",inputs:{publish:$publish}}', step["run"])
            self.assertIn('actions/workflows/daily-prerelease.yml/dispatches', step["run"])
            self.assertEqual(daily["on"]["schedule"], [{"cron": "17 6 * * *"}])
        if "build" in daily["jobs"]:
            self.assertEqual(daily["jobs"]["build"]["with"]["daily_validation_only"],
                             "${{ vars.DAILY_RELEASE_ENABLED != 'true' || inputs.publish != true }}")
            reserve = next(step for step in daily["jobs"]["prepare"]["steps"]
                           if step.get("name") == "Reserve exact qualified source identity before builds")
            self.assertIn("vars.DAILY_RELEASE_ENABLED == 'true' && inputs.publish == true", reserve["if"])
            self.assertEqual(daily["jobs"]["build"]["with"]["upload_symbols_artifact"], "true")
            publish = daily["jobs"]["publish"]
            self.assertEqual(publish["permissions"], {"actions": "read", "contents": "write"})
            self.assertNotIn("issues", publish["permissions"])
            publish_steps = {step["name"]: step for step in publish["steps"] if "name" in step}
            symbols = publish_steps["Retain exact-build Windows symbols"]
            self.assertEqual(symbols["with"]["retention-days"], "90")
            self.assertEqual(symbols["with"]["name"], "nightly-windows-symbols")
            self.assertEqual(publish_steps["Download exact-build Windows symbols from this run"]["with"]["name"], "windows-symbols-Windows")
            self.assertIn('test -s "symbol-assets/$symbol_pack"',
                          publish_steps["Verify exact-build Windows symbols"]["run"])
            self.assertLess(
                list(publish_steps).index("Verify exact-build Windows symbols"),
                list(publish_steps).index("Verify finalized provenance, identity and complete asset set"),
            )
            publish_script = "\n".join(step.get("run", "") for step in publish["steps"])
            self.assertIn('event_type:"daily-release-published"', publish_script)
            self.assertIn('if gh release view "$DAILY_TAG"', publish_script)
            self.assertIn('python scripts/daily_release.py validate-live', publish_script)
            self.assertIn('Uploaded nightly asset digest mismatch', publish_script)
        windows = load_workflow("ci-windows.yml")
        self.assertIn("daily_validation_only", windows["on"]["workflow_call"]["inputs"])
        local_tag = next(step for step in windows["jobs"]["build_windows"]["steps"]
                         if step.get("name") == "Create local-only validation tag")
        self.assertEqual(local_tag["if"], "inputs.daily_validation_only")
        self.assertIn("CHANNEL_INPUT -ne 'nightly'", local_tag["run"])
        self.assertIn("$env:TAG_INPUT -cne $env:VERSION_INPUT", local_tag["run"])
        self.assertIn("SOURCE_INPUT -cnotmatch '^[0-9a-f]{40}$'", local_tag["run"])
        self.assertIn("Created or verified a local-only tag", local_tag["run"])
        finalize_steps = {step["name"]: step for step in windows["jobs"]["finalize_windows"]["steps"] if "name" in step}
        self.assertEqual(finalize_steps["Include symbols in build artifact"]["if"],
                         "inputs.upload_symbols_artifact && !inputs.daily_unsigned")
        publish_script = "\n".join(step.get("run", "") for step in publish["steps"])
        self.assertIn('event_type:"daily-release-published"', publish_script)

    def test_fixed_issue_follow_up_decisions_with_mocked_github_calls(self) -> None:
        test_file = ROOT / ".github" / "scripts" / "test_fixed_issue_follow_up.js"
        subprocess.run(
            ["node", str(test_file)],
            cwd=ROOT,
            check=True,
            text=True,
        )

    def test_reusable_windows_workflow_supports_deferred_signing(self) -> None:
        workflow_path = ROOT / ".github" / "workflows" / "ci-windows.yml"
        workflow = load_workflow("ci-windows.yml")
        inputs = workflow["on"]["workflow_call"]["inputs"]
        jobs = workflow["jobs"]
        workflow_text = workflow_path.read_text(encoding="utf-8")

        self.assertIn("artifact_source_run_id", inputs)
        self.assertIn("build_only", inputs)
        self.assertEqual(inputs["build_tests"]["type"], "boolean")
        self.assertEqual(inputs["build_tests"]["default"], "false")
        self.assertIn("resolve_source_artifacts", jobs)
        self.assertIn("release_artifacts", jobs)
        self.assertIn("inputs.build_only == false", jobs["sign_windows_msi"]["if"])
        signing_steps = {
            step["name"]: step for step in jobs["sign_windows_msi"]["steps"]
        }
        deferred_download = signing_steps[
            "Download deferred unsigned MSI for SignPath"
        ]
        self.assertEqual(
            deferred_download["with"]["artifact-ids"],
            "${{ needs.release_artifacts.outputs.unsigned_msi_artifact_id }}",
        )
        deferred_upload = signing_steps[
            "Re-upload deferred unsigned MSI for SignPath"
        ]
        self.assertEqual(
            deferred_upload["if"], "inputs.artifact_source_run_id != ''"
        )
        self.assertEqual(deferred_upload["with"]["archive"], "false")
        submit_signing = signing_steps[
            "Submit and wait for SignPath MSI signing request"
        ]
        self.assertEqual(
            submit_signing["with"]["github-artifact-id"],
            "${{ steps.select-signpath-msi-artifact.outputs.artifact_id }}",
        )
        for job_name in (
            "sign_windows_msi",
            "package_windows",
            "sign_windows_installer",
            "finalize_windows",
        ):
            condition = jobs[job_name]["if"]
            self.assertIn("always()", condition)
            self.assertIn("!cancelled()", condition)
        workflow_text = workflow_path.read_text(encoding="utf-8")
        self.assertIn(
            'direct_msi_artifact="${SYMBOL_PRODUCT_NAME}.msi"',
            workflow_text,
        )
        self.assertIn(
            "REQUIRE_SIGNPATH_SIGNING: ${{ inputs.require_signpath_signing }}",
            workflow_text,
        )
        self.assertIn("Deferred signing requires signpath_api_token.", workflow_text)
        self.assertIn(
            "-DBUILD_TESTS=${{ inputs.build_tests && 'ON' || 'OFF' }}",
            workflow_text,
        )
        self.assertIn(
            '"${source_path}" != ".github/workflows/ci.yml" && "${source_path}" != ".github/workflows/ci.yml@"*',
            workflow_text,
        )

    def test_signing_waits_at_five_second_intervals_for_ten_minutes(self) -> None:
        workflow = load_workflow("ci-windows.yml")
        inputs = workflow["on"]["workflow_call"]["inputs"]
        polling_action_path = (
            ROOT / ".github" / "actions" / "signpath-submit-and-wait" / "action.yml"
        )

        self.assertEqual(
            inputs["signpath_wait_for_completion_timeout_in_seconds"]["default"],
            "600",
        )
        self.assertTrue(polling_action_path.is_file())
        action_text = polling_action_path.read_text(encoding="utf-8")
        self.assertIn("wait-for-completion: false", action_text)
        self.assertIn("$timeoutSeconds = 0", action_text)
        self.assertIn("Start-Sleep -Seconds 5", action_text)
        self.assertIn("AddSeconds($timeoutSeconds)", action_text)


class WindowsWorkflowBehaviorTest(unittest.TestCase):
    def test_release_build_uses_shallow_cached_dependencies(self) -> None:
        workflow = load_workflow("ci-windows.yml")
        workflow_text = (ROOT / ".github" / "workflows" / "ci-windows.yml").read_text(
            encoding="utf-8"
        )
        build_steps = workflow["jobs"]["build_windows"]["steps"]
        package_steps = workflow["jobs"]["package_windows"]["steps"]

        build_checkout = next(step for step in build_steps if step["name"] == "Checkout")
        package_checkout = next(step for step in package_steps if step["name"] == "Checkout")
        depth_expression = build_checkout["with"]["fetch-depth"]
        for daily, expected_depth in ((False, "1"), (True, "0")):
            with self.subTest(daily=daily):
                expression = depth_expression.removeprefix("${{").removesuffix("}}")
                expression = expression.replace("inputs.daily_unsigned", repr(daily))
                expression = expression.replace("&&", "and").replace("||", "or")
                actual = eval(expression.strip(), {"__builtins__": {}})
                self.assertEqual(actual, expected_depth)
        self.assertEqual(build_checkout["with"]["fetch-tags"], "${{ inputs.daily_unsigned }}")
        self.assertEqual(build_checkout["with"]["submodules"], "recursive")
        self.assertEqual(package_checkout["with"]["fetch-depth"], "1")

        self.assertNotIn(
            "Update Windows dependencies",
            {step["name"] for step in build_steps},
        )
        setup = next(
            step for step in build_steps if step["name"] == "Setup Dependencies Windows"
        )
        self.assertEqual(setup["with"]["cache"], "true")
        install = setup["with"]["install"]
        packages = (
            "git",
            "mingw-w64-${{ matrix.toolchain }}-boost",
            "mingw-w64-${{ matrix.toolchain }}-cmake",
            "mingw-w64-${{ matrix.toolchain }}-cppwinrt",
            "mingw-w64-${{ matrix.toolchain }}-curl-winssl",
            "mingw-w64-${{ matrix.toolchain }}-gcc",
            "mingw-w64-${{ matrix.toolchain }}-MinHook",
            "mingw-w64-${{ matrix.toolchain }}-miniupnpc",
            "mingw-w64-${{ matrix.toolchain }}-ninja",
            "mingw-w64-${{ matrix.toolchain }}-nlohmann-json",
            "mingw-w64-${{ matrix.toolchain }}-onevpl",
            "mingw-w64-${{ matrix.toolchain }}-openssl",
            "mingw-w64-${{ matrix.toolchain }}-opus",
            "mingw-w64-${{ matrix.toolchain }}-sqlite3",
            "mingw-w64-${{ matrix.toolchain }}-tools",
        )
        for package in packages:
            self.assertIn(package, install)
        self.assertNotIn("wget", install)
        self.assertNotIn("-toolchain", install)
        self.assertNotIn(
            "-DBUILD_WERROR=ON \\\n            # Release tag builds",
            workflow_text,
        )
        self.assertIn(
            "          # Release tag builds omit test targets; ordinary reusable-workflow calls retain them.\n"
            "          cmake \\",
            workflow_text,
        )
        self.assertIn("Record release artifact provenance", workflow_text)
        self.assertIn("Upload release provenance", workflow_text)
        self.assertIn("source_build_run_id", workflow_text)
        self.assertIn(
            "-DBUILD_TESTS=${{ inputs.build_tests && 'ON' || 'OFF' }}",
            workflow_text,
        )
        options_text = (ROOT / "cmake" / "prep" / "options.cmake").read_text(
            encoding="utf-8"
        )
        self.assertIn('option(BUILD_TESTS "Build unit tests." ON)', options_text)
        self.assertNotIn("set(BUILD_TESTS", options_text)


class WindowsWorkflowEfficiencyTest(unittest.TestCase):
    def test_web_dependency_install_does_not_invalidate_cmake_globs(self) -> None:
        web_targets = (ROOT / "cmake" / "targets" / "web.cmake").read_text(
            encoding="utf-8"
        )

        self.assertNotRegex(web_targets, r"(?m)^\s*CONFIGURE_DEPENDS\s*$")
        self.assertEqual(web_targets.count("--prefer-offline"), 2)

    def test_explicit_build_version_does_not_require_branch_context(self) -> None:
        version_script = (ROOT / "cmake" / "prep" / "build_version.cmake").read_text(
            encoding="utf-8"
        )

        self.assertIn(
            'if(DEFINED ENV{BUILD_VERSION} AND NOT "$ENV{BUILD_VERSION}" STREQUAL "")',
            version_script,
        )
        self.assertIn(
            'if(DEFINED BUILD_VERSION AND NOT "${BUILD_VERSION}" STREQUAL "")',
            version_script,
        )
        self.assertNotIn(
            "if((DEFINED ENV{BRANCH}) AND (DEFINED ENV{BUILD_VERSION}))",
            version_script,
        )

        with tempfile.TemporaryDirectory() as temporary_dir:
            probe = Path(temporary_dir) / "probe-version.cmake"
            probe.write_text(
                f'include("{(ROOT / "cmake" / "prep" / "build_version.cmake").as_posix()}")\n'
                'if(NOT PROJECT_VERSION_FULL STREQUAL "1.19.0-beta.5")\n'
                '  message(FATAL_ERROR "explicit cache version was not retained: ${PROJECT_VERSION_FULL}")\n'
                'endif()\n'
                'if(NOT PROJECT_VERSION_NUMERIC STREQUAL "1.19.0")\n'
                '  message(FATAL_ERROR "numeric version was not split correctly: ${PROJECT_VERSION_NUMERIC}")\n'
                'endif()\n',
                encoding="utf-8",
            )
            environment = os.environ.copy()
            environment.pop("BUILD_VERSION", None)
            environment.pop("BRANCH", None)
            subprocess.run(
                ["cmake", "-DBUILD_VERSION=1.19.0-beta.5", "-P", str(probe)],
                cwd=ROOT,
                env=environment,
                check=True,
                capture_output=True,
                text=True,
            )

            empty_environment = environment.copy()
            empty_environment["BUILD_VERSION"] = ""
            subprocess.run(
                ["cmake", "-DBUILD_VERSION=1.19.0-beta.5", "-P", str(probe)],
                cwd=ROOT,
                env=empty_environment,
                check=True,
                capture_output=True,
                text=True,
            )

            invalid_version = subprocess.run(
                ["cmake", "-DBUILD_VERSION=1.19", "-P", str(probe)],
                cwd=ROOT,
                env=environment,
                check=False,
                capture_output=True,
                text=True,
            )
            self.assertNotEqual(invalid_version.returncode, 0)
            self.assertIn("Invalid Vibepollo build version", invalid_version.stderr)

            zero_version = subprocess.run(
                ["cmake", "-DBUILD_VERSION=0.0.0", "-P", str(probe)],
                cwd=ROOT,
                env=environment,
                check=False,
                capture_output=True,
                text=True,
            )
            self.assertNotEqual(zero_version.returncode, 0)
            self.assertIn("Version resolution produced 0.0.0", zero_version.stderr)

    def test_stable_respins_keep_the_stable_windows_version_ordinal(self) -> None:
        wix_version = (ROOT / "cmake" / "packaging" / "windows_wix.cmake").read_text(
            encoding="utf-8"
        )
        executable_version = (
            ROOT / "cmake" / "prep" / "emit_windows_versioninfo.cmake"
        ).read_text(encoding="utf-8")
        bootstrapper = (
            ROOT / "packaging" / "windows" / "bootstrapper" / "VibeshineInstaller.cs"
        ).read_text(encoding="utf-8")

        # Execute the production numeric transforms without configuring WiX or
        # generating a Windows binary on the audit host.
        wix_numeric = "set(_RAW_VER" + wix_version.split("set(_RAW_VER", 1)[1].split(
            "# Merge our custom actions", 1
        )[0]
        executable_functions = "function(_wv_int_or_zero" + executable_version.split(
            "function(_wv_int_or_zero", 1
        )[1].split("function(_wv_current_time", 1)[0]
        with tempfile.TemporaryDirectory() as temporary:
            probe = Path(temporary) / "version-ordinals.cmake"
            probe.write_text(
                'set(PROJECT_VERSION_NUMERIC "2.0.1")\n' + wix_numeric +
                executable_functions +
                '_wv_encoded_build(1 "${PROJECT_VERSION_FULL}" encoded)\n'
                'if(NOT CPACK_WIX_PRODUCT_VERSION STREQUAL "2.0.${EXPECTED_BUILD}.0" OR\n'
                '   NOT encoded EQUAL EXPECTED_BUILD)\n'
                '  message(FATAL_ERROR "MSI/executable ordinal mismatch")\n'
                'endif()\n', encoding="utf-8"
            )
            for version, encoded in (
                ("2.0.1", 199), ("2.0.1-stable", 199),
                ("2.0.1-stable.1", 199), ("2.0.1-stable.29", 199),
                ("2.0.1-beta.29", 159), ("2.0.1-rc.29", 189),
            ):
                with self.subTest(version=version):
                    result = subprocess.run(
                        ["cmake", f"-DPROJECT_VERSION_FULL={version}",
                         f"-DEXPECTED_BUILD={encoded}", "-P", str(probe)],
                        capture_output=True, text=True, check=False,
                    )
                    self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

        # Equal numeric stable versions must still replace inside the MSI
        # transaction. A GUID comparison alone cannot implement that contract.
        template = (ROOT / "packaging/windows/wix/WIX.template.in").read_text(encoding="utf-8")
        # Parse the authored element before CPack expands its surrounding XML
        # namespace placeholder and WiX preprocesses the conditional sections.
        upgrade_elements = re.findall(r"<MajorUpgrade\b[^>]+/>", template)
        self.assertEqual(len(upgrade_elements), 1)
        major_upgrade = ET.fromstring(upgrade_elements[0])
        self.assertEqual(major_upgrade.attrib["Schedule"], "afterInstallInitialize")
        self.assertEqual(major_upgrade.attrib["AllowDowngrades"], "yes")
        stable_branch = re.search(
            r'if \(string.Equals\(tag, "stable", StringComparison.Ordinal\)\) \{([^}]+)\}',
            bootstrapper,
        )
        self.assertIsNotNone(stable_branch)
        self.assertRegex(stable_branch.group(1), r"return\s+99\s*;")

    def test_release_build_uses_shallow_cached_dependencies(self) -> None:
        workflow = load_workflow("ci-windows.yml")
        workflow_text = (ROOT / ".github" / "workflows" / "ci-windows.yml").read_text(
            encoding="utf-8"
        )
        build_steps = workflow["jobs"]["build_windows"]["steps"]
        package_steps = workflow["jobs"]["package_windows"]["steps"]

        build_checkout = next(step for step in build_steps if step["name"] == "Checkout")
        package_checkout = next(step for step in package_steps if step["name"] == "Checkout")
        depth_expression = build_checkout["with"]["fetch-depth"]
        for daily, expected_depth in ((False, "1"), (True, "0")):
            with self.subTest(daily=daily):
                expression = depth_expression.removeprefix("${{").removesuffix("}}")
                expression = expression.replace("inputs.daily_unsigned", repr(daily))
                expression = expression.replace("&&", "and").replace("||", "or")
                actual = eval(expression.strip(), {"__builtins__": {}})
                self.assertEqual(actual, expected_depth)
        self.assertEqual(build_checkout["with"]["fetch-tags"], "${{ inputs.daily_unsigned }}")
        self.assertEqual(build_checkout["with"]["submodules"], "recursive")
        self.assertEqual(package_checkout["with"]["fetch-depth"], "1")

        self.assertNotIn(
            "Update Windows dependencies",
            {step["name"] for step in build_steps},
        )
        setup = next(
            step for step in build_steps if step["name"] == "Setup Dependencies Windows"
        )
        self.assertEqual(setup["with"]["cache"], "true")
        install = setup["with"]["install"]
        packages = (
            "git",
            "mingw-w64-${{ matrix.toolchain }}-boost",
            "mingw-w64-${{ matrix.toolchain }}-cmake",
            "mingw-w64-${{ matrix.toolchain }}-cppwinrt",
            "mingw-w64-${{ matrix.toolchain }}-curl-winssl",
            "mingw-w64-${{ matrix.toolchain }}-gcc",
            "mingw-w64-${{ matrix.toolchain }}-MinHook",
            "mingw-w64-${{ matrix.toolchain }}-miniupnpc",
            "mingw-w64-${{ matrix.toolchain }}-ninja",
            "mingw-w64-${{ matrix.toolchain }}-nlohmann-json",
            "mingw-w64-${{ matrix.toolchain }}-onevpl",
            "mingw-w64-${{ matrix.toolchain }}-openssl",
            "mingw-w64-${{ matrix.toolchain }}-opus",
            "mingw-w64-${{ matrix.toolchain }}-sqlite3",
            "mingw-w64-${{ matrix.toolchain }}-tools",
        )
        for package in packages:
            self.assertIn(package, install)
        self.assertNotIn("wget", install)
        self.assertNotIn("-toolchain", install)
        self.assertNotIn(
            "-DBUILD_WERROR=ON \\\n            # Release tag builds",
            workflow_text,
        )
        self.assertIn(
            "          # Release tag builds omit test targets; ordinary reusable-workflow calls retain them.\n"
            "          cmake \\",
            workflow_text,
        )
        self.assertIn(
            "-DBUILD_TESTS=${{ inputs.build_tests && 'ON' || 'OFF' }}",
            workflow_text,
        )
    def test_windows_steam_artwork_dependencies(self) -> None:
        workflow = load_workflow("ci-windows.yml")
        steps = workflow["jobs"]["build_windows"]["steps"]
        setup = next(step for step in steps if step["name"] == "Setup Dependencies Windows")
        for package in ("libjpeg-turbo", "libpng", "libwebp"):
            self.assertIn("mingw-w64-${{ matrix.toolchain }}-" + package, setup["with"]["install"])

if __name__ == "__main__":
    unittest.main()
