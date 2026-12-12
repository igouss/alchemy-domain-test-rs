#!/usr/bin/env bash
# Build the wasm binding: compile the crate for wasm32-unknown-unknown, then
# generate the Node ESM glue into wasm/pkg with the wasm-bindgen CLI (whose
# version must equal the wasm-bindgen crate's, pinned in the workspace's Cargo.toml).
# Then the same with the `test-panic` feature into wasm/pkg-test, for
# smoke.mjs's check of the panic hook: only that build exports `testPanic`.
# It has a target directory of its own, so neither build undoes the other.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/.." && pwd)"
profile="${PROFILE:-release}"

# cargo install puts the CLI in ~/.cargo/bin, which is not always on PATH.
bindgen="$(command -v wasm-bindgen || echo "${CARGO_HOME:-$HOME/.cargo}/bin/wasm-bindgen")"
[ -x "$bindgen" ] || { echo "no wasm-bindgen CLI on PATH or in ~/.cargo/bin: cargo install wasm-bindgen-cli --version <the pin in Cargo.toml>" >&2; exit 1; }

want="$(sed -n 's/^wasm-bindgen = "=\(.*\)"/\1/p' "$root/Cargo.toml")"
have="$("$bindgen" --version | awk '{print $2}')"
if [ "$want" != "$have" ]; then
  echo "wasm-bindgen CLI is $have, the crate is pinned to $want: install the matching CLI (cargo install wasm-bindgen-cli --version $want)" >&2
  exit 1
fi

flag=()
[ "$profile" = release ] && flag=(--release)

# build <out dir> <target dir> [cargo flags...]
build() {
  local out="$1" target="$2"
  shift 2
  cargo build --manifest-path "$here/Cargo.toml" --target wasm32-unknown-unknown \
    --target-dir "$target" "${flag[@]}" "$@"
  rm -rf "$out"
  "$bindgen" \
    --target experimental-nodejs-module \
    --out-dir "$out" \
    "$target/wasm32-unknown-unknown/$profile/alchemy_domain_test_wasm.wasm"
  echo "built $out"
}

build "$here/pkg" "$root/target"
build "$here/pkg-test" "$root/target/wasm-test-panic" --features test-panic
