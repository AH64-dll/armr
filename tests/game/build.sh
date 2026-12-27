#!/usr/bin/env bash
# Keep the Linux development entry point; build.py also runs natively on a
# Windows runner with its Windows-hosted NDK.
set -euo pipefail
exec python3 "$(dirname "${BASH_SOURCE[0]}")/build.py" "$@"
