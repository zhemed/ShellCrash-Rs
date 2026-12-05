# ShellCrash-Rs（Rust 重写版）

基于 [ShellCrash](https://github.com/zhemed/ShellCrash) 1.9.4-ikuai 的 **Rust 重写版**：保留原有的
Tproxy + iptables + 仅劫持局域网 + CrashCore-Rs（Rust 重写）内核方案，把全部业务逻辑从 shell 脚本迁移到
单个静态链接的 Rust 二进制 `crash`。

- 上游参考：`https://github.com/zhemed/ShellCrash`（shell 版，仍可继续使用）
- 本仓库：`https://github.com/zhemed/ShellCrash-Rs`（Rust 版）

> 运行包内只有 `crash` 二进制、两个兼容转发壳（`start.sh` / `menu.sh`）和公共列表；
> 配置格式、安装目录、命令入口、开机自启约定与 shell 版保持一致，可原地升级/回退。

## 特性

- 仅服务本机 iKuai（arm64，musl 用户态）
- 默认搭载 **CrashCore-Rs 0.13.1**（Rust 重写、IPv4-only 子集内核；0.12.3–0.13.1 集中做 DNS UDP 传输重写、内存峰值与 RSS 兜底、mmap 分配器、TCP 连接上限等稳定性优化；0.12 起做了稳定性加固与数据面性能优化，mixed 入站支持 HTTP 代理 + SOCKS5，hysteria2 支持 Brutal 拥塞控制 / TLS 会话恢复与 0-RTT / 连接复用，嗅探支持 TLS SNI / HTTP Host / QUIC Initial SNI；配置格式沿用 sing-box 子集，
  但版本号只报告内核自身版本，不再暴露 sing-box 兼容版本号）；
  启动时按内核二进制自动识别类型——检测到官方 Go 内核（如回滚场景）会自动退回 "::" 监听、
  remote 规则集等官方配置写法，两种内核共用同一份管理器与用户配置
- Tproxy 透明代理（TCP + UDP），iptables 后端
- 仅劫持局域网流量（不改本机流量、无旁路由转发）
- 支持 IPv6、CN-IP 绕过、QUIC 过滤、局域网黑白名单、常用端口过滤
- 与 iKuai 平台集成：`/init` 启动钩子，按平台约定开机自启
- 开机自启：平台 init 调用 `start.sh start`（iKuai 的 `/init`），尊重 `.dis_startup`
- 内核、CN-IP、规则集等资源均由本仓库托管，更新源固定为本仓库
- 配置装配（DNS fake-ip、路由规则、出站合并、自定义 jsons 覆盖/校验）全部由 Rust 实现，并保留
  `sing-box check` 兜底校验

## 版本号约定

| 版本 | 含义 | 位置 |
|---|---|---|
| `0.13.1` | CrashCore-Rs 内核版本（唯一内核版本号） | 内核 `CrashCore version` 首行/第二行；管理器 `core_v`、内核更新菜单 |
| `2.2.0` | ShellCrash-Rs 管理器版本 | `crash -v`、`$CRASHDIR/version` |

> `1.13.18` 只作为“配置格式参考”保留在文档/测试中，不再出现在任何版本输出或更新比较里。

## 与 shell 版的差异

| 项 | Rust 版 | shell 版 |
|---|---|---|
| 运行时 | 单个 aarch64-musl 静态二进制 | 30+ 个 shell 脚本 |
| 入口 | `crash`（`-s start/stop/restart`、`-i`、`-u`、无参数进菜单） | `menu.sh` / `start.sh` / `init.sh` |
| 配置装配 | `serde_json` 结构化处理，语义等价 | sed/awk 文本处理 |
| 外部命令 | 同样的 curl/wget/tar/gzip/iptables/ipset/ip | 同左 |
| 配置/目录 | 完全兼容（`configs/ShellCrash.cfg`、`configs/command.env`、`jsons/`、`/tmp/ShellCrash`） | 同左 |
| 兼容壳 | 仅 `start.sh`、`menu.sh` 两行转发脚本 | 无 |
| 开机自启 | 与 shell 版相同的受管块约定 | 同左 |

## 环境要求

- **root 权限（uid = 0）**
- 依赖：`curl` 或 `wget`、`tar`、`gzip`；`iptables`（需 TPROXY 模块）、`ipset`；可选 `netstat`
- 架构：仅 arm64 / aarch64，musl 或 glibc 用户态均可（二进制静态链接）

> **关于 root**：本机（iKuai KVM）SSH 登录用户是 `sshd`，但 uid 为 0，**没有 sudo、也没有 root 账号**。
> 直接在当前登录会话里粘贴执行即可，**不需要** `sudo -i`、`su` 或切换用户。

## 安装

### 推荐：zrco 镜像（国内网络更快）

```sh
export url='https://zrco.cc/gh/zhemed/ShellCrash-Rs/main' && bash -c "$(curl -kfsSl $url/install.sh)" && . /etc/profile &> /dev/null
```

> 该镜像由本项目自建（nginx 反代 GitHub raw，覆盖 ShellCrash-Rs 与 CrashCore-Rs 两个仓库），
> 安装后 `update_url` 写入镜像地址；**脚本更新、内核更新、数据库更新、版本清单检查全部走
> `update_url`**，不会直连 GitHub；旧配置里遗留的 GitHub 直连地址会被自动迁移到镜像。
> 下载路径会追加时间戳绕过 GitHub raw 的分支缓存；按资产固定提交号下载同样可用。
> 镜像配置见 [docs/mirror.md](docs/mirror.md)。

### 备用：GitHub 直连

```sh
export url='https://raw.githubusercontent.com/zhemed/ShellCrash-Rs/main' && bash -c "$(curl -kfsSl $url/install.sh)" && . /etc/profile &> /dev/null
```

### 无 curl 时（wget）

```sh
export url='https://zrco.cc/gh/zhemed/ShellCrash-Rs/main' && wget -q --no-check-certificate -O /tmp/install.sh $url/install.sh && bash /tmp/install.sh && . /etc/profile &> /dev/null
```

安装脚本固定使用：

- 安装目录：`/usr/share/ShellCrash`（可用环境变量 `CRASHDIR` 覆盖）
- 命令别名：默认 `sc`（可用环境变量 `my_alias` 覆盖，如 `my_alias=crash`）

## 使用

```sh
crash        # 进入对话菜单（按安装时选择的别名调用）
crash -h     # 查看帮助
crash -s start|stop|restart   # 服务启停
crash -i     # 重新初始化运行目录（幂等）
crash -u     # 卸载
```

安装后 Tproxy + iptables + 仅劫持局域网的配置已自动完成，导入配置文件（菜单 5）后启动即可。

配置文件目录：安装时选择的 `$CRASHDIR`（如 `/usr/share/ShellCrash`）。

## 开机自启

- 平台 init 调用

  ```sh
  "$CRASHDIR"/start.sh start
  ```

  `start.sh` 是兼容转发壳，实际执行 `crash -s start`。
  ShellCrash 会自动识别该启动钩子（也支持在「启动设置 → 3 平台启动钩子」中指定 `boot_hook` 文件）。
  平台约定与 `.dis_startup` 语义见 [docs/autostart.md](docs/autostart.md)。

## 目录结构

```
/usr/share/ShellCrash/
├── crash                  # Rust 主程序（aarch64-musl 静态链接）
├── start.sh               # 兼容转发壳：exec crash -s "$@"
├── menu.sh                # 兼容转发壳：exec crash "$@"
├── version                # 管理脚本版本
├── assets.conf            # 打包时注入的资产固定提交号
├── configs/
│   ├── ShellCrash.cfg     # 主配置（与 shell 版格式相同）
│   ├── command.env        # 运行目录与启动命令
│   ├── fake_ip_filter.list
│   ├── fallback_filter.list
│   ├── mac / ip_filter    # 局域网过滤列表
├── jsons/                 # 用户配置与自定义 json 覆盖
└── ruleset/               # 规则集文件
```

运行目录：`/tmp/ShellCrash`（`TMPDIR` 可配置）

```
/tmp/ShellCrash/
├── CrashCore              # 由 BINDIR/CrashCore.gz 解压的内核
├── jsons/                 # 启动时生成的 sing-box 配置片段
├── ShellCrash.log         # 运行日志
├── shellcrash.pid         # 内核 pid
└── crash_start_time       # 启动时间
```

## 开发与构建

与 shell 版一致，本项目**不配置 CI**（不跑 GitHub Actions），所有构建、测试、打包都在本机完成，产物直接提交进仓库：

```sh
tools/release.sh               # 一键：fmt + clippy + 测试 + 交叉编译 + 打包
tools/release.sh --commit      # 打包后顺便提交运行包（不 push）
tools/build.sh                 # 只交叉编译 → dist/crash
tools/pack.sh                  # 只生成运行包 ShellCrash-Rs.tar.gz
```

交叉编译需要 `rustup target add aarch64-unknown-linux-musl` 与 `gcc-aarch64-linux-gnu`；
详见 [docs/dev.md](docs/dev.md)。模块与 shell 脚本的对应关系见 [docs/architecture.md](docs/architecture.md)。

## 内核守护与崩溃诊断

内核由 `$TMPDIR/kernel-supervisor.sh` 守护启动：

- 每次内核退出都会把时间、退出码、信号写入 `$TMPDIR/CrashCore-exit.log`，异常退出会自动重启
  （前 20 次间隔 3 秒，之后 15 秒），避免崩溃后长时间断网；
- 内核日志在 `$TMPDIR/CrashCore.log`（追加写，每次启动可用 `sing-box ... starting` 行区分实例）；
- CrashCore-Rs 0.7.2 起自带崩溃诊断（0.8.0 起版本号只报自身版本）：致命信号写入 `$TMPDIR/CrashCore-crash.log`，
  同时尽量打开 core dump（`ulimit -c unlimited` + `RLIMIT_CORE`）与内核 `exception-trace`，
  每 10 分钟记录一次 `health: rss=... threads=... fds=...`；
- 管理器 `stop` 会写 `$TMPDIR/.kernel-stop` 标记，守护进程随之退出、不再拉起内核。

## 内核类型与回滚

管理器在每次启动前用 `CrashCore -h` 自动识别内核类型，并写入 `core_flavor`：

| core_flavor | 内核 | 生成配置的差异 |
|---|---|---|
| `crashcore`（默认） | CrashCore-Rs（Rust） | 入站监听 `0.0.0.0`、DNS 固定 `ipv4_only`、fakeip 不写 `inet6_range`、`rule_set` 用本地 `ruleset/cn.srs` |
| `singbox` | 官方 SagerNet sing-box | 入站监听 `::`、按 `ipv6_dns` 选策略、`rule_set` 用 remote URL |

回滚到官方 Go 内核：把官方 sing-box（linux-arm64-musl，需支持 sing-box 1.13 配置格式）打成
`CrashCore.tar.gz` 放到 `/usr/share/ShellCrash/CrashCore.tar.gz`，删除 `/tmp/ShellCrash/CrashCore`
后 `crash -s restart` 即可；管理器会自动识别并切回 `singbox` 分支。

> 内核版本从 0.8.0 起不再输出 sing-box 兼容版本号，因此：
> **升级顺序必须是先管理器 2.2.0、再内核 0.8.0**。旧管理器（≤2.1.2）读不到新内核版本，
> 且其 `-h` 校验不认新内核；管理器 2.2.0 同时兼容新旧内核，可用于过渡/回滚。

## fake-IP 映射容量（内核 0.12.2+）

内核默认最多维护 **16384** 条 fake-IP ↔ 域名映射（FIFO 淘汰最旧条目，防止长跑内存持续增长）。

- 正常家用/办公不会触到这个上限，一般无需调整；
- 如需调整，在使用自定义 `jsons/dns.json` 覆盖 DNS 配置时，给 `type: "fakeip"` 的 server 加
  `"cache_capacity": 4096`（不写或 `0` = 默认 16384）；
- 注意 `jsons/dns.json` 是**完整覆盖**文件，必须包含完整 DNS 配置，不是增量片段。

## DNS 设置菜单

功能设置 → 「2 DNS设置」只保留 CrashCore-Rs 支持的项：

| 菜单项 | 说明 |
|---|---|
| 当前模式 | MIX（CN 域名 realip、其他 fake-ip），固定不可切换 |
| DNS 防泄漏 | `dns_protect`，默认 ON |
| Hosts 优化 | `hosts_opt`，默认 ON（本机 hosts + NTP 劫持） |
| DNS 劫持端口 | 同时调整监听口与 iptables REDIRECT 目标，保持两者一致 |
| Fake-ip 过滤列表 | 管理 `configs/fake_ip_filter`（命中条目走直连解析，不分配 fake-ip） |
| 修改 DNS 服务器 | 直连 / 最终 / 引导 DNS，支持 `udp`、`tcp`、DoT、DoH |

未提供：**Route / Redir 模式**（需要内核“DNS 经代理查询”即 detour，当前内核不支持）、
**ECS 优化**（内核未实现）。

## 嗅探能力边界（内核 0.13.1）

- TCP 嗅探：TLS ClientHello SNI、HTTP Host（含分片 ClientHello 重组）
- UDP 嗅探：QUIC Initial 的 SNI（含跨包 ClientHello 重组、陈旧 fake-ip 用 SNI 覆盖成域名）
- 其它 UDP 协议（STUN / DTLS / BitTorrent 等）不做嗅探，按原始目标处理
- ECH（Encrypted ClientHello）场景看不到 SNI，只能按 IP 处理；如遇 fake-ip + ECH 的连接异常，
  可开启「过滤 QUIC 协议」让客户端回落 TCP

## 从 shell 版升级

直接用本仓库的 `install.sh` 覆盖安装即可：安装脚本会先停止旧服务，再解压新的运行包并执行
`crash -i` 初始化。已有的 `configs/ShellCrash.cfg`、`configs/command.env`、`jsons/`、`ruleset/`
会被保留并继续使用（初始化是幂等的，只补齐缺失项）。

## 许可

GPLv3，见 [LICENSE.txt](LICENSE.txt)。
