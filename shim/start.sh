#!/bin/sh
# Copyright (C) zhemed
# ShellCrash-Rs 兼容层：开机钩子 / 平台 init / 文档约定都通过 start.sh 调用服务控制。
# 这里只做转发，真正的业务逻辑全部在 Rust 二进制 crash 中。

CRASHDIR=${CRASHDIR:-$(cd "$(dirname "$0")" && pwd)}
exec "$CRASHDIR/crash" -s "$@"
