#!/bin/sh
# ShellCrash-Rs 本地发布脚本（与 shell 版一致：不配置 CI，本地构建并提交运行包）
#
# 用法：
#   tools/release.sh                 格式化检查 + clippy + 测试 + 交叉编译 + 打包
#   tools/release.sh --skip-tests    跳过测试（快速出包）
#   tools/release.sh --commit        打包后自动提交运行包（不 push）
#
# 约定：内核/数据库资产（bin/、public/、version）必须先提交，再用该提交号打包，
# 这样运行包里的 assets.conf 才能在 GitHub raw 上按固定提交号拉到资产。
set -eu

ROOT=$(cd "$(dirname "$0")/.." && pwd)
cd "$ROOT"

TARGET=${TARGET:-aarch64-unknown-linux-musl}
SKIP_TESTS=0
DO_COMMIT=0

for arg in "$@"; do
    case "$arg" in
    --skip-tests) SKIP_TESTS=1 ;;
    --commit) DO_COMMIT=1 ;;
    *)
        echo "未知参数：$arg" >&2
        exit 1
        ;;
    esac
done

die() { echo "发布失败：$*" >&2; exit 1; }

command -v cargo >/dev/null 2>&1 || die "缺少 cargo"
command -v git >/dev/null 2>&1 || die "缺少 git"

# 资产目录不能有未提交改动，否则固定提交号指向的内容与本地不一致
[ -z "$(git status --porcelain -- bin public version)" ] ||
    die "bin/、public/、version 存在未提交改动，请先提交资产后再发布"

COMMIT=$(git rev-parse HEAD)
COMMIT_SHORT=$(printf '%s' "$COMMIT" | cut -c1-7)

echo "==> 1/5 格式检查"
cargo fmt --check

echo "==> 2/5 clippy（-D warnings）"
cargo clippy --all-targets -- -D warnings

if [ "$SKIP_TESTS" = 1 ]; then
    echo "==> 3/5 测试（已跳过）"
else
    echo "==> 3/5 测试"
    cargo test --all-targets
fi

echo "==> 4/5 交叉编译 $TARGET"
TARGET="$TARGET" tools/build.sh

echo "==> 5/5 打包运行包（资产提交 $COMMIT）"
tools/pack.sh "$COMMIT"

echo
echo "本地构建完成："
echo "  - 二进制：dist/crash"
echo "  - 运行包：ShellCrash-Rs.tar.gz"
echo "  - 校验和：$(sha256sum ShellCrash-Rs.tar.gz | cut -d' ' -f1)"
echo "  - 资产提交：$COMMIT"

if [ "$DO_COMMIT" = 1 ]; then
    git add ShellCrash-Rs.tar.gz
    if git diff --cached --quiet; then
        echo "  - 运行包无变化，无需提交"
    else
        git -c user.name="${GIT_AUTHOR_NAME:-zhemed}" \
            -c user.email="${GIT_AUTHOR_EMAIL:-znhiiom@gmail.com}" \
            commit -q -m "chore: 重新打包运行包（资产提交 ${COMMIT_SHORT}）"
        echo "  - 已提交运行包（未 push，请手动 git push）"
    fi
fi
