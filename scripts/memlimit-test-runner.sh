#!/usr/bin/env bash
set -euo pipefail
ulimit -v "${SUSPECT_TEST_VMEM_KB:-4194304}"
exec "$@"
