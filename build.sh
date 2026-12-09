#!/usr/bin/env bash
# Rebuilds the published files (index.html and pkg/) from the Rust source.
#   ./build.sh          fetch fresh GitHub data, then build
#   ./build.sh offline  reuse the last fetched data
# Needs: rustup target wasm32-unknown-unknown, wasm-bindgen-cli 0.2.130, gh.
set -euo pipefail
cd "$(dirname "$0")"
data=target/data
mkdir -p "$data"
if [ "${1:-}" != "offline" ]; then
  # Every page, so totals stay right past a hundred pull requests.
  gh api --paginate 'search/issues?q=author:trippusultan+type:pr+is:public&sort=updated&order=desc&per_page=100' \
    --jq '.items[]' > "$data/prs.ndjson"
  {
    printf '{"total_count":%s,"items":[' "$(wc -l < "$data/prs.ndjson")"
    paste -sd, "$data/prs.ndjson"
    printf ']}'
  } > "$data/prs.json"
  gh api 'search/commits?q=author:trippusultan+is:public&sort=author-date&order=desc&per_page=40' > "$data/commits.json"
  date -u +%Y-%m-%dT%H:%M:%SZ > "$data/now"
fi
# Panic messages record where each dependency lives; keep this machine's folders
# out of the published wasm.
home="${USERPROFILE:-$HOME}"
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=${home}=~"
cargo build --release --target wasm32-unknown-unknown --lib
unset CARGO_ENCODED_RUSTFLAGS
wasm-bindgen --target web --no-typescript --out-dir pkg target/wasm32-unknown-unknown/release/folio.wasm
cargo run --release --quiet --bin site -- "$data" "$(cat "$data/now")"
