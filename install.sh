#!/bin/sh
# Copyright (C) zhemed
# ShellCrash-Rs 安装脚本（引导器）
#
# 只负责：环境检查 -> 下载运行包 -> 解压 -> 调用 Rust 二进制完成初始化。
# 运行包内除 start.sh / menu.sh 两个转发壳外，全部是 Rust 实现。

[ -z "$url" ] && url='https://raw.githubusercontent.com/zhemed/ShellCrash-Rs/main'
CRASHDIR=${CRASHDIR:-/usr/share/ShellCrash}
my_alias=${my_alias:-sc}
PKG='ShellCrash-Rs.tar.gz'

echo "***********************************************"
echo "**                 欢迎使用                  **"
echo "**                ShellCrash                 **"
echo "**                          Rust 重写版       **"
echo "**                             by  zhemed    **"
echo "***********************************************"

# 权限检查（登录用户 uid 为 0 即可，无需 sudo）
if [ "$(id -u)" != "0" ]; then
    echo -e "\033[31m请使用 uid=0 的用户执行安装！\033[0m"
    exit 1
fi

# 架构检查
case "$(uname -m)" in
arm64 | aarch64) ;;
*)
    echo -e "\033[31m本版本仅支持 arm64（当前：$(uname -m)）！\033[0m"
    exit 1
    ;;
esac

get_file() { # 参数1=本地路径 参数2=在线地址
    if command -v curl >/dev/null 2>&1; then
        curl -kfsSL --connect-timeout 10 -m 300 -o "$1" "$2"
    elif command -v wget >/dev/null 2>&1; then
        wget -q --no-check-certificate -O "$1" "$2"
    else
        return 1
    fi
}

echo "-----------------------------------------------"
echo "安装目录：$CRASHDIR"
echo "命令别名：$my_alias"
echo "-----------------------------------------------"

# 取版本信息
get_file /tmp/version "$url/version" && versionsh=$(cat /tmp/version) 2>/dev/null
rm -f /tmp/version
[ -n "$versionsh" ] && echo -e "最新版本：\033[32m$versionsh\033[0m"

# 覆盖安装前先停止旧服务（兼容旧版 shell 脚本与本版二进制）
if [ -x "$CRASHDIR/start.sh" ]; then
    "$CRASHDIR/start.sh" stop 2>/dev/null
elif [ -x "$CRASHDIR/crash" ]; then
    "$CRASHDIR/crash" -s stop 2>/dev/null
fi

# 下载运行包
echo "-----------------------------------------------"
echo 开始从服务器获取安装文件！
get_file "/tmp/$PKG" "$url/$PKG"
if [ ! -s "/tmp/$PKG" ]; then
    echo -e "\033[31m文件下载失败！请检查网络或更换安装源。\033[0m"
    exit 1
fi
mkdir -p "$CRASHDIR"
echo 开始解压文件！
tar -zxf "/tmp/$PKG" -C "$CRASHDIR"/ || tar -zxf "/tmp/$PKG" --no-same-owner -C "$CRASHDIR"/
rm -f "/tmp/$PKG"
if [ ! -s "$CRASHDIR/crash" ]; then
    echo -e "\033[31m文件解压失败！\033[0m"
    exit 1
fi
chmod 755 "$CRASHDIR/crash" "$CRASHDIR/start.sh" "$CRASHDIR/menu.sh" 2>/dev/null

# 初始化（由 Rust 二进制完成）
CRASHDIR="$CRASHDIR" my_alias="$my_alias" url="$url" "$CRASHDIR/crash" -i || {
    echo -e "\033[31m初始化失败！\033[0m"
    exit 1
}

echo "-----------------------------------------------"
echo -e "\033[32mShellCrash-Rs 已经安装成功!\033[0m"
echo -e "请输入 \033[30;47m$my_alias\033[0m 命令管理，进入菜单导入配置文件后即可启动。"
echo "-----------------------------------------------"
