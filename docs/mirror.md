# zrco 镜像（安装 / 更新加速）

本项目的安装包、版本文件、内核与数据库都放在 GitHub 仓库，同时通过自建的
`zrco.cc` 反向代理提供镜像，国内网络下更快、更稳。

## 地址

| 用途 | 地址 |
|---|---|
| ShellCrash-Rs 安装/更新（推荐） | `https://zrco.cc/gh/zhemed/ShellCrash-Rs/main` |
| CrashCore-Rs 内核仓库文件 | `https://zrco.cc/gh/zhemed/CrashCore-Rs/<ref>/<path>` |
| GitHub 直连（备用，部分网络不可用） | `https://raw.githubusercontent.com/<owner>/<repo>/<ref>/<path>` |

镜像按 GitHub raw 路径原样映射：

```
https://zrco.cc/gh/zhemed/ShellCrash-Rs/<ref>/<path>
  -> https://raw.githubusercontent.com/zhemed/ShellCrash-Rs/<ref>/<path>
https://zrco.cc/gh/zhemed/CrashCore-Rs/<ref>/<path>
  -> https://raw.githubusercontent.com/zhemed/CrashCore-Rs/<ref>/<path>
```

`<ref>` 可以是分支（`main`）或资产固定提交号（`assets.conf` 里的 40 位 commit）。

## 服务端配置（zrco.cc / nginx）

镜像规则位于 VPS 的 `/etc/nginx/nginx.conf`，与旧 ShellCrash 镜像并列：

```nginx
# ShellCrash-Rs（Rust 重写版）安装/资源镜像：/gh/zhemed/ShellCrash-Rs/ -> raw.githubusercontent.com/
# 与 ShellCrash 一致：追加 ts 参数绕过 GitHub raw 的分支缓存
location ^~ /gh/zhemed/ShellCrash-Rs/ {
    rewrite ^/gh/zhemed/ShellCrash-Rs/(.*)$ /zhemed/ShellCrash-Rs/$1?ts=$msec break;
    proxy_pass https://raw.githubusercontent.com;
    proxy_set_header Host raw.githubusercontent.com;
    proxy_set_header Connection "";
    proxy_ssl_server_name on;
    proxy_set_header User-Agent "ShellCrash-Rs-Mirror";
}

# CrashCore-Rs（Rust 内核仓库）文件镜像
location ^~ /gh/zhemed/CrashCore-Rs/ {
    rewrite ^/gh/zhemed/CrashCore-Rs/(.*)$ /zhemed/CrashCore-Rs/$1?ts=$msec break;
    proxy_pass https://raw.githubusercontent.com;
    proxy_set_header Host raw.githubusercontent.com;
    proxy_set_header Connection "";
    proxy_ssl_server_name on;
    proxy_set_header User-Agent "CrashCore-Rs-Mirror";
}
```

> 注意：
> - 必须用 `^~` 前缀匹配，确保不会被站点的 `location /` 抢走；
> - 固定提交号（40 位 hex）下载的资产路径同样走这条规则，无需额外配置；
> - `ts=$msec` 只影响分支地址的缓存，固定提交号路径内容不变。

修改后：

```sh
nginx -t && systemctl reload nginx
```

备份：`/etc/nginx/backup/<时间戳>/nginx.conf`。

## 验证

```sh
# 版本文件
curl -s https://zrco.cc/gh/zhemed/ShellCrash-Rs/main/version

# 安装包（sha256 应与仓库根目录 ShellCrash-Rs.tar.gz 一致）
curl -s https://zrco.cc/gh/zhemed/ShellCrash-Rs/main/ShellCrash-Rs.tar.gz | sha256sum

# 固定提交号的内核资产（只取前 100KB 测连通与 Range 支持）
curl -s -r 0-102399 -o /dev/null -w '%{http_code} %{size_download}\n' \
  https://zrco.cc/gh/zhemed/ShellCrash-Rs/<commit>/bin/kernel/CrashCore-linux-arm64-musl.tar.gz

# 内核仓库文件（维护/排查用）
curl -s -o /dev/null -w '%{http_code} %{size_download}\n' \
  https://zrco.cc/gh/zhemed/CrashCore-Rs/main/docs/kernel-interface.md
```

## 安装后行为

`install.sh` 与 `crash -i` 会把安装时使用的 `$url` 写入 `configs/ShellCrash.cfg` 的
`update_url`；之后菜单里的「更新管理脚本 / 内核 / 数据库」都会走同一镜像，无需再改配置。

- SC 的**所有下载**（脚本包、内核资产、CN-IP/规则集、版本清单）都只通过 `update_url` 拼接，
  不内置任何 GitHub 地址；
- 从旧版本升级上来的配置如果 `update_url` 仍是 `raw.githubusercontent.com/zhemed/ShellCrash-Rs`，
  管理器启动时会**自动迁移**为 zrco 镜像并记录一条日志；
- 设备侧直连 GitHub raw 不可用的网络环境（实测 iKuai 会超时）不影响安装/更新。
