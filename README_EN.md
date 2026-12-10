# ShellCrash-Rs (Rust rewrite)

A Rust rewrite of [ShellCrash](https://github.com/zhemed/ShellCrash) 1.9.4-ikuai: the same
Tproxy + iptables + LAN-only hijacking setup with the official sing-box core, but all runtime
logic lives in one statically linked Rust binary (`crash`) instead of 30+ shell scripts.

- Upstream (shell version): <https://github.com/zhemed/ShellCrash>
- This repository (Rust version): <https://github.com/zhemed/ShellCrash-Rs>

The runtime package contains the `crash` binary, two tiny forwarding shims (`start.sh`,
`menu.sh`) and the public lists. Configuration format, install directory, command entry points
and autostart conventions are identical to the shell version, so an in-place upgrade/downgrade
is possible.

## Features

- iKuai / arm64 / musl target, **CrashCore-Rs 0.13.3** (Rust kernel, sing-box-compatible config subset)
- Tproxy transparent proxy (TCP + UDP) with iptables
- LAN-only hijacking (no local traffic, no bypass router forwarding)
- IPv6 support, CN-IP bypass, QUIC filtering, LAN MAC/IP allow/deny lists, common-port filtering
- iKuai integration: managed autostart block in the platform `/init` (or a fixed hook file)
- All resources (core, geodata, rule-set) hosted by this repository and pinned to a commit
- Config assembly (fake-ip DNS, route rules, outbound merge, custom JSON overrides + `sing-box check`)
  implemented in Rust with `serde_json`

## Requirements

- root (uid = 0)
- `curl` or `wget`, `tar`, `gzip`; `iptables` (TPROXY), `ipset`; optional `netstat`
- arm64 / aarch64 only

## Install

Recommended (self-hosted zrco mirror, faster in CN):

```sh
export url='https://zrco.cc/gh/zhemed/ShellCrash-Rs/main' && bash -c "$(curl -kfsSl $url/install.sh)" && . /etc/profile &> /dev/null
```

Or with wget:

```sh
export url='https://zrco.cc/gh/zhemed/ShellCrash-Rs/main' && wget -q --no-check-certificate -O /tmp/install.sh $url/install.sh && bash /tmp/install.sh && . /etc/profile &> /dev/null
```

Fallback: GitHub raw

```sh
export url='https://raw.githubusercontent.com/zhemed/ShellCrash-Rs/main' && bash -c "$(curl -kfsSl $url/install.sh)" && . /etc/profile &> /dev/null
```

- Install directory: `/usr/share/ShellCrash` (override with `CRASHDIR`)
- Command alias: `sc` by default (override with `my_alias`)

## Usage

```sh
crash                          # interactive menu
crash -s start|stop|restart    # service control
crash -i                       # initialize runtime directory (idempotent)
crash -u                       # uninstall
crash -h                       # help
```

## Autostart

The platform init calls:

```sh
"$CRASHDIR"/start.sh start
```

See [docs/autostart.md](docs/autostart.md).

## Build

```sh
cargo test
tools/build.sh   # cross-compile aarch64-unknown-linux-musl -> dist/crash
tools/pack.sh    # build runtime package ShellCrash-Rs.tar.gz
```

See [docs/dev.md](docs/dev.md) and [docs/architecture.md](docs/architecture.md).

## License

GPLv3, see [LICENSE.txt](LICENSE.txt).
