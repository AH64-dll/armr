# Compressed texture transfers (AI)

All four standard 2D/3D compressed texture import paths use the shared Rust
decoder for signed GL scalar widths and exact AAPCS register/stack locations.
Known ETC1, ETC2/EAC, S3TC/RGTC/BPTC/ATC, PVRTC1 and 2D/3D ASTC fixed-block
geometry determines the exact packed transfer size; invalid sizes and unknown
layouts are refused before client memory is read. Zero-size or null image
definition data is delegated to the actual driver; nonempty subimages require
actual bytes or a bound unpack-buffer range. The bounded client path uses
aligned temporary scratch (small blocks do not allocate a heap vector).
No new claim of compressed-format driver support: unknown layouts and
unverified extension operations are not implemented by this contract.

The actual native texture and unpack-buffer bindings remain authoritative.
PBO zero and nonzero offsets never become guest addresses or host scratch
pointers. Only the real owned buffer capacity and nonmapped state authorize
this path. Rejected offsets and size errors leave textures intact. Rust owns
the exact byte/offset contract; the native driver checks target, format,
subimage block alignment/edges, texture state and performs decoding. The old
3D path also replaced the first ABI register before consuming the target;
the new path snapshots all registers/required stack arguments first.

Same original AH host on newly authored diagnostic APK exits 8 at the legal
compressed 2D unpack-buffer offset 4. AI actual Mesa GLES3.2 reads red
(255,2,2,255), green (2,255,2,255) and blue (2,2,255,255) through real
ETC2 sampler draws: PBO definition/subupdate offsets4/12, exact final eight
readable guest bytes before PROT_NONE, malformed block size7 and PBO extent
refusal preserving prior colors. Actual 2-layer array definition from the
last16 readable bytes, actual unpack-buffer offset zero definition and
offset20 update of only layer1 all produce exact contrasting pixels.
Native287/mixed293, forced actual GLES2 271 with the two 3D entrypoints not
advertised. Cumulative native ELF rc0, import1236. No Windows runtime,
physical GPU, commercial title or universal compression support claim.
