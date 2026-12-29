#!/usr/bin/env bash
# Build the RPM from a locked, offline source archive; installs nothing.
# Needs rpm-build (sudo dnf install rpm-build). Output: target/rpmbuild/RPMS.
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
name=falcotuner-$version
top="$PWD/target/rpmbuild"
mkdir -p "$top"/{SOURCES,SPECS,BUILD,RPMS,SRPMS}
stage=$(mktemp -d "$top/source.XXXXXXXX")
trap 'rm -rf "$stage"' EXIT
src="$stage/$name"
mkdir -p "$src/.cargo"
cp -r Cargo.toml Cargo.lock LICENSE README.md README.it.md HOWTO.md HOWTO.it.md FalcoTuner_SPEC.md TODO.md AGENTS.md docs crates packaging tests "$src/"
cargo vendor --locked --offline --versioned-dirs "$src/vendor" >"$stage/config"
sed 's|^directory = .*|directory = "vendor"|' "$stage/config" >"$src/.cargo/config.toml"
tar --owner=0 --group=0 --numeric-owner -C "$stage" -czf "$top/SOURCES/$name.tar.gz" "$name"
cp packaging/falcotuner.spec "$top/SPECS/"
rpmbuild -ba --define "_topdir $top" "$@" "$top/SPECS/falcotuner.spec"
