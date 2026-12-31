These are the Linux development handoff wrappers used by AL, intended
for the root of the extracted development package alongside armr*.sh,
demo/, bin/, and examples/. The desktop probe has its own tracked wrapper
under ../desktop-fields. The headless helper creates one secure private
ASCII ALSA config filename for a process, because libasound splits the
ALSA_CONFIG_PATH list even when a shell quoted a space-bearing filename.
No ALSA default user/system configuration is changed. Desktop launch does
not use the helper; actual output uses the user's selected backend.
