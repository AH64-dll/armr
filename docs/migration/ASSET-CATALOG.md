# Asset directory snapshots and stored ZIP descriptors
The NDK directory APIs enumerate ordinary files in one exact read-only /app
asset directory, sorted by UTF-8 name. Java AssetManager.list additionally
includes direct subdirectories in a true String[] with retained object
identities and canonical UTF-16 text. A valid missing directory gives an empty
snapshot, unsafe paths/mounts are refused. No recursive host walk, symlink
entry, special file, ambient CWD, account or Android system-wide asset
overlay is consulted. Entries are bounded to 4096 per directory, 255 bytes
per filename, 1 MiB of names; up to 128 live NDK snapshots. The returned
filename buffer belongs to the cursor until the next name or close. Closing
or shutting down invalidates the opaque directory token.

A genuine modeled AssetManager from JNI is required for these NDK directory
and new direct descriptor operations. The earlier explicitly adopted
compatibility manager remains usable for the older file-open path only.
Neither arbitrary native tokens nor similarly named desktop JVM classes
can authorize the new manager.

Both local import routes record a bounded private .armr-asset-index-v1
receipt in the newly staged payload, from original archive compression
metadata for winning members. The receipt is not a signature: archive
entries cannot write its reserved name. Split additive behavior preserves
the actual winning base member; an overwritten or locally repacked
member loses stale provenance, ambiguous/oversized path catalogs disable
the receipt. A legacy payload absent a receipt still supports normal asset
reads; reimport the authorized original package to recover compression
provenance. No guessed stored status based on the extracted file.

NDK openFileDescriptor and openFileDescriptor64 return a real independent
guest file descriptor, start=0 in this extracted layout and exact byte
extent, only for proven originally ZIP-STORED ordinary assets. It verifies
the current mounted file identity against the AAsset's descriptor generation,
length and CRC (maximum 512 MiB verified per open). The original asset
cursor is preserved; the caller owns the new descriptor and can keep it
after AAsset_close. Both LP64 forms update two distinct checked 8-byte
outputs. Originally deflated, absent/malformed receipts, changed bytes,
ambiguous mounts, invalid handles/buffers and over-limit members return -1
without publishing a successful descriptor. Ordinary compressed-asset
stream reads remain supported from the extracted file. isAllocated reflects
the actual guest-owned pinned buffer rather than pretending the extracted
file is mapped in Android's original ZIP. Metadata describes a locally
imported package, not Android signing, managed execution, device
integrity, Google services, or a sandbox against an arbitrary same-user
host process.

Primary API references: pinned Android NDK r27d android/asset_manager.h,
AOSP native/android/asset_manager.cpp and
core/jni/android_util_AssetManager.cpp (Android framework source). NDK
getNextFileName lists regular files; Java list includes directory names.
The exact local artifact and app receipts are in LOCAL-2026-12-28.md.
