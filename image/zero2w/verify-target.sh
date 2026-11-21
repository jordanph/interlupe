#!/bin/sh
set -eu

target=$1
for path in \
    /bin/busybox /lib/ld-linux-armhf.so.3 /usr/bin/video-sync /usr/bin/ffprobe \
    /usr/sbin/fbset /sbin/fbsplash /etc/init.d/S12boot-splash \
    /usr/share/video-sync/boot-splash.ppm.gz \
    /usr/sbin/wpa_supplicant /usr/sbin/sshd /usr/bin/rsync /usr/bin/ssh-keygen \
    /usr/sbin/avahi-daemon /usr/lib/libnss_mdns4_minimal.so.2 \
    /lib/firmware/regulatory.db /lib/firmware/regulatory.db.p7s \
    /lib/firmware/brcm/brcmfmac43430-sdio.raspberrypi,model-zero-2-w.bin \
    /lib/firmware/brcm/brcmfmac43430-sdio.raspberrypi,model-zero-2-w.txt \
    /lib/firmware/brcm/brcmfmac43430b0-sdio.raspberrypi,model-zero-2-w.bin \
    /lib/firmware/brcm/brcmfmac43430b0-sdio.raspberrypi,model-zero-2-w.txt \
    /usr/libexec/gstreamer-1.0/gst-plugin-scanner \
    /usr/lib/gstreamer-1.0/libgstcoreelements.so \
    /usr/lib/gstreamer-1.0/libgstapp.so \
    /usr/lib/gstreamer-1.0/libgstisomp4.so \
    /usr/lib/gstreamer-1.0/libgstvideoparsersbad.so \
    /usr/lib/gstreamer-1.0/libgstvideo4linux2.so \
    /usr/lib/gstreamer-1.0/libgstkms.so; do
    if [ ! -e "$target$path" ]; then
        echo "Missing Zero 2 W runtime file: $path" >&2
        exit 1
    fi
done

grep -Eq '^hosts:.*mdns4_minimal' "$target/etc/nsswitch.conf"

readelf -l "$target/usr/bin/video-sync" |
    grep -Fq 'Requesting program interpreter: /lib/ld-linux-armhf.so.3'

# The decoder and wireless driver must be available to coldplug.
for module in bcm2835-codec brcmfmac vc4; do
    if ! find "$target/lib/modules" -name "$module.ko*" -print -quit | grep -q .; then
        echo "Missing Zero 2 W kernel module: $module" >&2
        exit 1
    fi
done
