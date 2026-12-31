# CW: crop actual Android image data before sending it to the GPU

The API-30 static PNG decoder now accepts AImageDecoder_setCrop. It reads
Android's by-value ARect, in post-scale coordinates (scaling itself remains
unsupported), and decodes only the requested pixels. Source dimensions in
the header stay unchanged; minimum output stride reflects the crop.
Only {0,0,0,0} clears it. A negative, empty, reversed or out-of-bounds choice
leaves the previous crop intact. Decoding observes real row stride, RGBA alpha
mode and the originally authorized byte extent: padding and canaries are not
pixel storage. There is no new image codec, Android theme, or protected media
support in this change.

Run ./Run-Demo.sh --headless and look for ndk-image-crop-* checks. The same
ARM64 guest on CV completed 427 prior checks but failed all five new paths.
CW completed all 432 and exited cleanly. From a 2x2 image with four different
colors it decoded the correct right column into two padded rows, rejected
invalid selections, decoded the bottom-right straight-alpha pixel
(40,80,160,64) into four bytes and restored full width on reset. The APK
then uploaded the cropped pixel as an actual GLES texture and recovered
the exact RGBA bytes from its framebuffer. The packaged mixed APK exercises
its native code, not arbitrary DEX. Offscreen Mesa on Linux only; no physical
GPU or Windows runtime result.

Reference: [NDK image decoder](https://developer.android.com/ndk/reference/group/image-decoder).
