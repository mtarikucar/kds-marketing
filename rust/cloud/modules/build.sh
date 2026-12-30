#!/usr/bin/env bash
# Builds the closed box as WebAssembly into dist/. WASI_SDK is an unpacked wasi-sdk
# (github.com/WebAssembly/wasi-sdk, version 25): SQLite and QuickJS are C.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
: "${WASI_SDK:?the directory of an unpacked wasi-sdk}"
export WASI_SDK WASI_SDK_PATH="$WASI_SDK"
export CC_wasm32_wasip1="$WASI_SDK/bin/clang" AR_wasm32_wasip1="$WASI_SDK/bin/llvm-ar"
export CFLAGS_wasm32_wasip1="--sysroot=$WASI_SDK/share/wasi-sysroot"
cd "$here/../.."
cargo build --locked --release -p jt_own_box --bin module-box --target wasm32-wasip1
mkdir -p "$here/dist"
cp target/wasm32-wasip1/release/module-box.wasm "$here/dist/box.wasm"
