# 开发指南

## 工具链

- Rust **1.100.1**：仓库根 `rust-toolchain.toml` 已钉版本（含 `rustfmt`、`clippy` 与
  `aarch64-unknown-linux-musl` target），进入仓库后 rustup 会自动装好并对齐，无需手动 `rustup target add`。
  fmt/clippy/test 门禁都按这个版本跑——换版本会让 clippy 的 `-D warnings` 结果漂移。
- 交叉编译到 iKuai 还需要 `gcc-aarch64-linux-gnu`（只作为链接器驱动；musl CRT/libc 由 Rust 自带）

```sh
sudo apt-get install -y gcc-aarch64-linux-gnu
```

> 手动装 Rust 时用 `rustup toolchain install 1.100.1 --profile minimal \
>   --component rustfmt --component clippy --target aarch64-unknown-linux-musl`。

## 构建与测试

与 shell 版一致，本项目**不配置 CI**，全部在本机完成：

```sh
tools/release.sh               # 一键：fmt + clippy + test + 交叉编译 + 打包
tools/release.sh --skip-tests  # 跳过测试快速出包
tools/release.sh --commit      # 打包后自动提交运行包（不 push）

cargo test                     # 全部单元测试 + 集成测试
cargo build                    # 本机调试构建（target/debug/crash）
tools/build.sh                 # 交叉编译 aarch64-musl -> dist/crash
tools/pack.sh [commit]         # 打包 dist/crash + shim + 列表 -> ShellCrash-Rs.tar.gz
```

`tools/pack.sh` 会把资产固定提交号写入运行包里的 `assets.conf`；之后 `crash` 启动时按
`core_assets_commit` 从仓库拉取内核/数据库，避免分支缓存问题。默认提交号是当前 `HEAD`，
所以正常发布顺序是：**先提交资产（bin/ 等）→ 用该提交号打包 → 再提交运行包**。

## 测试分层

- 单元测试：配置解析/引号展开、DNS 字符串解析、fake-ip 过滤分类、iptables 命令计划、
  ipset 文本、配置片段生成、路由清理等
- `tests/assemble.rs`：用 mock 内核跑完整配置装配，与 `tests/fixtures/golden/{A,B,C}` 做语义对比
  （golden 由 shell 版 + 官方 sing-box 生成，见下）
- `tests/init.rs`：隔离目录里跑 `crash -i`，验证配置、运行参数、profile、软链等
- `tests/service.rs`：mock 内核 + 跳过防火墙，验证 `start`/`stop` 编排
- `src/firewall.rs` 内的 golden 测试：`tests/fixtures/firewall/p{1,2,3}-*.txt` 是用 **shell 版脚本 +
  fake iptables/ip/ip6tables/uci** 录制的命令序列，逐条校验 Rust 生成的防火墙计划（含 IPv4/IPv6、
  黑白名单、常用端口过滤、TPROXY/REDIRECT 能力差异）

### 重新生成 golden

需要一台能跑 arm64 的环境（或本机 qemu）：

```sh
# 1. 解压当前内核资产（bin/kernel/，CrashCore-Rs）或自备官方 sing-box（仅生成 golden 时需要）
mkdir -p /tmp/refgen && tar -xzf bin/kernel/CrashCore-linux-arm64-musl.tar.gz -C /tmp/refgen

# 2. 准备 shell 版参考目录（把 shell 版 scripts/ 与 public/ 放进去），
#    并把 $TMPDIR/CrashCore 指向 qemu-<arch> sing-box
qemu-aarch64-static /tmp/refgen/sing-box-*/sing-box format -c tests/fixtures/config-a.json \
  > tests/fixtures/formatted-a.json

# 3. 用 shell 版 modify_json 跑 fixtures 场景，产出 tests/fixtures/golden/<场景>/
#    （具体脚本见项目历史或按 docs/architecture.md 的启动流程模拟）
```

### 防火墙计划对齐（可选）

防火墙计划不依赖真实 iptables 就能校验：golden 文件来自 shell 版录制的命令序列，测试在
`cargo test firewall` 里逐条比对。若修改了 `src/firewall.rs`，应同步更新 golden（用 shell 版脚本
在 fake 命令环境下重新录制，参考上面的"重新生成 golden"）。

### 本地端到端验证（真实 sing-box）

```sh
# 用 qemu 跑 arm64 sing-box，验证生成的片段能被真实内核接受
SINGBOX=/tmp/refgen/sing-box-1.13.18-linux-arm64-musl/sing-box   # 官方 sing-box，仅测试用
qemu-aarch64-static $SINGBOX check -D <CRASHDIR> -C <TMPDIR>/jsons
```

`crash __modify` 只重新生成启动配置片段（不检查内核、不联网、不动防火墙），适合在设备上排查配置问题：

```sh
CRASHDIR=/usr/share/ShellCrash crash __modify && \
  /tmp/ShellCrash/CrashCore check -D /usr/share/ShellCrash -C /tmp/ShellCrash/jsons
```

还可以只打印防火墙命令计划、不执行：

```sh
CRASHDIR=/usr/share/ShellCrash crash __fw-plan        # 启动计划
CRASHDIR=/usr/share/ShellCrash crash __fw-plan stop   # 停止计划
```

> **qemu-user 限制**：qemu 用户态没有实现 `SO_MARK` 与 `IP_TRANSPARENT`，所以真实 sing-box
> 在 qemu 下会在 DNS（routing_mark）或 tproxy inbound 处报 `protocol not available`。
> 因此端到端验证分两部分：配置正确性用 `sing-box check` 验证，服务编排用 mock 内核
> （`tests/service.rs`）验证；真实运行需要在 arm64 设备上验证。

## 调试开关

| 环境变量 | 作用 |
|---|---|
| `SHELLCRASH_DRY_RUN=1` | 所有外部命令只打印不执行（会跳过只读命令的输出，慎用） |
| `SHELLCRASH_SKIP_FIREWALL=1` | 跳过 iptables / 路由配置（测试用） |
| `__platform_init` / `__platform_hook` | 覆盖平台 init / 固定钩子路径（测试用） |
| `__profile_path` / `__alias_bin_dir` | 覆盖 `/etc/profile` / `/usr/local/bin`（测试用） |
| `CRASHDIR` | 覆盖安装目录 |
| `url` / `my_alias` | 安装源与快捷命令名（传给 `crash -i`） |

## 发布流程（纯本地，与 shell 版一致）

1. 更新资产并提交：把 CrashCore-Rs 的 `dist/CrashCore-linux-arm64-musl.tar.gz`
   （内核 `tools/pack.sh` 产物，注意是 `arm64` 不是 `aarch64`）覆盖 `bin/kernel/`；
   同步 `bin/version` 的 `kernel_v`/`GeoIP_v` 与 `version`（管理器版本）。
   漏掉资产会出现"清单已经是新版本、下载到的还是旧内核"
2. `tools/release.sh`：fmt + clippy + 测试 + 交叉编译 + 打包一次完成
3. `tools/release.sh --commit` 提交运行包（`ShellCrash-Rs.tar.gz`），再手动 `git push`

> 不配置 GitHub Actions：本机构建更快，且资产固定提交号与本地提交严格对应；
> 发布产物就是仓库根目录的 `ShellCrash-Rs.tar.gz`，由设备直接下载。
>
> 发布后可顺手验证 zrco 镜像（`https://zrco.cc/gh/zhemed/ShellCrash-Rs/main/ShellCrash-Rs.tar.gz`
> 的 sha256 应与本地一致），镜像配置见 [mirror.md](mirror.md)。
