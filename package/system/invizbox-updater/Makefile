# SPDX-License-Identifier: GPL-2.0-only

include $(TOPDIR)/rules.mk

PKG_NAME:=invizbox-updater
PKG_VERSION:=1
PKG_RELEASE:=2
PKG_LICENSE:=GPL-2.0-only

include $(INCLUDE_DIR)/package.mk
include $(INCLUDE_DIR)/invizbox-rust.mk

define Package/invizbox-updater
  SECTION:=utils
  CATEGORY:=Utilities
  TITLE:=Signed InvizBox firmware updates
  DEPENDS:=@TARGET_sunxi_cortexa7 +curl +usign +ca-bundle +rpcd +luci-base
endef

Build/Prepare = $(InvizBox/Rust/Prepare)
Build/Compile = $(InvizBox/Rust/Compile)

define Package/invizbox-updater/install
	$(INSTALL_DIR) $(1)/usr/libexec/rpcd $(1)/etc/init.d \
		$(1)/usr/share/rpcd/acl.d $(1)/usr/share/luci/menu.d \
		$(1)/www/luci-static/resources/view/invizbox
	$(INSTALL_BIN) $(INVIZBOX_RUST_OUTPUT)/invizbox-updater $(1)/usr/libexec/invizbox-updater
	$(INSTALL_BIN) ./files/updater.rpc $(1)/usr/libexec/rpcd/invizbox.update
	$(INSTALL_BIN) ./files/updater.init $(1)/etc/init.d/invizbox-updater
	$(INSTALL_DATA) ./files/updater.acl.json $(1)/usr/share/rpcd/acl.d/invizbox-updater.json
	$(INSTALL_DATA) ./files/updater.menu.json $(1)/usr/share/luci/menu.d/invizbox-updater.json
	$(INSTALL_DATA) ./files/update.js $(1)/www/luci-static/resources/view/invizbox
endef

$(eval $(call BuildPackage,invizbox-updater))
