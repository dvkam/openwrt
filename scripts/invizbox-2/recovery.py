#!/usr/bin/env python3
"""Check an InvizBox 2 backup or rehearse an upgrade on a new regular file."""

import argparse
from contextlib import contextmanager, ExitStack
import gzip
import hashlib
import os
import re
from pathlib import Path
import stat
import struct
import tempfile

SECTOR = 512
CHUNK = 1024 * 1024
# Partition type, first LBA and sector count on the vendor eMMC layout.
LAYOUT = ((0x0C, 2048, 40960), (0x83, 45056, 524288), (0x83, 571392, 524288))
SPL_OFFSET = 8192 + 4


@contextmanager
def input_file(path):
    descriptor = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    with os.fdopen(descriptor, "rb") as file:
        if not stat.S_ISREG(os.fstat(file.fileno()).st_mode):
            raise ValueError(f"{path} must be a regular file.")
        if file.read(2) == b"\x1f\x8b":
            file.seek(0)
            with gzip.GzipFile(fileobj=file) as stream:
                yield stream
        else:
            file.seek(0)
            yield file


def verify_layout(stream):
    stream.seek(0)
    mbr = stream.read(SECTOR)
    if len(mbr) != SECTOR or mbr[510:] != b"\x55\xaa":
        raise ValueError("Missing MBR signature.")
    table = mbr[446:510]
    layout = tuple(struct.unpack_from("<B3xII", table, offset + 4) for offset in range(0, 48, 16))
    if layout != LAYOUT or table[48:] != bytes(16):
        raise ValueError("Partition table does not match the InvizBox 2 vendor layout.")
    stream.seek(SPL_OFFSET)
    if stream.read(8) != b"eGON.BT0":
        raise ValueError("Missing Sunxi SPL header.")
    stream.seek(0)


def extent(partition):
    _, start, count = LAYOUT[partition - 1]
    return start * SECTOR, count * SECTOR


def copy_backup(backup, expected_size, output=None):
    """Read to EOF to validate gzip integrity and hash the decompressed bytes."""
    digest = hashlib.sha256()
    size = 0
    while block := backup.read(CHUNK):
        digest.update(block)
        size += len(block)
        if size > expected_size:
            raise ValueError("Backup exceeds the captured length.")
        if output is not None:
            if block.count(0) == len(block):
                output.seek(len(block), 1)
            else:
                output.write(block)
    end, length = extent(3)
    if size < end + length:
        raise ValueError("Backup ends before the system partition.")
    if output is not None:
        output.truncate(size)
    return size, digest.hexdigest()


def stage_partition(stack, path, number):
    _, length = extent(number)
    payload = stack.enter_context(tempfile.TemporaryFile(dir=path.parent))
    with input_file(path) as source:
        size = 0
        while block := source.read(CHUNK):
            size += len(block)
            if size > length:
                raise ValueError(f"Payload exceeds partition {number}.")
            payload.write(block)
    if not size:
        raise ValueError(f"Partition {number} payload is empty.")
    if number == 1:
        payload.seek(510)
        if payload.read(2) != b"\x55\xaa":
            raise ValueError("Boot payload lacks a FAT boot-sector signature.")
    else:
        payload.seek(0)
        if payload.read(4) != b"hsqs":
            raise ValueError("System payload lacks a SquashFS signature.")
    payload.seek(0)
    return payload, size


def replace_partition(output, partition, payload, size):
    start, length = extent(partition)
    output.seek(start)
    while block := payload.read(CHUNK):
        output.write(block)
    remaining = length - size
    zeroes = bytes(CHUNK)
    while remaining:
        count = min(remaining, CHUNK)
        output.write(zeroes[:count])
        remaining -= count


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("backup", type=Path)
    parser.add_argument("--bytes", type=int, required=True, help="Expected decompressed backup size")
    parser.add_argument("--sha256", required=True, help="Expected decompressed SHA-256 from the capture log")
    parser.add_argument("--output", type=Path, help="New regular disk file for a rehearsal")
    parser.add_argument("--boot", type=Path, help="Candidate FAT partition image")
    parser.add_argument("--system", type=Path, help="Candidate SquashFS partition image")
    args = parser.parse_args()
    start, length = extent(3)
    if args.bytes < start + length or not re.fullmatch(r"[a-f0-9]{64}", args.sha256):
        parser.error("Provide the original decompressed size and lowercase SHA-256.")
    if any((args.output, args.boot, args.system)) and not all((args.output, args.boot, args.system)):
        parser.error("--output, --boot, and --system must be used together")
    with ExitStack() as stack:
        backup = stack.enter_context(input_file(args.backup))
        verify_layout(backup)
        if args.output is None:
            if copy_backup(backup, args.bytes) != (args.bytes, args.sha256):
                raise ValueError("Backup length or SHA-256 differs.")
            print("Backup layout, length, SHA-256 and Sunxi SPL header verified.")
            return

        if os.path.lexists(args.output):
            raise FileExistsError(f"{args.output} already exists.")
        boot, boot_size = stage_partition(stack, args.boot, 1)
        system, system_size = stage_partition(stack, args.system, 3)
        with tempfile.TemporaryDirectory(dir=args.output.parent) as directory:
            staged = Path(directory) / "disk"
            with staged.open("xb") as output:
                os.fchmod(output.fileno(), 0o600)
                if copy_backup(backup, args.bytes, output) != (args.bytes, args.sha256):
                    raise ValueError("Backup length or SHA-256 differs.")
                replace_partition(output, 3, system, system_size)
                replace_partition(output, 1, boot, boot_size)
                output.flush()
                os.fsync(output.fileno())
            args.output.hardlink_to(staged)
        print("Rehearsal complete. Replaced only partitions 1 and 3 in the new disk file.")


if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError, EOFError) as error:
        raise SystemExit(str(error)) from None
