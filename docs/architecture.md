# 架构与 shell → Rust 映射

Rust 版把 shell 版的全部业务逻辑迁到 `src/`，运行时只有一个二进制 `crash` 加两个兼容转发壳。

## 模块划分

| Rust 模块 | 职责 | 对应 shell 脚本 |
|---|---|---|
| `src/conf.rs` | `key=value` 配置读写，兼容 shell 引号/变量展开 | `libs/get_config.sh`、`libs/set_config.sh` |
| `src/ctx.rs` | 运行上下文：安装目录、配置、运行参数、端口/mark/table 默认值 | `libs/get_config.sh` 的全局变量 |
| `src/util.rs` | 外部命令执行、文件操作、终端输入、时间/base64 工具 | 各处零散命令 |
| `src/logx.rs` | 控制台彩色日志 + `$TMPDIR/ShellCrash.log`（200 行滚动） | `libs/logger.sh` |
| `src/procx.rs` | pidof / killall / root 判定 / setsid 后台启动 | `libs/check_cmd.sh`、各处 `pidof` |
| `src/platform.rs` | 平台 init 钩子探测/写入/删除、自启状态 | `libs/check_platform.sh`、`libs/check_autostart.sh` |
| `src/net.rs` | curl/wget 下载、代理与证书策略、固定提交号资产 URL | `libs/web_get.sh`、`libs/web_get_bin.sh`、`libs/set_proxy.sh` |
| `src/core.rs` | 内核解压/查找/校验/下载/版本探测、`format`/`check` 调用 | `libs/core_tools.sh`、`starts/check_core.sh` |
| `src/geo.rs` | CN-IP/规则集检查下载、ipset restore 生成 | `starts/check_geo.sh`、`starts/check_cnip.sh` |
| `src/firewall.rs` | Tproxy/iptables/DNS 劫持/QUIC 的启动与停止计划 + 执行 | `starts/fw_getlanip.sh`、`fw_iptables.sh`、`fw_start.sh`、`fw_stop.sh` |
| `src/singbox/modify.rs` | 配置片段装配、自定义 jsons 覆盖、内核 `check` 校验、订阅下载 | `starts/singbox_modify.sh`、`starts/singbox_config_check.sh`、`starts/core_config.sh` |
| `src/singbox/dns.rs` | DNS 服务器字符串解析、fake-ip 过滤列表分类 | `singbox_modify.sh` 内部函数 |
| `src/service.rs` | `start` / `stop` / `restart`、bfstart / afstart / start_error 编排 | `start.sh`、`starts/bfstart.sh`、`afstart.sh`、`start_legacy.sh`、`start_error.sh` |
| `src/status.rs` | 运行状态、host 探测、端口占用检查 | `menus/running_status.sh`、`menus/check_port.sh`、`menu.sh` 的 `ckstatus` |
| `src/install.rs` | 初始化安装目录、profile 快捷命令、卸载 | `init.sh`、`menus/uninstall.sh` |
| `src/update.rs` | 检查更新、更新脚本/内核/数据库 | `menus/9_upgrade.sh` 的非交互部分 |
| `src/version.rs` | 本机/远端版本清单（`bin/version`）解析与比较 | `menus/9_upgrade.sh` 的版本读取 |
| `src/menu/*` | 各级交互菜单 | `menu.sh`、`menus/*.sh` |
| `shim/start.sh`、`shim/menu.sh` | 兼容转发壳（只做 `exec`） | 无（shell 版本体即入口） |

## 启动流程（与 shell 版一致）

```
crash -s start
  ├─ 若已有 CrashCore 实例 → stop
  ├─ 清理防火墙残留
  ├─ 删除 .start_error
  └─ 后台 worker：crash __svc-start-worker
       ├─ bfstart
       │   ├─ 检查/下载用户配置（jsons/config.json）
       │   ├─ 检查内核，预下载 cn.srs 规则集
       │   ├─ 准备 $TMPDIR/jsons 并装配配置片段（或 disoverride 时直接软链）
       │   └─ CN-IP 绕过：生成 ipset
       ├─ start_legacy：setsid 启动 CrashCore，写 shellcrash.pid
       └─ afstart
           ├─ 可选启动延时
           ├─ 等待内核就绪（最多 15 秒）
           ├─ 配置 Tproxy / iptables / 策略路由
           ├─ 写 crash_start_time
           └─ 内核存活校验；失败则收集 core_test.log 并标记 .start_error
```

## 配置装配顺序（`src/singbox/modify.rs`）

1. `CrashCore format -c jsons/config.json` 解析用户配置，提取 `outbounds` / `route`
2. 生成片段：`log.json`、`add_hosts.json`、`dns.json`、`add_rule_set.json`、`add_route.json`、
   `certificate.json`、`inbounds.json`、`outbounds.json`、`route.json`、`add_outbounds.json`
3. 应用用户自定义 jsons：覆盖类（log/dns/ntp/certificate/experimental）与增量类
   （others/endpoints/inbounds/outbounds/route/services）
4. `CrashCore check -D BINDIR -C TMPDIR/jsons` 校验；失败则回滚自定义文件并还原基础配置
5. 清理临时文件

生成顺序与内容与 shell 版逐字段对齐，仓库内的 `tests/fixtures/golden/{A,B,C}` 就是用 shell 版
+ 官方 sing-box 1.13.18 生成的参考结果，集成测试会做语义对比；防火墙命令序列同样用 shell 版
+ fake 命令录制为 `tests/fixtures/firewall/p{1,2,3}-*.txt` 并逐条比对。

## 兼容性约定

- 配置文件格式：`configs/ShellCrash.cfg`、`configs/command.env` 保持 shell 赋值语法
- 目录：`jsons/`、`ruleset/`、`$TMPDIR/jsons`、`$TMPDIR/CrashCore`、`$TMPDIR/ShellCrash.log` 等不变
- 外部入口：`start.sh start|stop|restart`、`menu.sh`、`/etc/profile` 别名、`/usr/local/bin/<alias>`
- 开机自启受管块标记：`# >>> ShellCrash autostart >>>` / `# <<< ShellCrash autostart <<<`
