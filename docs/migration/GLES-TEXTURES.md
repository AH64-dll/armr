# Guest texture object and parameter ownership (AH)
The native driver still owns actual texture storage, filters and realization.
Rust owns the shared guest name registry (up to 65,536 live names; up to
4096 requested names per bounded call), validates exact guest ranges before
generation, passes deduplicated owned names to actual deletion, and refuses
guessed/stale nonzero names. Name zero retains driver semantics.
Successful deletion also retires exact face/level metadata. The current
native context remains authoritative for bindings and GL errors.

All fourteen core texture name/parameter calls use the same Rust dispatcher.
Scalar setters consume the correct low integer or S0 bits. Vector setters
and getters stage four words at most in native scratch, with only the
documented pname's one or four words read from/written to guest memory.
Unknown extent is refused with INVALID_ENUM rather than handing an unknown
output address/size to the driver. Actual supported target, pname and value
semantics remain the driver's decision. Four ES3.2 signed/unsigned integer
vector calls are exposed only with actual current-profile support and a
native procedure. Older contexts neither advertise the calls nor invent
success for directly linked imports. Extensions beyond explicitly known
extents are not promised. Framebuffer layer and compute image attachments
cannot accept guessed nonzero native texture names.

The same owned diagnostic APK exits 8 on AG at glGenTextures(-1), before
any unsafe prior vector path. AH completes 278 normal and 284 mixed
native checks, including an actual scalar at the last four writable
guest bytes and a four-value border at the last sixteen writable bytes
before PROT_NONE, exact signed/unsigned integer border values, and actual
shader sampling beyond a texture returning RGBA(64,128,191,255).
Forced actual GLES2 completes 270 checks and explicitly does not advertise
the four newer core entrypoints. Same desktop Mesa software environment;
no physical GPU/FPS or full conformance claim.
