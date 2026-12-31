# Adding a game

A game is described by files in `games/`. Nothing about a specific title is
compiled into the runtime except a few exact-version fast paths.

```text
games/<id>.profile   required  manifest: paths, package identity, driver
games/<id>.compat    optional  JNI return-value policy
games/<id>.lua       optional  lifecycle script (frame loop, input, repairs)
```

Before starting, check the game is a candidate: it needs a 64-bit ARM
(`lib/arm64-v8a/`) native engine. Java-only apps, games that require Google
Play Services sign-in or billing to start, and games with anti-tamper or
anti-cheat protection will not work.

## 1. Profile

`games/<id>.profile` is a flat `key = value` file (`#` starts a comment).

| Key | Required | Meaning |
| --- | --- | --- |
| `id` | no | Defaults to the file stem; if set it must match |
| `name`, `desc` | no | Shown in the launcher |
| `driver` | yes* | `pvz` (PopCap/EA Blast lifecycle), `unity` (UnityPlayer native loop), or admitted `native_activity` |
| `native_activity_presentation` | no | For native_activity: `owner` host-driven redraw, `worker` official glue guest swaps, or `guest_owner` explicit guest EGL on the Activity owner |
| `payload_dir` | yes | Extracted package, relative to the repo root (`{localappdata}` is expanded) |
| `data_dir` | yes | Writable app storage, mounted as `/data` |
| `root_lib` | yes | Payload-relative path of the library to start from |
| `package_name`, `package_version` | yes / no | Reported to the game |
| `script` | no | Lua script under `games/` (defaults to `<id>.lua` if present) |
| `host_inflate` | no | `1` routes guest zlib inflate to the host decoder |
| `render_timeout` | no | Seconds before the host stops the frame loop (1–86400; default 600) |
| `heap_layout` | no | `legacy` (default) or `compact` for a validated game |
| `heap_capacity_mib` | no | Guest heap limit in MiB (64–32768; default 32768), independent from heap layout |
| `exe`, `args` | no | Run a different host executable with an argument template (Candy Crush uses this) |
| `import_repack_stored` | no | Importer: rewrite a payload zip/OBB with entries stored uncompressed |
| `import_extract` | no | Importer: `<payload zip>\|<entry>\|<data file>` copies one entry into the data directory |

\* `driver` is not used when `exe`/`args` select a dedicated host.

The Rust CLI and native game host use one bounded UTF-8 reader (256 KiB,
with an optional BOM). For scalar keys the last occurrence wins; repeated
import rules are kept in order. In trusted launch profiles, payload and data
directories may be explicit host-absolute paths, relative to the library, or
anchored with `{repo}/` or `{localappdata}/`. Library and Lua filenames stay
relative to the payload and games folder respectively.

A dedicated host's `args` template is split into arguments before substituting
its named values (`{rootlib}`, `{payload}`, `{data}`, `{id}`, `{name}`, `{build}`,
`{repo}`, `{localappdata}`). Double quotes group spaces; `""` passes an empty
argument. Substituted paths and names are literal and are not parsed again.
No shell is involved. The Windows GUI uses this same profile and argument
planner; `ARMR_HOME` and `ARMR_BUILD_DIR` select its library and host build
just as in the CLI. Refresh games to pick up imports and profile changes.
The native GUI now starts its retained Rust-owned child through the same
process-record path as the CLI. CLI list/stop can observe an active GUI
session using the same library/build selection. GUI Stop requests normal
host exit before a bounded exact-child force-stop; closing the UI uses a
short bounded close budget. GUI log reads and displayed lines are bounded;
a large GUI-owned output file is rotated on a poll, not at a hard OS quota.
Detached CLI launches keep their existing local log behavior.

Then stage a package with `armr import <id> <file.apk|xapk>` and run
`armr run <id>` (add `--wait` to see its output in the terminal). `armr` is
next to the game host in the build folder. On Windows the scripts
`Import-ArmrGame.ps1` and `Start-ArmrGame.ps1` do the same.
For split APK sets (`.xapk`, `.apks`), the importer stages the base first,
then adds ARM64 libraries and other distinct files from the selected splits.
The flat native payload keeps the base manifest, resource table and assets
when paths coincide. This is not Android PackageManager resource/configuration
merging or support for every bundle variant.

## 2. Make it boot

Run the game and read the first failure. ARMR fails closed, so a missing
piece shows up as an exact diagnostic, for example an unregistered import
name, a JNI call with class/name/signature, or an unsupported GL entry point.
Typical fixes, in the order you should reach for them:

1. **A JNI query the game makes about its platform** (screen size, device
   tier, locale, "is this a tablet"): add a line to `games/<id>.compat`:

   ```text
   # kind|class|method|signature|value
   int|com/ea/blast/DisplayAndroidDelegate|GetCurrentWidth|()I|1280
   boolean|com/example/Platform|isTablet|()Z|false
   void|com/example/Analytics|*|*|
   ```

   `kind` is one of `void boolean int long float double string object
   array`, optionally prefixed `static-`. Empty or `*` matches anything; a
   trailing `*` is a prefix match. The first matching line wins. A user can
   also drop a `compat-overrides.txt` into the game's data directory, which
   is consulted first.
2. **Lifecycle**: decide which exported natives to call, in what order, and
   how to drive frames. Put that in `games/<id>.lua`. See `games/pvz1.lua`
   (an engine whose frames the host drives) and `games/ctr.lua` (Unity).
   Shared helpers live in `games/lib/`. The `armr` table exposed to scripts
   is implemented in `native-runtime/win/aarch64/game_script.cpp`.
3. **A genuinely missing runtime feature** (libc function, GL entry point,
   JNI behavior every game needs): implement it in `native-runtime/win/` and
   add coverage to the matching smoke test so the test gate keeps it.

Keep guest addresses out of scripts' logic. Put them in a per-game sites
table (see `games/pvz1.sites.lua`) and resolve them by name.

## 3. Prove it

Measure real progress, not counters:

- `ISOMR_PRESENT_PROBE ... lit=N` with `N > 0` means the game drew visible
  pixels into a presented frame.
- `ISOMR_CTR_FRAMES count=N` growing means the frame loop is advancing.
- Input works when a click or drag visibly changes game state.

Swap counts and host-painted test patterns are not evidence of rendering.

### Direct native-only Android NativeActivity (no Lua)

For a legally supplied, project-compatible monolithic ARM64 APK, an explicit
`driver = native_activity` profile can select the standard `ArmrCtrEntryProbe`
without a Lua script. Start with `armr inspect your.apk`. A native candidate
requires checked binary manifest metadata, `android:hasCode="false"`, exactly
one `android.app.NativeActivity`, a literal `android.app.lib_name`, and no
root DEX or split APKs. Set `package_name` to the exact manifest package and
`root_lib = lib/arm64-v8a/lib<name>.so` to the exact literal library. The host
uses the literal `android.app.func_name` if present, otherwise
`ANativeActivity_onCreate`. A profile cannot substitute a different entry,
custom executable, argument template, import transform or Lua lifecycle.

Import and the native host recheck the staged payload's actual manifest and
ARM64 ELF header using contained regular-file reads. The native loader still
has to resolve the actual symbol and dependencies. Unsupported combinations
(including managed classes, additional Android components/services/aliases,
split manifests or unresolved metadata) are refused rather than falling back
to Unity or pretending to execute Java. An inspect candidate is **not** APK
signature verification, Android runtime conformance or proof that an arbitrary
commercial app is compatible. Existing Unity/PvZ/Lua profiles are unchanged.

The guest_owner route is demonstrated by the alternate authored Signal Garden EGL build in `examples/signal_garden_egl`. It requires actual guest EGL initialization, redraw-driven swaps, explicit guest context/surface retirement and logical termination before the host restores its private root. See `docs/migration/EGL-CONTRACT.md`. It does not make general managed Android activities available.
