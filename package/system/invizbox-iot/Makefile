# SPDX-License-Identifier: GPL-2.0-only
include $(TOPDIR)/rules.mk

PKG_NAME:=invizbox-iot
PKG_VERSION:=1
PKG_RELEASE:=1

include $(INCLUDE_DIR)/package.mk

define Package/invizbox-iot
  SECTION:=net
  CATEGORY:=Network
  TITLE:=InvizBox isolated smart-home Wi-Fi
  DEPENDS:=+python3 +rpcd +firewall4 +luci-base
endef

define Build/Compile
endef

define Package/invizbox-iot/install
	$(INSTALL_DIR) $(1)/usr/libexec/rpcd $(1)/usr/share/rpcd/acl.d \
		$(1)/usr/share/luci/menu.d $(1)/www/luci-static/resources/view/invizbox
	$(INSTALL_BIN) ./files/iot.py $(1)/usr/libexec/rpcd/invizbox.iot
	$(INSTALL_DATA) ./files/iot.acl.json $(1)/usr/share/rpcd/acl.d/invizbox-iot.json
	$(INSTALL_DATA) ./files/iot.menu.json $(1)/usr/share/luci/menu.d/invizbox-iot.json
	$(INSTALL_DATA) ./files/iot.js $(1)/www/luci-static/resources/view/invizbox
endef

$(eval $(call BuildPackage,$(PKG_NAME)))
