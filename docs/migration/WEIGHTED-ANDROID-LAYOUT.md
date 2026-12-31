# DG: Android resource layouts can now share space by weight

The generic Rust launcher used to refuse Android's own ApiDemos LinearLayout4 Activity at setContentView: “only one TextView or EditText root is supported.” Now the managed runtime resolves the APK's layout XML, local drawable/color values and declared window background, allocates a root and one child per XML element, and divides remaining space using each child's weight. Alpha is composited, not discarded. No package name, screenshot, or demonstration-specific color is used in the parser or renderer.

## Try it
    ./Try-Managed-APK.sh prepare examples/aosp_weighted/LinearLayout4.apk './ApiDemos bars'
    ./Try-Managed-APK.sh run --trusted-owned-apk './ApiDemos bars' --show-view

The APK contains the original Apache-licensed screen's Java, layout and colors; its simple wrapper manifest supplies an explicit black window background. See the example's source and README. Using `--capture-view NEW.bmp` gives a portable capture without requiring SDL. The Windows CLI is cross-compiled from the same revision but was **not** run on Windows.

## Evidence
| Actual packaged Android screen | Independent expected output at 640×360 | Local result |
| --- | --- | --- |
| Original horizontal layout, wrapper black matte | 160px each: (119,0,0), (0,119,0), (0,0,119), (119,119,0) | All 230,400 pixels identical |
| Vertical control, weights 2:1:1:1 | Corresponding rows 144,72,72,72 | All pixels identical |
| Same four columns on #F4F4F4 | Bright channels 249, remaining channels 130 | All pixels identical |

All three also passed full-frame SDL2 software readback using the offscreen video driver. A package without an explicit opaque matte for translucent output was refused, and so was an unsupported zero weight; neither wrote a capture. The previously supported AOSP HelloActivity produced a byte-identical capture to DF. The source is Apache-licensed where indicated. No claim about physical display, Windows execution, commercial games, or Google services follows from these results.

## Boundaries
Supports a flat LinearLayout with a full-parent extent, horizontal or vertical, up to 32 colored TextView cells, zero dp along the distributed axis and full size across it. Weights are positive integers up to 4096; unsupported gravity, nesting, labels and fractional weights explicitly stop on this path. The local theme path recognizes only a direct, literal, opaque windowBackground. A root with its own opaque background needs no matte. This is not a general Android layout inflater, theme implementation, or ART. Rounding allocates the remaining pixels among the remaining children in order.
