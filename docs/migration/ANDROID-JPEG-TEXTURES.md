# Real JPEGs at the Android NDK image boundary (DQ)

The previous Rust image path accepted a small PNG subset only. The same ARM64 Android gallery used here previously logged “JPEG decoder failed: -9” and displayed **zero** frames; the generic host cleanup status alone incorrectly suggests that its work was successful. The app now decodes and displays its two original postcard assets. It requires no special game profile, network or account. [Run it or inspect the guest source](../../examples/postcard_album/README.md).

## Implementation and boundaries

One process-owned decoder registry handles real buffer, mounted Android asset, and seekable guest file-descriptor input; the Rust backend selects a codec from the input signature and reports the actual MIME type. The existing encoded/decoded/handle limits apply. JPEG decoding uses pinned image-rs jpeg-decoder 0.3.2 without rayon, bounded working buffers and 8-bit luminance/RGB expansion. Opaque content may request native little-endian RGB565 instead of RGBA8888; cropped output, byte stride and untouched caller padding are preserved. The header still describes the source’s default format, independently of the requested output format. Transparent PNG cannot silently lose its alpha. No new per-game translation shortcut.

The two tested JPEG kinds are untagged sequential color and progressive grayscale. Generic Android BitmapFactory/ImageView, EXIF orientation, CMYK, ICC profiles, HDR/animation and arbitrary camera files are **not** claimed; unsupported transforms are refused rather than pretending correct orientation/color. No hardware, FPS, GMS or commercial-compatibility claim.

## Local app evidence

The same APK through the Linux CLI showed four alternating postcards in five seconds vs zero frames previously. Two separate 1280×720 captures (color harbor and grayscale night skyline) were compared against independently decoded libjpeg/Pillow reference images converted to RGB565 and mapped at output pixel centers. Across both 921,600-pixel images all channel differences were at most nine, approximately one RGB565 level; mean absolute channel differences were 0.037 and 0.015 respectively. This is a software host render, not a physical display. Two additional native/mixed ARM64 runs use small generated patches to verify both codecs, padded rows, and explicit refusal of a rotated EXIF image. The original PNG/GLES paths are still exercised. Do not treat these fixtures as evidence for all games.
