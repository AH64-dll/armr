# Third-party notices

ARMR itself is MIT-licensed (see `LICENSE`). It builds against the following
third-party components, none of which are vendored in this repository; the
build fetches or locates them as described in `docs/BUILDING.md`.

| Component | Use | License |
| --- | --- | --- |
| [Dynarmic](https://github.com/azahar-emu/dynarmic) | AArch64 to x64 dynamic recompiler | 0BSD |
| [ANGLE](https://chromium.googlesource.com/angle/angle) | OpenGL ES / EGL on Direct3D 11 | BSD-3-Clause |
| [libvorbis / libvorbisfile](https://github.com/xiph/vorbis/blob/main/COPYING) | Mounted Ogg/Vorbis audio decoding and the native Vorbis compatibility bridge | BSD-3-Clause |
| [Symphonia MP3 bundle and core 0.6.1](https://github.com/pdeljanov/Symphonia) | Rust MPEG Layer III audio decoding | MPL-2.0 |
| [libogg](https://github.com/xiph/ogg/blob/main/COPYING) | Ogg bitstream/container support | BSD-3-Clause |
| [libwebp 1.0.3](https://github.com/webmproject/libwebp) | Exact-version WebP decoder for games that embed it | BSD-3-Clause |
| [RapidJSON 1.1.0](https://github.com/Tencent/rapidjson) | Exact-layout JSON parser mirror (off by default) | MIT |
| [Dear ImGui](https://github.com/ocornut/imgui) | Launcher UI | MIT |
| [cap-std](https://crates.io/crates/cap-std) | Directory capabilities | MIT or Apache-2.0 |
| [same-file 1.0.6](https://crates.io/crates/same-file) | Verify independently opened stored asset file identity | MIT or Unlicense |
| [crc32fast 1.5.6](https://crates.io/crates/crc32fast) | ZIP member and stored asset CRC verification | MIT or Apache-2.0 |
| [fs2](https://crates.io/crates/fs2) | Volume capacity | MIT or Apache-2.0 |
| [os_pipe](https://crates.io/crates/os_pipe) | Anonymous pipes | MIT |
| [getrandom](https://crates.io/crates/getrandom) | Host randomness | MIT or Apache-2.0 |
| [Boost](https://www.boost.org/) | Headers used by Dynarmic | BSL-1.0 |

The Vorbis and Ogg libraries are Xiph.Org Foundation components. Reuse the
existing separately installed or vcpkg-provided libraries for local builds.
A binary distribution that includes their DLLs/shared libraries must also
retain the copyright, license conditions and disclaimer from the actual
library versions being shipped. This source listing is not a substitute
for those redistribution notices. Linux packages that use system-installed
libraries do not need to vendor duplicate binaries.

Symphonia 0.6.1 is linked unmodified (only the MP3 decoder feature is
enabled). It is Copyright (c) 2019-2026 The Project Symphonia Developers.
Its covered source remains under the Mozilla Public License 2.0
(see `LICENSES/MPL-2.0.txt`). Recipients of binary packages can obtain the
exact corresponding covered source from the pinned crates:
[symphonia-bundle-mp3 0.6.1](https://static.crates.io/crates/symphonia-bundle-mp3/symphonia-bundle-mp3-0.6.1.crate)
and [symphonia-core 0.6.1](https://static.crates.io/crates/symphonia-core/symphonia-core-0.6.1.crate).
The newly linked dependencies bytemuck 1.25.2, lazy_static 1.5.1,
num-complex 0.4.6 and smallvec 1.16.7 are distributed under their offered
MIT terms; their exact package notices are in
`LICENSES/MP3-dependencies-MIT.txt`.
The exact same-file and crc32fast MIT notices are included in
`LICENSES/asset-dependencies-MIT.txt`; retain them in binary distributions
containing the stored-asset descriptor implementation.
The ARMR source is separately licensed under MIT. Include this notice and
the MPL and MIT dependency texts in distributions containing the linked runtime; neither adds
a requirement to license ARMR's separate files under MPL.

`native-runtime/win/third_party/patches/` contains a small patch to Dynarmic,
distributed under Dynarmic's license.

## Games and trademarks

ARMR does not include, download, or distribute any game, APK, OBB, asset, or
game library. You must supply your own legally obtained copy of each game.
Game names used in profiles and documentation (Plants vs. Zombies, Candy
Crush Saga, Cut the Rope) are trademarks of their respective owners and are
used only to identify compatibility. ARMR is not affiliated with or endorsed
by Electronic Arts, King, ZeptoLab, or Google.

The Android NDK still-image decoder links image-rs jpeg-decoder 0.3.2 under
its offered MIT license. See LICENSES/jpeg-decoder-MIT.txt and
https://github.com/image-rs/jpeg-decoder. Optional rayon is disabled.
