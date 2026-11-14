#!/usr/bin/env bash
# Real authored GXP through native metadata validation; no GPU execution.
set -euo pipefail
project=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
vita_sdk=${VITASDK:-/opt/vitasdk}
build="$project/.work/vita/offline-programs"
mkdir -p "$build"
cc -std=c11 -D_DEFAULT_SOURCE -Wall -Wextra -Werror -Wno-unused-function \
    -g -O2 -fstrict-aliasing -fsanitize=address,undefined -fno-omit-frame-pointer \
    -ffunction-sections -fdata-sections -Wl,--gc-sections \
    -idirafter "$vita_sdk/arm-vita-eabi/include" \
    "$project/knife/vita/tests/offline_programs_test.c" -o "$build/test"
ASAN_OPTIONS=detect_leaks=1:halt_on_error=1 UBSAN_OPTIONS=halt_on_error=1 "$build/test"
