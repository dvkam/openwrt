# SPDX-License-Identifier: GPL-2.0-only

INVIZBOX_RUST_VERSION:=1.100.1
INVIZBOX_RUST_TARGET:=armv7-unknown-linux-musleabihf
INVIZBOX_CARGO?=cargo +$(INVIZBOX_RUST_VERSION)

define InvizBox/Rust/Prepare
	$(INSTALL_DIR) $(PKG_BUILD_DIR)
	$(CP) ./Cargo.toml ./Cargo.lock ./src $(PKG_BUILD_DIR)/
	cd $(PKG_BUILD_DIR) && $(INVIZBOX_CARGO) fetch --locked --target $(INVIZBOX_RUST_TARGET)
endef

define InvizBox/Rust/Compile
	cd $(PKG_BUILD_DIR) && \
		CARGO_TARGET_DIR=$(PKG_BUILD_DIR)/target \
		CARGO_TARGET_ARMV7_UNKNOWN_LINUX_MUSLEABIHF_LINKER="$(TARGET_CC_NOCACHE)" \
		CARGO_TARGET_ARMV7_UNKNOWN_LINUX_MUSLEABIHF_RUSTFLAGS="-Ctarget-cpu=cortex-a7 -Clink-arg=-mfloat-abi=hard" \
		$(INVIZBOX_CARGO) build --frozen --release --target $(INVIZBOX_RUST_TARGET)
endef

INVIZBOX_RUST_OUTPUT = $(PKG_BUILD_DIR)/target/$(INVIZBOX_RUST_TARGET)/release
