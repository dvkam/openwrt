#!/usr/bin/python3
"""Check and install signed, board-specific InvizBox 2 firmware releases."""

from contextlib import contextmanager
import fcntl
import hashlib
import json
from pathlib import Path
import re
import stat
import subprocess
import sys
import tempfile
import time
from urllib.parse import urlsplit
from urllib.request import build_opener, HTTPRedirectHandler

BOARD = "invizbox,invizbox-2"
ABI = "invizbox-2-emmc-v1"
REPOSITORY = "https://github.com/dvkam/invizbox-firmware/releases"
INDEX = "invizbox-2-stable.json"
KEY = Path("/etc/invizbox-update.pub")
INSTALLED = Path("/etc/invizbox-release")
BOARD_FILE = Path("/tmp/sysinfo/board_name")
STATE = Path("/var/run/invizbox-updater")
SYSUPGRADE = "/sbin/sysupgrade"
INDEX_MAX = 8192
IMAGE_MAX = 256 * 1024 * 1024
CHECK_INTERVAL = 6 * 60 * 60


def check_url(url):
    address = urlsplit(url)
    if address.scheme != "https" or address.netloc not in {
        "github.com", "release-assets.githubusercontent.com", "objects.githubusercontent.com",
    }:
        raise ValueError("Update URL redirects outside GitHub HTTPS downloads.")


class ReleaseRedirect(HTTPRedirectHandler):
    def redirect_request(self, request, file, code, message, headers, new_url):
        check_url(new_url)
        return super().redirect_request(request, file, code, message, headers, new_url)


def download(url, destination, maximum):
    check_url(url)
    digest = hashlib.sha256()
    size = 0
    deadline = time.monotonic() + 600
    with build_opener(ReleaseRedirect()).open(url, timeout=15) as response:
        with destination.open("xb") as file:
            while block := response.read(64 * 1024):
                size += len(block)
                if size > maximum or time.monotonic() > deadline:
                    raise ValueError("Update download exceeded its size or time limit.")
                digest.update(block)
                file.write(block)
    return size, digest.hexdigest()


def version_parts(version):
    if not isinstance(version, str) or not re.fullmatch(r"v5(?:\.(?:0|[1-9][0-9]{0,5})){2}", version):
        raise ValueError("Expected a stable InvizBox firmware v5 version.")
    return tuple(map(int, version[1:].split(".")))


def parse_manifest(manifest, installed, now):
    if not isinstance(manifest, dict):
        raise ValueError("Invalid update index.")
    if (manifest.get("schema"), manifest.get("board"), manifest.get("abi"),
            manifest.get("channel")) != (1, BOARD, ABI, "stable"):
        raise ValueError("Update index targets a different device, layout, or channel.")
    if type(manifest.get("expires")) is not int or not now < manifest["expires"] <= now + 90 * 86400:
        raise ValueError("Update index expired or the router clock is incorrect.")
    tag = manifest.get("version")
    candidate = version_parts(tag)
    name = manifest.get("image")
    if not isinstance(name, str) or not re.fullmatch(
        r"InvizBox-2-v5\.[0-9]+\.[0-9]+-[A-Za-z0-9._-]+-sysupgrade\.bin", name,
    ) or not name.startswith(f"InvizBox-2-{tag}-"):
        raise ValueError("Unexpected update image name.")
    digest = manifest.get("sha256")
    if not isinstance(digest, str) or not re.fullmatch(r"[a-f0-9]{64}", digest):
        raise ValueError("Invalid update SHA-256.")
    size = manifest.get("bytes")
    if type(size) is not int or not 1 <= size <= IMAGE_MAX:
        raise ValueError("Invalid update image size.")
    return {"state": "available" if candidate > version_parts(installed) else "current", "version": tag}


def verified_release(directory):
    if BOARD_FILE.read_text().strip() != BOARD:
        raise ValueError("Updater requires InvizBox 2.")
    installed = INSTALLED.read_text().strip()
    version_parts(installed)
    if not KEY.is_file():
        raise ValueError("A trusted release key must be provisioned.")
    index = directory / INDEX
    signature = directory / (INDEX + ".sig")
    for item in (index, signature):
        download(f"{REPOSITORY}/latest/download/{item.name}", item, INDEX_MAX)
    subprocess.run(["usign", "-V", "-p", KEY, "-m", index, "-x", signature],
                   check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    manifest = json.loads(index.read_bytes())
    status = parse_manifest(manifest, installed, int(time.time()))
    return manifest, status | {"installed": installed}


@contextmanager
def install_lock():
    with (STATE / "install.lock").open("a") as file:
        fcntl.flock(file, fcntl.LOCK_EX | fcntl.LOCK_NB)
        yield file


def run_update(operation, expected=None):
    if operation == "install":
        version_parts(expected)
    with tempfile.TemporaryDirectory(dir=STATE) as folder:
        directory = Path(folder)
        manifest, status = verified_release(directory)
        if operation != "install":
            return status
        if status["state"] != "available" or status["version"] != expected:
            raise ValueError("The available release changed. Check again before installing.")
        path = directory / manifest["image"]
        url = f"{REPOSITORY}/download/{expected}/{path.name}"
        if download(url, path, manifest["bytes"]) != (manifest["bytes"], manifest["sha256"]):
            raise ValueError("Downloaded firmware size or SHA-256 differs.")
        subprocess.run([SYSUPGRADE, "-T", path], check=True,
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        # The stage2 process can read the image after the initiating process exits.
        staged = STATE / "sysupgrade.bin"
        path.replace(staged)
        save_status({"state": "rebooting", "version": expected})
        subprocess.run([SYSUPGRADE, staged], check=True, stdout=subprocess.DEVNULL)
        return {"state": "rebooting", "version": expected}


def update_result(operation, expected=None):
    try:
        return run_update(operation, expected)
    except subprocess.CalledProcessError:
        return {"state": "error", "message": "Signature verification or firmware validation failed."}
    except (OSError, ValueError) as error:
        return {"state": "error", "message": str(error)}


def save_status(result):
    with tempfile.NamedTemporaryFile(mode="w", dir=STATE, delete=False) as file:
        file.write(json.dumps(result))
    Path(file.name).replace(STATE / "status.json")


def start_worker(operation, version=None):
    if operation == "install":
        version_parts(version)
    pending = {"state": "installing" if operation == "install" else "checking"}
    with install_lock() as lock:
        worker = [sys.executable, __file__, f"{operation}-worker"]
        if version:
            worker.append(version)
        save_status(pending)
        try:
            subprocess.Popen(worker, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                             stderr=subprocess.DEVNULL, start_new_session=True,
                             pass_fds=(lock.fileno(),))
        except OSError:
            save_status({"state": "error", "message": "Unable to start the update worker."})
            raise
    return pending


def main():
    STATE.mkdir(mode=0o700, exist_ok=True)
    metadata = STATE.lstat()
    if not stat.S_ISDIR(metadata.st_mode) or metadata.st_uid != 0 or stat.S_IMODE(metadata.st_mode) != 0o700:
        raise SystemExit("Updater needs a private runtime directory owned by root.")
    if len(sys.argv) < 2:
        raise SystemExit("Specify an update action.")
    command, *args = sys.argv[1:]
    if command == "watch":
        while True:
            try:
                with install_lock():
                    save_status(update_result("check"))
            except BlockingIOError:
                pass
            time.sleep(CHECK_INTERVAL)
    if command == "status":
        status = STATE / "status.json"
        result = json.loads(status.read_text()) if status.exists() else {"state": "unknown"}
        if INSTALLED.is_file():
            result["installed"] = INSTALLED.read_text().strip()
        if result["state"] in ("checking", "installing"):
            try:
                with install_lock():
                    result = {"state": "unknown", "installed": result.get("installed")}
            except BlockingIOError:
                pass
        print(json.dumps(result))
        return
    if command in ("check", "install"):
        try:
            print(json.dumps(start_worker(command, args[0] if args else None)))
        except BlockingIOError:
            print('{"state":"error","message":"Another update operation is running."}')
        except (OSError, ValueError) as error:
            result = {"state": "error", "message": str(error)}
            print(json.dumps(result))
        return
    if command == "install-worker":
        save_status(update_result("install", args[0]))
        return
    if command == "check-worker":
        save_status(update_result("check"))
        return
    raise SystemExit("Unknown update action.")


if __name__ == "__main__":
    main()
