# Signed InvizBox 2 updates

The updater checks GitHub Releases at startup and every six hours.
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
