"""Flatpak detection, launch command construction, and update checks for Nightjar."""

from __future__ import annotations

import os
import subprocess
from dataclasses import dataclass
from typing import Any, Callable, Mapping, Sequence

from .config import FLATPAK_APP_ID

CommandRunner = Callable[[Sequence[str], Mapping[str, str], float], subprocess.CompletedProcess[str]]

# Decky Loader runs plugins inside a PyInstaller / custom-LD environment that breaks
# host `flatpak` and spawned desktop apps unless stripped before subprocess execution.
STRIPPED_ENV_KEYS: tuple[str, ...] = (
    "LD_LIBRARY_PATH",
    "LD_PRELOAD",
    "PYTHONHOME",
    "PYTHONPATH",
    "PYTHONNOUSERSITE",
)


@dataclass(frozen=True)
class FlatpakInstall:
    """Installed Nightjar Flatpak metadata from `flatpak info`."""

    installed: bool
    app_id: str = FLATPAK_APP_ID
    version: str | None = None
    branch: str | None = None
    origin: str | None = None
    installation: str | None = None
    commit: str | None = None
    error: str | None = None

    def to_dict(self) -> dict[str, Any]:
        return {
            "installed": self.installed,
            "app_id": self.app_id,
            "version": self.version,
            "branch": self.branch,
            "origin": self.origin,
            "installation": self.installation,
            "commit": self.commit,
            "error": self.error,
        }


def clean_subprocess_env(env: Mapping[str, str] | None = None) -> dict[str, str]:
    """Return a copy of `env` stripped of Decky runtime library/Python overrides."""
    base = dict(os.environ if env is None else env)
    for key in STRIPPED_ENV_KEYS:
        base.pop(key, None)
    return base


def _default_runner(
    argv: Sequence[str],
    env: Mapping[str, str],
    timeout: float,
) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        list(argv),
        capture_output=True,
        text=True,
        env=dict(env),
        timeout=timeout,
        check=False,
    )


def parse_flatpak_info(stdout: str) -> FlatpakInstall:
    """Parse key/value lines from `flatpak info io.github.ramazankara.nightjar`."""
    fields: dict[str, str] = {}
    for line in stdout.splitlines():
        if ":" not in line:
            continue
        key, value = line.split(":", 1)
        clean_key = key.strip().lower()
        clean_val = value.strip()
        if clean_key and clean_val and clean_key not in fields:
            fields[clean_key] = clean_val

    installation_raw = fields.get("installation", "").lower()
    installation: str | None = None
    if "user" in installation_raw:
        installation = "user"
    elif "system" in installation_raw:
        installation = "system"

    return FlatpakInstall(
        installed=True,
        app_id=fields.get("id", FLATPAK_APP_ID),
        version=fields.get("version"),
        branch=fields.get("branch"),
        origin=fields.get("origin"),
        installation=installation,
        commit=fields.get("commit"),
        error=None,
    )


def detect_installation(
    *,
    flatpak_bin: str = "flatpak",
    runner: CommandRunner = _default_runner,
    env: Mapping[str, str] | None = None,
    timeout: float = 5.0,
) -> FlatpakInstall:
    """Inspect whether Nightjar's Flatpak is installed."""
    clean_env = clean_subprocess_env(env)
    try:
        res = runner([flatpak_bin, "info", FLATPAK_APP_ID], clean_env, timeout)
    except FileNotFoundError:
        return FlatpakInstall(installed=False, error="flatpak binary not found")
    except subprocess.TimeoutExpired:
        return FlatpakInstall(installed=False, error="flatpak info timed out")
    except OSError as exc:
        return FlatpakInstall(installed=False, error=str(exc))

    if res.returncode != 0:
        err = (res.stderr or res.stdout or "").strip() or "Nightjar Flatpak is not installed"
        return FlatpakInstall(installed=False, error=err)
    return parse_flatpak_info(res.stdout)


def parse_remote_updates(
    stdout: str,
    *,
    app_id: str = FLATPAK_APP_ID,
    branch: str | None = None,
) -> dict[str, str | None] | None:
    """Parse tab-separated rows from `flatpak remote-ls --updates --columns=application,branch,version,commit`."""
    for line in stdout.splitlines():
        stripped = line.strip()
        if not stripped:
            continue
        cols = [col.strip() for col in line.split("\t")]
        if len(cols) < 2:
            cols = stripped.split()
        if not cols or cols[0] != app_id:
            continue
        row_branch = cols[1] if len(cols) > 1 else None
        if branch and row_branch and row_branch != branch:
            continue
        return {
            "app_id": cols[0],
            "branch": row_branch,
            "version": cols[2] if len(cols) > 2 and cols[2] else None,
            "commit": cols[3] if len(cols) > 3 and cols[3] else None,
        }
    return None


def check_update(
    *,
    flatpak_bin: str = "flatpak",
    runner: CommandRunner = _default_runner,
    env: Mapping[str, str] | None = None,
    timeout: float = 20.0,
) -> dict[str, Any]:
    """Check whether an update is available for Nightjar's Flatpak."""
    install = detect_installation(flatpak_bin=flatpak_bin, runner=runner, env=env)
    if not install.installed:
        return {
            "checked": False,
            "installed": False,
            "update_available": False,
            "current_version": None,
            "available_version": None,
            "branch": None,
            "installation": None,
            "origin": None,
            "error": install.error or "Nightjar Flatpak is not installed",
        }

    scope_args: list[str] = []
    if install.installation == "user":
        scope_args.append("--user")
    elif install.installation == "system":
        scope_args.append("--system")

    cmd = [
        flatpak_bin,
        "remote-ls",
        "--updates",
        "--app",
        *scope_args,
        "--columns=application,branch,version,commit",
    ]
    clean_env = clean_subprocess_env(env)
    try:
        res = runner(cmd, clean_env, timeout)
    except FileNotFoundError:
        return {
            "checked": False,
            "installed": True,
            "update_available": False,
            "current_version": install.version,
            "available_version": None,
            "branch": install.branch,
            "installation": install.installation,
            "origin": install.origin,
            "error": "flatpak binary not found",
        }
    except subprocess.TimeoutExpired:
        return {
            "checked": False,
            "installed": True,
            "update_available": False,
            "current_version": install.version,
            "available_version": None,
            "branch": install.branch,
            "installation": install.installation,
            "origin": install.origin,
            "error": "Flatpak update check timed out",
        }
    except OSError as exc:
        return {
            "checked": False,
            "installed": True,
            "update_available": False,
            "current_version": install.version,
            "available_version": None,
            "branch": install.branch,
            "installation": install.installation,
            "origin": install.origin,
            "error": str(exc),
        }

    if res.returncode != 0:
        err = (res.stderr or res.stdout or "").strip() or "Flatpak update check failed"
        return {
            "checked": False,
            "installed": True,
            "update_available": False,
            "current_version": install.version,
            "available_version": None,
            "branch": install.branch,
            "installation": install.installation,
            "origin": install.origin,
            "error": err,
        }

    match = parse_remote_updates(res.stdout, app_id=FLATPAK_APP_ID, branch=install.branch)
    return {
        "checked": True,
        "installed": True,
        "update_available": match is not None,
        "current_version": install.version,
        "available_version": match["version"] if match else install.version,
        "available_commit": match["commit"] if match else install.commit,
        "branch": install.branch,
        "installation": install.installation,
        "origin": install.origin,
        "error": None,
    }


def apply_update(
    *,
    flatpak_bin: str = "flatpak",
    runner: CommandRunner = _default_runner,
    env: Mapping[str, str] | None = None,
    timeout: float = 180.0,
) -> dict[str, Any]:
    """Install an available Nightjar Flatpak update non-interactively."""
    install = detect_installation(flatpak_bin=flatpak_bin, runner=runner, env=env)
    if not install.installed:
        return {
            "ok": False,
            "updated": False,
            "version": None,
            "message": None,
            "error": install.error or "Nightjar Flatpak is not installed",
        }

    scope_args: list[str] = []
    if install.installation == "user":
        scope_args.append("--user")
    elif install.installation == "system":
        scope_args.append("--system")

    target = f"{FLATPAK_APP_ID}//{install.branch}" if install.branch else FLATPAK_APP_ID
    cmd = [flatpak_bin, "update", *scope_args, "-y", "--noninteractive", target]
    clean_env = clean_subprocess_env(env)
    try:
        res = runner(cmd, clean_env, timeout)
    except subprocess.TimeoutExpired:
        return {
            "ok": False,
            "updated": False,
            "version": install.version,
            "message": None,
            "error": "Flatpak update timed out",
        }
    except OSError as exc:
        return {
            "ok": False,
            "updated": False,
            "version": install.version,
            "message": None,
            "error": str(exc),
        }

    if res.returncode != 0:
        err = (res.stderr or res.stdout or "").strip() or "Flatpak update failed"
        return {
            "ok": False,
            "updated": False,
            "version": install.version,
            "message": None,
            "error": err,
        }

    after = detect_installation(flatpak_bin=flatpak_bin, runner=runner, env=env)
    changed = (after.commit != install.commit) or (after.version != install.version)
    return {
        "ok": True,
        "updated": changed,
        "version": after.version or install.version,
        "message": "Nightjar updated" if changed else "Nightjar is already up to date",
        "error": None,
    }


def build_launch_argv(
    host_ref: str | None = None,
    app_ref: str | None = None,
    *,
    branch: str | None = None,
    flatpak_bin: str = "flatpak",
) -> list[str]:
    """Build `flatpak run` argv targeting Nightjar's CLI (`stream` or `--host`)."""
    argv = [flatpak_bin, "run"]
    if branch and "\x00" not in branch:
        argv.append(f"--branch={branch}")
    argv.append(FLATPAK_APP_ID)

    clean_host = _clean_cli_arg(host_ref)
    clean_app = _clean_cli_arg(app_ref)

    if clean_host and clean_app:
        # Nightjar's `stream <host> <app>` resumes if already running and closes on stream end.
        argv.extend(["stream", clean_host, clean_app])
    elif clean_host:
        argv.extend(["--host", clean_host])
    return argv


def _clean_cli_arg(value: str | None) -> str | None:
    if value is None:
        return None
    stripped = value.strip()
    if not stripped or "\x00" in stripped:
        return None
    return stripped
