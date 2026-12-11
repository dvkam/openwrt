#!/usr/bin/env python3
"""Sign the InvizBox 2 stable release index for GitHub Releases."""

import argparse
import hashlib
import json
from pathlib import Path
import runpy
import subprocess
import tempfile
import time

CHECKER = Path(__file__).resolve().parents[2] / "package/system/invizbox-updater/files/updater.py"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("version")
    parser.add_argument("image", type=Path)
    parser.add_argument("--key", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True, help="New directory for the signed index")
    args = parser.parse_args()
    updater = runpy.run_path(str(CHECKER))
    with tempfile.TemporaryDirectory() as directory:
        metadata = Path(directory) / "metadata.json"
        subprocess.run(["fwtool", "-q", "-i", metadata, args.image], check=True)
        parsed = json.loads(metadata.read_bytes())
        key = "supported_devices" if parsed.get("compat_version", "1.0") == "1.0" else "new_supported_devices"
        if updater["BOARD"] not in parsed.get(key, []):
            raise SystemExit("Firmware image metadata does not support InvizBox 2.")
    with args.image.open("rb") as file:
        if file.read(4) == bytes.fromhex("d00dfeed"):
            raise SystemExit("RAM-only FIT images are not sysupgrade images.")
        file.seek(0)
        digest = hashlib.file_digest(file, "sha256").hexdigest()
    now = int(time.time())
    manifest = {"schema": 1, "board": updater["BOARD"], "abi": updater["ABI"], "channel": "stable",
                "version": args.version, "image": args.image.name, "expires": now + 60 * 86400,
                "bytes": args.image.stat().st_size, "sha256": digest}
    updater["parse_manifest"](manifest, args.version, now)
    args.output.mkdir(mode=0o700)
    index = args.output / updater["INDEX"]
    index.write_text(json.dumps(manifest, sort_keys=True) + "\n", encoding="utf-8")
    subprocess.run(["usign", "-S", "-s", args.key, "-m", index, "-x", str(index) + ".sig"], check=True)


if __name__ == "__main__":
    main()
