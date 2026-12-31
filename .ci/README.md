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
Git history contains source only. At deliberate successful hosted checkpoints,
the exact tested Linux tarball and Windows ZIP are available as short-retention
GitHub Actions artifacts (three days). Each is made only from the runner's
own runtime builds, public dependency notices and source/checksum receipts;
neither package contains APKs, save files, credentials or private fixtures.
Linux and Windows packaging gates are independent. The original source-built
guest test gates must pass before their respective upload; a later additional
automatic-profile admission exercise may still uncover compatibility gaps.
Hosted artifacts are development candidates, not a general compatibility
release. The latest verified package should be copied to private storage.
