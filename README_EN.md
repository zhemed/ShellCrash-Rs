# ShellCrash-Rs (Rust rewrite)

A Rust rewrite of [ShellCrash](https://github.com/zhemed/ShellCrash) 1.9.4-ikuai: the same
Tproxy + iptables + LAN-only hijacking setup, now running the **CrashCore-Rs** Rust kernel
(sing-box-compatible config subset) with all runtime logic in one statically linked Rust
binary (`crash`) instead of 30+ shell scripts.

Config format, install directory, command entry points and autostart conventions are identical
to the shell version, so an in-place upgrade/downgrade is possible.

Current versions: kernel **0.13.7**, manager **2.2.20** (`crash -v`). `1.13.18` is only kept as
a config-format reference in docs/tests and never appears in version output.

## Features

- iKuai / arm64 / musl target; kernel type is detected at startup (an official Go sing-box
  rollback switches to `::` listen and remote rule-sets automatically)
- Tproxy transparent proxy (TCP + UDP) with iptables
- LAN-only hijacking (no local traffic, no bypass router forwarding)
- IPv6 support, CN-IP bypass, QUIC filtering, LAN MAC/IP allow/deny lists, common-port filtering
- iKuai integration: managed autostart block in the platform `/init` (or a fixed hook file)
- All resources (core, geodata, rule-set) hosted by this repository, updated via `update_url`
  (zrco mirror by default); the version manifest and kernel follow the branch so new
  releases are discovered, while geodata/rule-set stay pinned to the packaging commit
- Config assembly (fake-ip DNS, route rules, outbound merge, custom JSON overrides + kernel
  `check`) implemented in Rust with `serde_json`

## Requirements

- root (uid = 0)
- `curl` or `wget`, `tar`, `gzip`; `iptables` (TPROXY), `ipset`; optional `netstat`
- arm64 / aarch64 only (static binary, musl or glibc userland)

## Install

Recommended (self-hosted zrco mirror, faster in CN):

```sh
export url='https://zrco.cc/gh/zhemed/ShellCrash-Rs/main' && bash -c "$(curl -kfsSl $url/install.sh)" && . /etc/profile &> /dev/null
```

Fallback: GitHub raw, or wget when curl is missing:

```sh
export url='https://raw.githubusercontent.com/zhemed/ShellCrash-Rs/main' && bash -c "$(curl -kfsSl $url/install.sh)" && . /etc/profile &> /dev/null
export url='https://zrco.cc/gh/zhemed/ShellCrash-Rs/main' && wget -q --no-check-certificate -O /tmp/install.sh $url/install.sh && bash /tmp/install.sh && . /etc/profile &> /dev/null
```

- Install directory: `/usr/share/ShellCrash` (override with `CRASHDIR`)
- Command alias: `sc` by default (override with `my_alias`)
- Script, kernel, database and version-manifest updates all go through `update_url`; a legacy
  GitHub raw URL is migrated automatically

## Usage

```sh
crash                          # interactive menu
crash -h                       # help
crash -s start|stop|restart    # service control
crash -i                       # initialize runtime directory (idempotent)
crash -u                       # uninstall
```

Tproxy + iptables + LAN-only hijacking is configured automatically; import a profile (menu 5)
and start the service. Runtime state lives in `/tmp/ShellCrash` (`TMPDIR`), where the kernel is
supervised by `kernel-supervisor.sh` (exits logged to `CrashCore-exit.log`, auto-restarted).

## Autostart

The platform init calls `"$CRASHDIR"/start.sh start`, a forwarding shim for `crash -s start`.
See [docs/autostart.md](docs/autostart.md).

## Build

No CI: everything is built, tested and packed locally.

```sh
cargo test
tools/release.sh   # fmt + clippy + test + cross-compile + pack
tools/build.sh     # cross-compile aarch64-unknown-linux-musl -> dist/crash
tools/pack.sh      # build runtime package ShellCrash-Rs.tar.gz
```

The toolchain is pinned to **Rust 1.100.1** by `rust-toolchain.toml` (rustfmt, clippy and the
aarch64-musl target included); cross-compiling also needs `gcc-aarch64-linux-gnu` as the linker
driver. See [docs/dev.md](docs/dev.md) and [docs/architecture.md](docs/architecture.md).

## License

GPLv3, see [LICENSE.txt](LICENSE.txt).
