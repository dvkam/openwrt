"""Checked UCI edits shared by the InvizBox network setup pages."""

import fcntl
import json
import os
from pathlib import Path
import shutil
import stat
import subprocess
import tempfile

CONFIG = Path("/etc/config")
LOCK = Path("/var/run/invizbox-network.lock")


def radios():
    result = subprocess.run(["ubus", "call", "network.wireless", "status"], text=True,
                            capture_output=True, timeout=5, check=True)
    return sorted(json.loads(result.stdout))


def checked_edits(sections, activate):
    packages = list(sections)
    with LOCK.open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        with tempfile.TemporaryDirectory(dir=CONFIG.parent) as folder:
            stage = Path(folder) / "staged"
            stage.mkdir(mode=0o700)
            delta = Path(folder) / "delta"
            delta.mkdir(mode=0o700)
            originals = {}
            for package in packages:
                live = CONFIG / package
                if Path("/tmp/.uci", package).exists():
                    raise ValueError(f"Save or discard pending {package} edits first.")
                if not stat.S_ISREG(live.lstat().st_mode):
                    raise ValueError(f"{package} is not a regular configuration file.")
                originals[package] = live.read_bytes()
                shutil.copy2(live, stage / package)
            prefix = ["uci", "-c", stage, "-C", stage, "-t", delta]
            for package, updates in sections.items():
                for section, (kind, fields) in updates.items():
                    target = f"{package}.{section}"
                    found = subprocess.run(prefix + ["-q", "get", target], capture_output=True,
                                           text=True, timeout=5)
                    if found.returncode == 0 and found.stdout.strip() != kind:
                        raise ValueError(f"Configuration section {section} has a different type.")
                    subprocess.run(prefix + ["set", f"{target}={kind}"], capture_output=True,
                                   timeout=5, check=True)
                    for key, value in fields.items():
                        subprocess.run(prefix + ["set", f"{target}.{key}={value}"], capture_output=True,
                                       timeout=5, check=True)
                subprocess.run(prefix + ["commit", package], capture_output=True, timeout=5, check=True)
            for package in packages:
                if (CONFIG / package).read_bytes() != originals[package] or Path("/tmp/.uci", package).exists():
                    raise ValueError("Network configuration changed. Retry after saving the other edits.")
            replaced = []
            try:
                for package in packages:
                    live = CONFIG / package
                    saved = Path(folder) / package
                    shutil.copy2(live, saved)
                    os.chmod(stage / package, live.stat().st_mode & 0o777)
                    (stage / package).replace(live)
                    replaced.append((live, saved))
                activate()
            except (OSError, ValueError, subprocess.SubprocessError):
                for live, saved in reversed(replaced):
                    saved.replace(live)
                if replaced:
                    try:
                        activate()
                    except (OSError, subprocess.SubprocessError):
                        pass
                raise
