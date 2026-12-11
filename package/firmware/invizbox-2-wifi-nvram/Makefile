# SPDX-License-Identifier: GPL-2.0-or-later

include $(TOPDIR)/rules.mk

PKG_NAME:=invizbox-2-wifi-nvram
PKG_RELEASE:=1

include $(INCLUDE_DIR)/package.mk

define Package/invizbox-2-wifi-nvram
  SECTION:=firmware
  CATEGORY:=Firmware
  TITLE:=InvizBox 2 SDIO Wi-Fi calibration
  DEPENDS:=@TARGET_sunxi_cortexa7
endef

define Download/cyw4354_nvram
  FILE:=cyfmac4354-sdio.1BB.txt
  URL:=@GITHUB/murata-wireless/cyw-fmac-nvram/61b41349b5aa95227b4d2562e0d0a06ca97a6959/
  HASH:=5ce686f94538c9fc3f8c328978869e36604400a39fa45751572627d29e41f0b7
endef
$(eval $(call Download,cyw4354_nvram))

define Download/cyw4356_nvram
  FILE:=brcmfmac4356-sdio.txt
  URL:=@GITHUB/khadas/fenix/022fdc3a1333d2d16f84c2e59e4507c92a668a3d/archives/hwpacks/wlan-firmware/brcm/
  HASH:=205af14e8e98acc858d729e3a8161c035fee2c186146a42d58bb0137b9c3c360
endef
$(eval $(call Download,cyw4356_nvram))

define Build/Compile
endef

define Package/invizbox-2-wifi-nvram/install
	$(INSTALL_DIR) $(1)/lib/firmware/brcm
	$(INSTALL_DATA) $(DL_DIR)/cyfmac4354-sdio.1BB.txt \
		$(1)/lib/firmware/brcm/brcmfmac4354-sdio.invizbox,invizbox-2.txt
	$(INSTALL_DATA) $(DL_DIR)/brcmfmac4356-sdio.txt \
		$(1)/lib/firmware/brcm/brcmfmac4356-sdio.invizbox,invizbox-2.txt
endef

$(eval $(call BuildPackage,invizbox-2-wifi-nvram))
