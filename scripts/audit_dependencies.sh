#!/bin/sh
# Use the official scanner with a pinned executable digest and the current RustSec database.
set -eu
audit_dir=$(mktemp -d)
trap 'rm -rf "$audit_dir"' EXIT
archive=cargo-audit-x86_64-unknown-linux-gnu-v0.23.0.tgz
curl --fail --silent --show-error --location --retry 3 --proto '=https' --proto-redir '=https' \
    "https://github.com/rustsec/rustsec/releases/download/cargo-audit/v0.23.0/$archive" \
    --output "$audit_dir/$archive"
printf '%s  %s\n' b77993532b253fcbf550996d7716465ec3d734d4e74e7f87bfb65a19add0fb59 "$audit_dir/$archive" | sha256sum --check
tar -xzf "$audit_dir/$archive" --strip-components=1 -C "$audit_dir" "${archive%.tgz}/cargo-audit"
git clone --quiet --depth 1 https://github.com/RustSec/advisory-db.git "$audit_dir/advisory-db"
git -C "$audit_dir/advisory-db" rev-parse HEAD
for lock in Cargo.lock apps/companion/src-tauri/Cargo.lock plugins/companion-keystore/Cargo.lock; do
    "$audit_dir/cargo-audit" audit --db "$audit_dir/advisory-db" --no-fetch --file "$lock"
done
npm audit --audit-level=high
