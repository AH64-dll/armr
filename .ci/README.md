# Shared development branch builds

Push a change to `.ci/compile-checkpoint` to request verification on GitHub's
standard Linux and Windows hosted runners. Other checkpoint pushes do not start
a build. The workflow has read-only repository access.

This is a source-only port of the EH development tree, not a publication of
private binary fixtures or local history. The CI build obtains a checksum-pinned
public DejaVu font and generates its preview atlas, then compiles Signal Garden,
an original NativeActivity game, from checked-in source. A new frame must be
captured from the running guest. This does **not** reproduce the separate private
media-fixture suite, certify any Google service, or verify physical speakers/GPU.
Compiled outputs are not publicly uploaded from this branch.
