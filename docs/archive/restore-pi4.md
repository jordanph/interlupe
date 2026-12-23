# Restoring Raspberry Pi 4 Model B support

Video Sync targets the Zero 2 W to keep hardware costs low for each screen.
The previous Pi 4 image shared the ARMv7 hard-float player and H.264 media
contract. Physical validation was still pending when support was removed.

## Recover the board files

The last reference snapshot is `b109e9ababec26bd821a5158f079c3e46d0661bf`.
On a development branch, recover the board files and compare the two historical
configurations to separate hardware differences from later software changes.

```sh
ref=b109e9ababec26bd821a5158f079c3e46d0661bf
git restore --source="$ref" -- image/configs/video_sync_pi4_defconfig image/pi4
git diff "$ref":image/configs/video_sync_zero2w_defconfig "$ref":image/configs/video_sync_pi4_defconfig
```

Apply the hardware differences to the current package selection and kernel
fragments. Keep the current provisioning labels and runtime checks.

- Restore the `boot-image-pi4` make target and the `pi4` branches in
  `tools/boot-image.sh` and `image/build.sh`. Isolate `output-pi4` and export
  to `artifacts/boot-image/pi4/` so the two builds cannot overwrite each other.
- Use the bcm2711 kernel configuration, `bcm2711-rpi-4-b.dtb`, matched
  `start4.elf` and `fixup4.dat`, and the `vc4-kms-v3d-pi4` overlay.
  Verify the boot partition contents against `config.txt` and `genimage.cfg`.
- Keep MBR signature `0x56535034`, root PARTUUID `56535034-02` in the kernel
  command line and data PARTUUID `56535034-03` in `image/common/post-build.sh`.
  Check BCM43455 firmware, NVRAM, CLM and built-in GENET Ethernet in
  `image/common/verify-target.sh`. Keep the Zero 2 W radio workaround scoped
  to that board.

## Installer and release checks

1. Restore the board identity, signature, slug and per-player selector under
   `installer/src`. Require a matching base for each selected board. Test
   rejection in both directions even with valid checksums, then inspect
   mixed Wi-Fi and Ethernet exports using real images.
2. Extend the build workflow, packager and promotion allowlist together.
   Include both assets in one signed manifest. Test old Zero-only caches,
   missing assets, interrupted downloads and offline use before promotion.
3. Cold-boot each model, verify DHCP and private Wi-Fi, and check 1080p30
   H.264 playback using `v4l2h264dec` and KMS. Test mixed pairs through late
   joins, loop boundaries, network loss and power cycles. Measure visible
   HDMI continuity and alignment independently of decoder counters.
4. Update the installer guide, hardware costs and website after validation.
