#!/usr/bin/env bash
# Route L fixture build (Amendment 10, A10.1). Builds the SX08 twins
# (examples/sx08-lifecycle and examples/sx08-lifecycle-fixed) into a scratch
# directory as Anchor programs. Nothing it writes is committed.
#
# The only source change is declare_id!: the committed ids contain '0', which is
# not base58, so they cannot compile. Each twin gets a fixed, valid id derived
# from sha256("suspect-route-l/<fixture>"). Toolchain: Solana CLI 2.1.21
# (cargo-build-sbf), anchor-lang =0.31.1, lockfile eval/tools/route_l_fixture.Cargo.lock.
#
# usage: eval/tools/route_l_fixture_build.sh <scratch-dir>
set -euo pipefail
OUT="$1"
REPO=$(cd "$(dirname "$0")/../.." && pwd)
mkdir -p "$OUT"
for fx in sx08-lifecycle sx08-lifecycle-fixed; do
  d="$OUT/$fx"
  rm -rf "$d"
  mkdir -p "$d"
  cp -r "$REPO/examples/$fx/programs" "$d/"
  id=$(python3 - "$fx" <<'PY'
import hashlib, sys
a = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"
b = hashlib.sha256(("suspect-route-l/" + sys.argv[1]).encode()).digest()
n = int.from_bytes(b, "big")
s = ""
while n:
    n, r = divmod(n, 58)
    s = a[r] + s
s = "1" * (len(b) - len(b.lstrip(b"\0"))) + s
print(s)
PY
)
  sed -i "s/^declare_id!(\".*\");/declare_id!(\"$id\");/" "$d/programs/pool/src/lib.rs"
  # Secure twin only: Account<T> has no lamports field; spell the guard so it compiles.
  sed -i 's/\([a-z_]*\)\.lamports == 0/\1.to_account_info().lamports() == 0/g' "$d/programs/pool/src/lib.rs"
  # Anchor 0.31 requires system_program next to a non-optional realloc (Grow).
  python3 - "$d/programs/pool/src/lib.rs" <<'PY'
import sys
p = sys.argv[1]
s = open(p).read()
old = "pub struct Grow<'info> {\n"
i = s.index(old)
j = s.index("\n}\n", i)
s = s[:j] + "\n    pub system_program: Program<'info, System>," + s[j:]
open(p, "w").write(s)
PY
  cat > "$d/Cargo.toml" <<'EOF'
[workspace]
members = ["programs/pool"]
resolver = "2"

[profile.release]
overflow-checks = true
EOF
  cat > "$d/programs/pool/Cargo.toml" <<'EOF'
[package]
name = "pool"
version = "0.1.0"
edition = "2021"

[lib]
crate-type = ["cdylib", "lib"]
name = "pool"

[features]
default = []
cpi = ["no-entrypoint"]
no-entrypoint = []
no-idl = []
no-log-ix-name = []
idl-build = ["anchor-lang/idl-build"]
anchor-debug = []
custom-heap = []
custom-panic = []

[dependencies]
anchor-lang = { version = "=0.31.1", features = ["init-if-needed"] }
EOF
  cp "$REPO/eval/tools/route_l_fixture.Cargo.lock" "$d/Cargo.lock"
  (cd "$d" && cargo-build-sbf --manifest-path programs/pool/Cargo.toml --sbf-out-dir target/deploy)
  echo "$fx id=$id so=$d/target/deploy/pool.so"
done
