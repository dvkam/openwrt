# SPDX-License-Identifier: GPL-2.0-only

include $(TOPDIR)/rules.mk

PKG_NAME:=invizbox-updater
PKG_VERSION:=1
PKG_RELEASE:=1

include $(INCLUDE_DIR)/package.mk

define Package/invizbox-updater
  SECTION:=utils
  CATEGORY:=Utilities
  TITLE:=Signed InvizBox firmware updates
  DEPENDS:=+python3 +usign +ca-bundle +rpcd +luci-base
endef

define Build/Compile
endef

define Package/invizbox-updater/install
	$(INSTALL_DIR) $(1)/usr/libexec/rpcd $(1)/etc/init.d \
		$(1)/usr/share/rpcd/acl.d $(1)/usr/share/luci/menu.d \
		$(1)/www/luci-static/resources/view/invizbox
	$(INSTALL_BIN) ./files/updater.py $(1)/usr/libexec/invizbox-updater
	$(INSTALL_BIN) ./files/updater.rpc $(1)/usr/libexec/rpcd/invizbox.update
	$(INSTALL_BIN) ./files/updater.init $(1)/etc/init.d/invizbox-updater
	$(INSTALL_DATA) ./files/updater.acl.json $(1)/usr/share/rpcd/acl.d/invizbox-updater.json
	$(INSTALL_DATA) ./files/updater.menu.json $(1)/usr/share/luci/menu.d/invizbox-updater.json
	$(INSTALL_DATA) ./files/update.js $(1)/www/luci-static/resources/view/invizbox
endef

$(eval $(call BuildPackage,invizbox-updater))
