VIDEO_SYNC_VERSION = $(VIDEO_SYNC_SOURCE_HASH)
VIDEO_SYNC_SITE = $(BR2_EXTERNAL_VIDEO_SYNC_PATH)/..
VIDEO_SYNC_SITE_METHOD = local
VIDEO_SYNC_OVERRIDE_SRCDIR_RSYNC_EXCLUSIONS = \
	--include=/Cargo.toml --include=/Cargo.lock --include=/src/*** --exclude='*'
VIDEO_SYNC_DEPENDENCIES = host-rustc host-pkgconf gstreamer1 gst1-plugins-base

# Local sources bypass the vendoring step in cargo-package. Cargo.lock pins the
# registry dependencies and Cargo validates each downloaded crate's checksum.
define VIDEO_SYNC_BUILD_CMDS
	cd $(@D) && $(TARGET_MAKE_ENV) $(TARGET_CONFIGURE_OPTS) $(PKG_CARGO_ENV) \
		PKG_CONFIG_ALLOW_CROSS=1 cargo build --locked --release --features gstreamer
endef

define VIDEO_SYNC_INSTALL_TARGET_CMDS
	$(INSTALL) -D -m 0755 $(@D)/target/$(RUSTC_TARGET_NAME)/release/video-sync \
		$(TARGET_DIR)/usr/bin/video-sync
endef

$(eval $(generic-package))
