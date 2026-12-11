# Signed InvizBox 2 updates

OpenWrt cron runs a one-shot release check at minute 23 every six hours.
The init script also starts a check at boot. Checks and interactive installs
share an operation lock, and the worker exits after each operation.
System > InvizBox updates shows the installed version and offers an
install button for an eligible stable build. An administrator confirms
the reboot. The installer verifies the index, image size, SHA-256, and
the OpenWrt upgrade preflight before handing the image to sysupgrade.

The firmware build must provision the trusted usign public key at
/etc/invizbox-update.pub and its stable tag at /etc/invizbox-release.
Keep the signing key off the router. Run scripts/invizbox-2/sign-update.py
with fwtool and usign on PATH and pass the stable qualification record
and its build commit. Upload the
generated index and signature with the exact image to the stable GitHub
release. Refresh the index before its 60-day expiry.

The board port currently rejects sysupgrade. The install action depends on
a qualified eMMC image and an enabled board upgrade path. The signing key
and stable release integration are deployment steps. The test key belongs
only in local fixtures.

Install the pinned build-host toolchain before building the OpenWrt package.
Run rustup toolchain install 1.100.1 --profile minimal --target armv7-unknown-linux-musleabihf
and make Cargo available on the build host's PATH. Cargo fetches the locked
dependencies during package preparation and builds offline. On the router,
the standalone updater uses OpenWrt curl, usign, and sysupgrade.
