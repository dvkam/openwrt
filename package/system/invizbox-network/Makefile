# SPDX-License-Identifier: GPL-2.0-only
include $(TOPDIR)/rules.mk

PKG_NAME:=invizbox-network
PKG_VERSION:=1
PKG_RELEASE:=1

include $(INCLUDE_DIR)/package.mk

define Package/invizbox-network
  SECTION:=net
  CATEGORY:=Network
  TITLE:=InvizBox network setup and diagnostics
  DEPENDS:=+python3 +rpcd +luci-base
endef

define Build/Compile
endef

define Package/invizbox-network/install
	$(INSTALL_DIR) $(1)/usr/libexec/rpcd $(1)/usr/share/rpcd/acl.d \
		$(1)/usr/share/luci/menu.d $(1)/www/luci-static/resources/view/invizbox
	$(INSTALL_BIN) ./files/network.py $(1)/usr/libexec/rpcd/invizbox.network
	$(INSTALL_DATA) ./files/invizbox_config.py $(1)/usr/libexec/invizbox_config.py
	$(INSTALL_DATA) ./files/network.acl.json $(1)/usr/share/rpcd/acl.d/invizbox-network.json
	$(INSTALL_DATA) ./files/network.menu.json $(1)/usr/share/luci/menu.d/invizbox-network.json
	$(INSTALL_DATA) ./files/network.js $(1)/www/luci-static/resources/view/invizbox
endef

$(eval $(call BuildPackage,$(PKG_NAME)))
