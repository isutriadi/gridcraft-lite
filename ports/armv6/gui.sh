#!/usr/bin/env bash
# Builds the Ruztpi GridCraft window program for ARMv6 (Raspberry Pi 1), checks that the binary is
# ARMv6 only, and runs its tests and its window under an emulated ARM1176.
#
# The program talks to X11 itself and loads no C library at run time, so it is one static musl
# binary: no sysroot is needed to build it, and it runs on any ARMv6 Linux.
#
# Needs: rustup's arm-unknown-linux-musleabihf target, binutils-arm-linux-gnueabihf,
# qemu-user-static, xvfb, xdotool, x11-utils, imagemagick and the
# Liberation and DejaVu fonts. `--build-only` stops after the checks of the binary.
set -euo pipefail
cd "$(dirname "$0")/../.."
export LC_ALL=C
target=arm-unknown-linux-musleabihf
manifest=apps/gridcraft-lite/Cargo.toml
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"

# Rust's own linker and musl start files are ARMv6. Debian's cross gcc would link its libgcc, which
# is ARMv7 and has instructions the Pi 1 does not know.
export CARGO_TARGET_ARM_UNKNOWN_LINUX_MUSLEABIHF_LINKER=rust-lld
export CARGO_TARGET_ARM_UNKNOWN_LINUX_MUSLEABIHF_RUSTFLAGS='-C target-cpu=arm1176jzf-s -C target-feature=+crt-static -C link-self-contained=yes'
export CARGO_TARGET_ARM_UNKNOWN_LINUX_MUSLEABIHF_RUNNER='qemu-arm-static -cpu arm1176'

cargo build --locked --release --target "$target" --manifest-path "$manifest"
bin="$CARGO_TARGET_DIR/$target/release/gridcraft-lite"
arm-linux-gnueabihf-strip "$bin"
ls -l "$bin"
file "$bin" | grep -q 'statically linked\|static-pie linked'
attrs=$(arm-linux-gnueabihf-readelf -A "$bin")
grep -E 'Tag_CPU_arch: v6(KZ|K)?$' <<< "$attrs"
if grep -E 'Advanced_SIMD|VFPv[3-9]|Thumb-2|Tag_CPU_arch: v7' <<< "$attrs"; then exit 1; fi
# (musl has `dmb` too, in the barriers it picks at run time for ARMv7.)
newer=$(arm-linux-gnueabihf-objdump -d "$bin" | grep -cE '\b(movw|movt|ubfx|sbfx|bfi|bfc|cbz|cbnz|udiv|sdiv)\b' || true)
echo "ARMv7-only instructions: $newer"
[ "$newer" = 0 ]
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$manifest" | head -1)
qemu-arm-static -cpu arm1176 "$bin" --version | grep -F "$version"
qemu-arm-static -cpu arm1176 "$bin" --check-runtime
if [ "${1:-}" = --build-only ]; then exit; fi
cargo test --locked --release --target "$target" --manifest-path "$manifest"
xvfb-run -a -s '-screen 0 800x600x16' bash ports/armv6/gui-window.sh qemu-arm-static -cpu arm1176 "$bin"
