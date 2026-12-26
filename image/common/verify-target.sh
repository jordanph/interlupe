#!/bin/sh
set -eu

target=$1
board=$2
case "$board" in
    zero2w)
        wifi_files='brcmfmac43430-sdio.raspberrypi,model-zero-2-w.bin
brcmfmac43430-sdio.raspberrypi,model-zero-2-w.txt
brcmfmac43430b0-sdio.raspberrypi,model-zero-2-w.bin
brcmfmac43430b0-sdio.raspberrypi,model-zero-2-w.txt'
        ;;
    *) echo "Unknown image board: $board" >&2; exit 2 ;;
esac

for file in $wifi_files; do
    if [ ! -e "$target/lib/firmware/brcm/$file" ]; then
        echo "Missing $board wireless firmware: $file" >&2
        exit 1
    fi
done

for path in \
    /usr/libexec/video-sync-launch /usr/libexec/video-sync-updater /sbin/switch_root \
    /bin/busybox /lib/ld-linux-armhf.so.3 /usr/bin/video-sync /usr/bin/ffprobe \
    /usr/sbin/fbset /sbin/fbsplash /etc/init.d/S12boot-splash \
    /usr/libexec/video-sync-splash /usr/share/video-sync/boot-splash.ppm.gz \
    /usr/share/video-sync/wifi-error.ppm.gz \
    /usr/share/video-sync/dhcp-error.ppm.gz \
    /usr/share/video-sync/setup-error.ppm.gz \
    /usr/share/video-sync/network-error.ppm.gz \
    /usr/share/video-sync/video-error.ppm.gz \
    /usr/share/video-sync/display-error.ppm.gz \
    /usr/libexec/video-sync-private-wifi /usr/sbin/iw /usr/sbin/wpa_cli \
    /usr/sbin/hostapd /usr/bin/hostapd_cli \
    /usr/libexec/video-sync-developer /usr/libexec/video-sync-ssh /usr/bin/video-debug /usr/bin/sha256sum \
    /usr/sbin/wpa_supplicant /usr/sbin/sshd /usr/bin/rsync /usr/bin/ssh-keygen \
    /usr/sbin/udhcpd /sbin/zcip /usr/libexec/video-sync-link-local /sbin/ip /sbin/udhcpc /usr/sbin/avahi-daemon /usr/lib/libnss_mdns4_minimal.so.2 \
    /lib/firmware/regulatory.db /lib/firmware/regulatory.db.p7s \
    /usr/libexec/gstreamer-1.0/gst-plugin-scanner \
    /usr/lib/gstreamer-1.0/libgstcoreelements.so \
    /usr/lib/gstreamer-1.0/libgstapp.so \
    /usr/lib/gstreamer-1.0/libgstisomp4.so \
    /usr/lib/gstreamer-1.0/libgstvideoparsersbad.so \
    /usr/lib/gstreamer-1.0/libgstvideo4linux2.so \
    /usr/share/alsa/alsa.conf /usr/share/alsa/cards/vc4-hdmi.conf /usr/share/alsa/pcm/hdmi.conf \
    /usr/lib/gstreamer-1.0/libgstalsa.so \
    /usr/lib/gstreamer-1.0/libgstaudioconvert.so \
    /usr/lib/gstreamer-1.0/libgstaudioresample.so \
    /usr/lib/gstreamer-1.0/libgstaudioparsers.so \
    /usr/lib/gstreamer-1.0/libgstlibav.so \
    /usr/lib/gstreamer-1.0/libgstkms.so; do
    if [ ! -e "$target$path" ]; then
        echo "Missing $board runtime file: $path" >&2
        exit 1
    fi
done

grep -Eq '^hosts:.*mdns4_minimal' "$target/etc/nsswitch.conf"

if [ "$board" = zero2w ]; then
    grep -Fxq 'options brcmfmac feature_disable=0x02000' \
        "$target/etc/modprobe.d/99-video-sync-wifi.conf"
fi

readelf -l "$target/usr/bin/video-sync" |
    grep -Fq 'Requesting program interpreter: /lib/ld-linux-armhf.so.3'

# The decoder and network drivers must be available to coldplug.
for module in snd-soc-hdmi-codec bcm2835-codec brcmfmac vc4 r8152 asix ax88179_178a; do
    if ! find "$target/lib/modules" -name "$module.ko*" -print -quit | grep -q .; then
        echo "Missing $board kernel module: $module" >&2
        exit 1
    fi
done
