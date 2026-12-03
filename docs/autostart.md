# ShellCrash-Rs 开机自启（iKuai 通用 init）

本版本只服务本机 iKuai（arm64，`/init` 为自定义 bash init），不包含 systemd / procd / OpenRC
等系统守护进程适配，也不使用 cron 守护进程。Rust 版与 shell 版的钩子约定完全一致。

## 1. 推荐方式：镜像固定 source 一个钩子文件

在 `/init` 的 `exec /bin/bash` **之前**加一行：

```sh
[ -f /etc/ikvm/shellcrash-boot.sh ] && . /etc/ikvm/shellcrash-boot.sh
```

之后 ShellCrash 只管理 `/etc/ikvm/shellcrash-boot.sh`：

- 启用开机启动时创建该文件并写入受管块；禁用时只删块/删文件；
- **完全不修改 `/init`**，镜像重建也不会把 `/init` 写脏；
- 不受 `/init` 末尾 `exec /bin/bash` 影响。

ShellCrash 通过 `/init` 中是否出现 `shellcrash-boot` 自动识别这种模式。

## 2. 兼容方式：`/init` 里已有手写调用

镜像里的现有写法仍可直接使用：

```sh
for d in /usr/share/ShellCrash; do
    if [ -x "$d/start.sh" ] && [ ! -f "$d/.dis_startup" ]; then
        "$d/start.sh" start >/tmp/ShellCrash-boot.log 2>&1 &
        break
    fi
done
```

约定：

- 调用前检查 `$CRASHDIR/.dis_startup`，存在则跳过（尊重“禁止自启”）；
- `start.sh start` 可重复调用（会先停旧实例）；内核在后台运行。

这种模式下 ShellCrash-Rs 只做检测，不会改写 `/init`。

## 3. 检测规则

`boot_hook_detected` 不按裸字符串判断，只认：

1. 受管标记块（`# >>> ShellCrash autostart >>>`）；
2. 精确的 `start.sh start` 调用（忽略注释、普通提到 ShellCrash 的文本）。

## 4. 写入规则（首次启用/手动指定）

- 优先使用镜像固定钩子 `/etc/ikvm/shellcrash-boot.sh`；
- 否则使用配置项 `boot_hook` 指定的文件；
- 再否则在已有调用处复用；新盘没有调用时，允许向可写的 `/init` 首次写入；
- 目标文件若含 `exec` 语句，受管块会**插入到第一条顶层 `exec` 之前**，不会被 `exec` 吞掉。

## 5. 菜单「4 启动设置」

| 项 | 说明 |
|---|---|
| 1 开机启动 | 允许/禁止自启；禁止时移除受管块并写入 `.dis_startup` |
| 2 自启延时 | 启动后延迟 N 秒再拉起服务（`start_delay`） |
| 3 平台启动钩子 | 显示/指定 `boot_hook` 文件；目录存在即可，首次启用时自动创建 |

## 6. 相关文件

- `scripts/libs/check_platform.sh`（启动钩子探测与维护）
- `scripts/libs/check_autostart.sh`（自启状态检测）
- `scripts/menus/4_setboot.sh`（启动设置菜单）
- `shim/start.sh`（兼容转发壳，实际执行 `crash -s "$@"`）
