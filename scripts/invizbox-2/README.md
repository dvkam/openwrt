# InvizBox 2 recovery rehearsal

The stock capture and the rebuilt 4.4.1 image use a DOS partition table with
512-byte sectors. Partition 1 is the 20 MiB FAT boot filesystem. Partition 2
is the 256 MiB private filesystem. Partition 3 is the 256 MiB system area.
The Sunxi SPL starts at byte 8192 in the eMMC user area.

Use python3 recovery.py with Python 3.8 or newer to verify a gzip or raw backup. Pass the original decompressed
byte count and SHA-256 from the capture log. Use the boot, system, and output
options to rehearse replacing the two firmware partitions in a new file.
The tool checks partition signatures and sizes. It accepts regular files
only and publishes the completed output with mode 0600 on a Linux
filesystem. It refuses to overwrite an existing output. Keep disk copies
private. They contain the device's private partition.

The candidate boot partition must match the installed bootloader. The vendor
boot script reads uImage and dtb from the first partition and mounts the
third partition as its root filesystem. The RAM FIT from the board port
still needs its own boot test and cannot serve as this boot partition.

Hardware qualification requires a verified recovery transport, a RAM boot,
and a restore test. Record how to restore the stock eMMC user area and boot
partitions. Then test the candidate and verify that the partition table,
SPL area, private partition, and device identity are intact. The board port's
device upgrade guard stays active until those checks pass.
