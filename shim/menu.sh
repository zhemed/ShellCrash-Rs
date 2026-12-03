#!/bin/sh
# Copyright (C) zhemed
# ShellCrash-Rs 兼容层：/etc/profile 里的快捷命令与历史脚本都通过 menu.sh 进入菜单。
# 这里只做转发，真正的菜单逻辑全部在 Rust 二进制 crash 中。

CRASHDIR=${CRASHDIR:-$(cd "$(dirname "$0")" && pwd)}
exec "$CRASHDIR/crash" "$@"
