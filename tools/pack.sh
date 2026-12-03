#!/bin/sh
# ShellCrash-Rs 运行包打包脚本
# 用法：tools/pack.sh [commit]
#   commit：内核/数据库资产的固定提交号，默认为当前 HEAD
# 产物：仓库根目录 ShellCrash-Rs.tar.gz（可重复构建，内容确定）
#
# 运行包内容：Rust 二进制 crash + 兼容壳 start.sh/menu.sh + 公共列表 + version + assets.conf
# 内核/数据库等大文件不进运行包，由 crash 启动时从仓库固定提交号下载。
set -eu

ROOT=$(cd "$(dirname "$0")/.." && pwd)
cd "$ROOT"

COMMIT=${1:-$(git rev-parse HEAD)}
OUT=${OUT:-ShellCrash-Rs.tar.gz}
BIN=${BIN:-dist/crash}

die() { echo "打包失败：$*" >&2; exit 1; }

[ -f "$BIN" ] || die "缺少 $BIN，请先运行 tools/build.sh"
for cmd in git tar gzip; do
    command -v "$cmd" >/dev/null 2>&1 || die "缺少命令：$cmd"
done

TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT

cp -f "$BIN" "$TMP"/crash
cp -f shim/start.sh "$TMP"/start.sh
cp -f shim/menu.sh "$TMP"/menu.sh
cp -f public/fake_ip_filter.list "$TMP"/fake_ip_filter.list
cp -f public/fallback_filter.list "$TMP"/fallback_filter.list
cp -f version "$TMP"/version
printf 'core_assets_commit=%s\n' "$COMMIT" >"$TMP"/assets.conf

chmod 755 "$TMP"/crash "$TMP"/start.sh "$TMP"/menu.sh
chmod 644 "$TMP"/fake_ip_filter.list "$TMP"/fallback_filter.list "$TMP"/version "$TMP"/assets.conf

[ "$(cat "$TMP"/version)" = "$(cat "$ROOT"/version)" ] || die "version 注入失败"
grep -qx "core_assets_commit=$COMMIT" "$TMP"/assets.conf || die "固定提交号注入失败"

# 确定性打包（固定排序/属主/时间戳，重复打包结果一致）
(
    cd "$TMP"
    tar --sort=name --owner=0 --group=0 --numeric-owner --mtime='@1704067200' -cf - *
) | gzip -9n >"$OUT.tmp"
mv -f "$OUT.tmp" "$OUT"

echo "打包完成：$OUT"
echo "  - 文件数：$(tar -tzf "$OUT" | wc -l)"
echo "  - 资产固定提交号：$COMMIT"
echo "  - 校验和：$(sha256sum "$OUT" 2>/dev/null | cut -d' ' -f1)"
