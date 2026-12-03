#!/bin/sh
# ShellCrash-Rs 构建脚本
# 用法：tools/build.sh [target]
#   默认构建目标：aarch64-unknown-linux-musl（iKuai arm64 设备）
#   本机调试可用：TARGET=x86_64-unknown-linux-gnu tools/build.sh
set -eu

ROOT=$(cd "$(dirname "$0")/.." && pwd)
cd "$ROOT"

TARGET=${TARGET:-${1:-aarch64-unknown-linux-musl}}

case "$TARGET" in
aarch64-unknown-linux-musl)
    # rust 自带 aarch64-musl 的 CRT/libc 自包含产物，只需要一个能链接 aarch64 的 ld 驱动
    LINKER=${LINKER:-aarch64-linux-gnu-gcc}
    command -v "$LINKER" >/dev/null 2>&1 || {
        echo "缺少交叉链接器：$LINKER（apt install gcc-aarch64-linux-gnu）" >&2
        exit 1
    }
    export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER="$LINKER"
    ;;
esac

echo "构建目标：$TARGET"
cargo build --release --target "$TARGET"

mkdir -p "$ROOT/dist"
cp "target/$TARGET/release/crash" "$ROOT/dist/crash"
chmod 755 "$ROOT/dist/crash"

echo "构建完成：dist/crash"
ls -l "$ROOT/dist/crash"
