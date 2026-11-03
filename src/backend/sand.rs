//! Pi KMS SAND128 import: adapt metadata, never map or copy pixel memory.
use anyhow::{Context, Result, ensure};
use gstreamer as gst;
use gstreamer_video::{VideoFormat, VideoMeta};

const SAND128: &str = "NV12:0x0700000000000004";

fn pitches(width: u32, height: u32, strides: &[i32]) -> Result<[i32; 2]> {
    ensure!(
        width > 0 && height > 0 && strides.len() == 2,
        "invalid SAND dimensions/planes"
    );
    let mut result = [0; 2];
    for (plane, (&stride, pitch)) in strides.iter().zip(&mut result).enumerate() {
        // GST_VIDEO_TILE_MAKE_STRIDE packs X tile count into the low 16 bits,
        // Y tile count into the high 16. NV12_128C8 tiles are 128x8 for Y,
        // and 128x4 for UV. DRM's parameter-zero SAND modifier expects each
        // plane's column height in its pitch, not this packed tile geometry.
        let packed = stride as u32;
        let columns = packed & 0xffff;
        let rows = (packed >> 16) * if plane == 0 { 8 } else { 4 };
        let visible_rows = if plane == 0 {
            height
        } else {
            height.div_ceil(2)
        };
        ensure!(
            stride > 0 && columns * 128 >= width && rows >= visible_rows,
            "invalid SAND tile geometry for plane {plane}"
        );
        *pitch = i32::try_from(rows)?;
    }
    Ok(result)
}

pub(super) fn kms_buffer(sample: &gst::Sample) -> Result<gst::Buffer> {
    let mut buffer = sample
        .buffer()
        .context("display sample has no buffer")?
        .copy();
    let caps = sample.caps().context("display sample has no caps")?;
    let structure = caps.structure(0).context("display sample has empty caps")?;
    let is_sand = caps
        .features(0)
        .is_some_and(|f| f.contains("memory:DMABuf"))
        && structure
            .get::<String>("format")
            .is_ok_and(|f| f == "DMA_DRM")
        && structure
            .get::<String>("drm-format")
            .is_ok_and(|f| f == SAND128);
    if !is_sand {
        return Ok(buffer);
    }
    let buffer_ref = buffer.get_mut().context("display buffer is not writable")?;
    let meta = buffer_ref
        .meta_mut::<VideoMeta>()
        .context("SAND frame has no VideoMeta")?;
    ensure!(
        meta.format().to_str() == "NV12_128C8",
        "unsupported SAND VideoMeta format"
    );
    let (width, height) = (meta.width(), meta.height());
    let corrected = pitches(width, height, meta.stride())?;
    replace_video_meta(buffer_ref, corrected)?;
    Ok(buffer)
}

fn replace_video_meta(buffer: &mut gst::BufferRef, corrected: [i32; 2]) -> Result<()> {
    let meta = buffer
        .meta_mut::<VideoMeta>()
        .context("missing SAND VideoMeta")?;
    let (width, height) = (meta.width(), meta.height());
    let offsets = meta.offset().to_vec();
    let flags = meta.video_frame_flags();
    // Only replace the metadata on our shallow copy. The decoder's sample,
    // offsets, DMA-BUF ownership and pool layout remain untouched. KMS uses
    // the DRM caps modifier for tiling and these per-plane column pitches.
    meta.remove()?;
    VideoMeta::add_full(
        buffer,
        flags,
        VideoFormat::Nv12,
        width,
        height,
        &offsets,
        &corrected,
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use gstreamer_video::VideoFrameFlags;

    #[test]
    fn replacing_display_metadata_preserves_decoder_pool_and_memory() {
        gst::init().unwrap();
        let mut original = gst::Buffer::with_size(1280 * 720 * 3 / 2).unwrap();
        VideoMeta::add_full(
            original.get_mut().unwrap(),
            VideoFrameFlags::empty(),
            VideoFormat::Nv12,
            1280,
            720,
            &[0, 1280 * 720],
            &[0x005a000a; 2],
        )
        .unwrap();
        let mut display = original.copy();
        replace_video_meta(display.get_mut().unwrap(), [720, 360]).unwrap();
        assert_eq!(
            original.meta::<VideoMeta>().unwrap().stride(),
            &[0x005a000a; 2]
        );
        let meta = display.meta::<VideoMeta>().unwrap();
        assert_eq!(meta.stride(), &[720, 360]);
        assert_eq!(meta.offset(), &[0, 1280 * 720]);
        assert_eq!(display.n_memory(), original.n_memory());
        assert_eq!(
            display.peek_memory(0).as_ptr(),
            original.peek_memory(0).as_ptr()
        );
    }

    #[test]
    fn linear_samples_pass_through_and_sand_without_metadata_fails() {
        gst::init().unwrap();
        let buffer = gst::Buffer::with_size(1280 * 720 * 3 / 2).unwrap();
        let linear = gst::Caps::builder("video/x-raw")
            .field("format", "NV12")
            .build();
        let sample = gst::Sample::builder().buffer(&buffer).caps(&linear).build();
        let display = kms_buffer(&sample).unwrap();
        assert_eq!(
            display.peek_memory(0).as_ptr(),
            buffer.peek_memory(0).as_ptr()
        );
        let sand = gst::Caps::builder("video/x-raw")
            .features(["memory:DMABuf"])
            .field("format", "DMA_DRM")
            .field("drm-format", SAND128)
            .build();
        let sample = gst::Sample::builder().buffer(&buffer).caps(&sand).build();
        assert!(
            kms_buffer(&sample)
                .unwrap_err()
                .to_string()
                .contains("VideoMeta")
        );
    }

    #[test]
    fn sand_pitches_decode_packed_tiles_and_padded_heights() {
        assert_eq!(pitches(1280, 720, &[0x005a000a; 2]).unwrap(), [720, 360]);
        assert_eq!(pitches(3840, 2160, &[0x010e001e; 2]).unwrap(), [2160, 1080]);
        assert_eq!(pitches(1920, 1080, &[0x0088000f; 2]).unwrap(), [1088, 544]);
        assert_eq!(
            pitches(1280, 720, &[0x005c000a, 0x005e000a]).unwrap(),
            [736, 376]
        );
    }

    #[test]
    fn sand_pitches_reject_wrong_or_truncated_layouts() {
        for strides in [
            &[3840, 3840][..],
            &[0x010e001d; 2],
            &[0x010d001e; 2],
            &[-1; 2],
            &[0x010e001e],
        ] {
            assert!(pitches(3840, 2160, strides).is_err());
        }
        assert!(pitches(0, 2160, &[0x010e001e; 2]).is_err());
    }
}
