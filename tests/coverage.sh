#!/bin/bash
# Instrument the uploader only. LLVM tools must match rustc's LLVM major version.
set -euo pipefail
mkdir -p coverage
binary=$(cargo rustc --locked --profile test --tests --message-format=json -- -C instrument-coverage |
	jq -r 'select(.profile.test and .executable != null) | .executable')
LLVM_PROFILE_FILE="$PWD/coverage/tests.profraw" "$binary"
llvm-profdata merge -sparse coverage/tests.profraw -o coverage/tests.profdata
llvm-cov report "$binary" -instr-profile=coverage/tests.profdata -ignore-filename-regex='(tests.rs|/registry/)'
