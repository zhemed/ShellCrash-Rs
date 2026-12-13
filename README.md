# ShellCrash-Rs（Rust 重写版）

基于 [ShellCrash](https://github.com/zhemed/ShellCrash) 1.9.4-ikuai 的 **Rust 重写版**：保留原有
Tproxy + iptables + 仅劫持局域网 + CrashCore-Rs 内核方案，把全部业务逻辑从 shell 脚本迁到单个静态链接的
Rust 二进制 `crash`。

> 配置格式、安装目录、命令入口、开机自启约定与 shell 版一致，可原地升级/回退。

## 特性

- 仅服务本机 iKuai（arm64，musl 用户态）
- 默认搭载 **CrashCore-Rs 0.13.11**（Rust 重写、IPv4-only 子集内核；配置格式沿用 sing-box 子集，
  但版本号只报内核自身版本）；启动按内核二进制自动识别类型，检测到官方 Go 内核（回滚场景）会自动
  退回 `::` 监听、remote 规则集等官方写法，两种内核共用同一套管理器与用户配置
- Tproxy 透明代理（TCP + UDP），iptables 后端
- 仅劫持局域网流量（不改本机流量、无旁路由转发）
- 支持 IPv6、CN-IP 绕过、QUIC 过滤、局域网黑白名单、常用端口过滤
- 与 iKuai 平台集成：`/init` 启动钩子，按平台约定开机自启（尊重 `.dis_startup`）
- 内核、CN-IP、规则集等资源由本仓库托管，更新统一走 `update_url`（默认 zrco 镜像）；
  版本清单与内核按分支更新（能发现新发布），数据库/规则集按打包时的固定提交号下载
- 配置装配（DNS fake-ip、路由规则、出站合并、自定义 jsons 覆盖/校验）全部由 Rust 实现，
  并保留内核 `check` 兜底校验

## 版本号约定

| 版本 | 含义 | 位置 |
|---|---|---|
| `0.13.11` | CrashCore-Rs 内核版本（唯一内核版本号） | 内核 `version` 输出；管理器 `core_v`、内核更新菜单 |
| `2.2.24` | ShellCrash-Rs 管理器版本 | `crash -v`、`$CRASHDIR/version` |

> `1.13.18` 只作为"配置格式参考"保留在文档/测试中，不再出现在任何版本输出或更新比较里。

## 与 shell 版的差异

| 项 | Rust 版 | shell 版 |
|---|---|---|
| 运行时 | 单个 aarch64-musl 静态二进制 | 30+ 个 shell 脚本 |
| 入口 | `crash`（`-s start/stop/restart`、`-i`、`-u`、无参数进菜单） | `menu.sh` / `start.sh` / `init.sh` |
| 配置装配 | `serde_json` 结构化处理，语义等价 | sed/awk 文本处理 |
| 外部命令 | 同样的 curl/wget/tar/gzip/iptables/ipset/ip | 同左 |
| 配置/目录 | 完全兼容（`configs/ShellCrash.cfg`、`configs/command.env`、`jsons/`、`/tmp/ShellCrash`） | 同左 |
| 兼容壳 | 仅 `start.sh`、`menu.sh` 两个转发脚本 | 无 |

## 环境要求

- **root 权限（uid = 0）**
- 依赖：`curl` 或 `wget`、`tar`、`gzip`；`iptables`（需 TPROXY 模块）、`ipset`；可选 `netstat`
- 架构：仅 arm64 / aarch64，musl 或 glibc 用户态均可（二进制静态链接）

> iKuai KVM 的 SSH 登录用户是 `sshd` 但 uid 为 0，没有 sudo、也没有 root 账号；直接粘贴执行即可。

## 安装

推荐 zrco 镜像（国内网络更快）：

```sh
export url='https://zrco.cc/gh/zhemed/ShellCrash-Rs/main' && bash -c "$(curl -kfsSl $url/install.sh)" && . /etc/profile &> /dev/null
```

备用 GitHub 直连 / 无 curl 时用 wget：

```sh
export url='https://raw.githubusercontent.com/zhemed/ShellCrash-Rs/main' && bash -c "$(curl -kfsSl $url/install.sh)" && . /etc/profile &> /dev/null
export url='https://zrco.cc/gh/zhemed/ShellCrash-Rs/main' && wget -q --no-check-certificate -O /tmp/install.sh $url/install.sh && bash /tmp/install.sh && . /etc/profile &> /dev/null
```

- 镜像由本项目自建（nginx 反代 GitHub raw，覆盖 ShellCrash-Rs 与 CrashCore-Rs）；安装后 `update_url`
  写入镜像地址，脚本/内核/数据库/版本清单更新都走它，旧配置里的 GitHub 直连地址会自动迁移
- 安装目录 `/usr/share/ShellCrash`（`CRASHDIR` 可覆盖），命令别名默认 `sc`（`my_alias` 可覆盖）

## 使用

```sh
crash        # 进入交互菜单
crash -h     # 查看帮助
crash -s start|stop|restart   # 服务启停
crash -i     # 重新初始化运行目录（幂等）
crash -u     # 卸载
```

装好后 Tproxy + iptables + 仅劫持局域网的配置已自动完成，导入配置文件（菜单 5）后启动即可。

## 开机自启

平台 init 调用 `"$CRASHDIR"/start.sh start`（兼容壳实际执行 `crash -s start`）。管理器会自动识别该
启动钩子，也支持在「启动设置 → 3 平台启动钩子」中指定 `boot_hook` 文件。平台约定与 `.dis_startup`
语义见 [docs/autostart.md](docs/autostart.md)。

## 目录结构

```
/usr/share/ShellCrash/
├── crash                  # Rust 主程序（aarch64-musl 静态链接）
├── start.sh / menu.sh     # 兼容转发壳：exec crash
├── version                # 管理器版本
├── assets.conf            # 打包时注入的资产固定提交号
├── configs/               # ShellCrash.cfg、command.env、过滤列表
├── jsons/                 # 用户配置与自定义 json 覆盖
└── ruleset/               # 规则集文件

/tmp/ShellCrash/           # 运行目录（TMPDIR 可配置）
├── CrashCore              # 由 BINDIR/CrashCore.gz 解压的内核
├── jsons/                 # 启动时生成的内核配置片段
├── ShellCrash.log         # 运行日志
├── shellcrash.pid         # 内核 pid
└── crash_start_time       # 启动时间
```

## 内核守护与崩溃诊断

内核由 `$TMPDIR/kernel-supervisor.sh` 守护启动：

- 每次退出把时间、退出码、信号写入 `$TMPDIR/CrashCore-exit.log`，异常退出自动重启（前 20 次间隔
  3 秒，其后 30 次 15 秒，再往后退避到 300 秒并记一条 ERROR），避免崩溃后长时间断网
- 内核日志在 `$TMPDIR/CrashCore.log`（追加写，每次启动以 `CrashCore-Rs <版本> starting` 行标记新实例）
- 0.7.2 起自带崩溃诊断：致命信号写 `$TMPDIR/CrashCore-crash.log`，尽量打开 core dump 与内核
  `exception-trace`，每 10 分钟记录一次 `health: rss=... threads=... fds=...`
- 管理器 `stop` 会写 `$TMPDIR/.kernel-stop` 标记，守护进程随之退出、不再拉起内核

## 内核类型与回滚

管理器在每次启动前用 `CrashCore -h` 自动识别内核类型，并写入 `core_flavor`：

| core_flavor | 内核 | 生成配置的差异 |
|---|---|---|
| `crashcore`（默认） | CrashCore-Rs（Rust） | 入站监听 `0.0.0.0`、DNS 固定 `ipv4_only`、fakeip 不写 `inet6_range`、`rule_set` 用本地 `ruleset/cn.srs` |
| `singbox` | 官方 SagerNet sing-box | 入站监听 `::`、按 `ipv6_dns` 选策略、`rule_set` 用 remote URL |

回滚到官方 Go 内核：把官方 sing-box（linux-arm64-musl，需支持 sing-box 1.13 配置格式）打成
`CrashCore.tar.gz` 放到 `/usr/share/ShellCrash/`，删除 `/tmp/ShellCrash/CrashCore` 后
`crash -s restart`，管理器会自动识别并切回 `singbox` 分支。

> 内核从 0.8.0 起不再输出 sing-box 兼容版本号，因此**从 ≤2.1.2 升级**时要先升管理器到 2.2.0、再升内核到
> 0.8.0：旧管理器读不到新内核版本号，且 `-h` 校验不认新内核；2.2.0 同时兼容新旧内核，可用于过渡/回滚。

## fake-IP 映射容量（内核 0.12.2+）

内核默认最多维护 **16384** 条 fake-IP ↔ 域名映射（FIFO 淘汰最旧条目，防止长跑内存持续增长）。

- 家用/办公一般触不到上限，无需调整
- 需要调整时，在自定义 `jsons/dns.json`（完整覆盖文件）里给 `type: "fakeip"` 的 server 加
  `"cache_capacity": 4096`（不写或 `0` = 默认 16384）

## 嗅探能力边界（内核 0.13.11）

- TCP：TLS ClientHello SNI、HTTP Host（含分片 ClientHello 重组）
- UDP：QUIC Initial 的 SNI（含跨包重组、陈旧 fake-ip 用 SNI 覆盖成域名）；STUN / DTLS / BitTorrent
  等不做嗅探，按原始目标处理
- ECH 场景看不到 SNI，只能按 IP 处理；fake-ip + ECH 连接异常时可开启「过滤 QUIC 协议」让客户端回落 TCP

## 开发与构建

本项目**不配置 CI**，构建、测试、打包都在本机完成，产物直接提交进仓库：

```sh
tools/release.sh               # 一键：fmt + clippy + 测试 + 交叉编译 + 打包
tools/release.sh --commit      # 打包后顺便提交运行包（不 push）
tools/build.sh                 # 只交叉编译 → dist/crash
tools/pack.sh                  # 只生成运行包 ShellCrash-Rs.tar.gz
cargo test                     # 单元 + 集成测试
```

工具链由 `rust-toolchain.toml` 钉在 **Rust 1.100.1**（含 rustfmt/clippy 与 aarch64-musl target），
进入仓库自动对齐；交叉编译另需 `gcc-aarch64-linux-gnu` 作为链接器驱动。细节见
[docs/dev.md](docs/dev.md)，模块与 shell 脚本的对应关系见 [docs/architecture.md](docs/architecture.md)。

## 从 shell 版升级

用本仓库的 `install.sh` 覆盖安装：脚本会先停旧服务，再解压新运行包并执行 `crash -i`。已有的
`configs/ShellCrash.cfg`、`configs/command.env`、`jsons/`、`ruleset/` 会保留（初始化幂等，只补缺失项）。

## 许可

GPLv3，见 [LICENSE.txt](LICENSE.txt)。
