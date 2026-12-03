#!/bin/sh
# Builds the release files into the repository root, for x86_64 and aarch64:
#   unquic-VERSION-TARGET.tar.gz  the static binary with the
#       `unquic --setup-systemd` installer, and nothing else
#   a DEB and an RPM of the same daemon without the installer
#
#   sh packaging/build.sh
#
# Needs cargo-deb, cargo-generate-rpm and the Rust targets named in TARGETS
# (`rustup target add`). A target of another architecture is linked with the
# toolchain's own rust-lld, so no cross compiler is needed. The host must be
# able to run one of the binaries, since the packaged unit is the one the
# daemon prints; the unit is the same text for every architecture.
# TARGETS picks other musl targets.
set -eu
cd "$(dirname "$0")/.."
targets=${TARGETS:-x86_64-unknown-linux-musl aarch64-unknown-linux-musl}
work=target/package
host=$(uname -m)
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)
build() {
    # build TARGET FEATURES
    case $1 in
        "$host"-*) cargo build --release --target "$1" --features "$2" --bin unquic ;;
        *)
            linker=CARGO_TARGET_$(printf '%s' "$1" | tr '[:lower:]-' '[:upper:]_')_LINKER
            env "$linker=rust-lld" cargo build --release --target "$1" --features "$2" --bin unquic
            ;;
    esac
}
rm -rf "$work"
mkdir -p "$work"
# The standalone binaries first: the package build below replaces them.
for target in $targets; do
    build "$target" setup-systemd
    # The binary alone, root-owned and undated where this tar can write that.
    # `unquic --notices` prints the licence notices.
    (cd "target/$target/release" && { tar --owner=0 --group=0 --numeric-owner --mode=0755 --mtime=@0 -cf - unquic 2> /dev/null || tar -cf - unquic; }) |
        gzip -n -9 > "unquic-$version-$target.tar.gz"
    [ "$(gzip -dc "unquic-$version-$target.tar.gz" | tar -tf -)" = unquic ]
done
for target in $targets; do
    build "$target" bin
done
# One template: the unit the daemon prints, for the installed paths.
for target in $targets; do
    if "target/$target/release/unquic" systemd-unit /etc/unquic/unquic.toml /run/unquic.pid /usr/bin/unquic \
        > "$work/unquic.service" 2> /dev/null; then
        break
    fi
    rm -f "$work/unquic.service"
done
[ -s "$work/unquic.service" ] || { echo "none of the built binaries runs on this host" >&2; exit 1; }
for target in $targets; do
    cargo deb --no-build --target "$target" --output ./
    cargo generate-rpm --auto-req disabled --target "$target" --output ./
done
ls -l unquic-"$version"-*.tar.gz unquic_"$version"-*.deb unquic-"$version"-*.rpm
