# Ara

自研 P2P 虚拟局域网工具：把分布在不同 NAT 后的设备组成同一个三层内网（任意协议互访、传文件、局域网游戏）。Rust 实现，Windows / Linux。M1/M2 为 CLI；M3 起 Windows 提供 GUI，Linux 保持 CLI。

数据面 WireGuard 加密，路径优先级：**UDP 直连/打洞（IPv6 优先）→ TCP 直连 → peer 一跳中继 → 服务器中继兜底**。一台 1~3M 带宽的小设备只做控制面（信令 + STUN + 打洞协调）+ 中继兜底，数据面尽量直连。

## 下载

### Server（信令服务端）

**Linux x64**（[Linux 压缩包](https://github.com/srf-27/Ara/releases/latest/download/ara-x86_64-unknown-linux-musl.tar.gz)）

```sh
curl -fLO https://github.com/srf-27/Ara/releases/latest/download/ara-x86_64-unknown-linux-musl.tar.gz &&
tar -xzf ara-x86_64-unknown-linux-musl.tar.gz &&
./ara/ara-server --help
```

**Windows x64 PowerShell**（[Windows 便携包](https://github.com/srf-27/Ara/releases/latest/download/ara-x86_64-pc-windows-msvc.tar.gz)）

```powershell
curl.exe -fLO https://github.com/srf-27/Ara/releases/latest/download/ara-x86_64-pc-windows-msvc.tar.gz
tar.exe -xzf ara-x86_64-pc-windows-msvc.tar.gz
.\ara\ara-server.exe --help
```

### Client（命令行客户端）

**Linux x64**（[Linux 压缩包](https://github.com/srf-27/Ara/releases/latest/download/ara-x86_64-unknown-linux-musl.tar.gz)）

```sh
curl -fLO https://github.com/srf-27/Ara/releases/latest/download/ara-x86_64-unknown-linux-musl.tar.gz &&
tar -xzf ara-x86_64-unknown-linux-musl.tar.gz &&
./ara/ara --help
```

**Windows x64 PowerShell**（[Windows 便携包](https://github.com/srf-27/Ara/releases/latest/download/ara-x86_64-pc-windows-msvc.tar.gz)）

```powershell
curl.exe -fLO https://github.com/srf-27/Ara/releases/latest/download/ara-x86_64-pc-windows-msvc.tar.gz
tar.exe -xzf ara-x86_64-pc-windows-msvc.tar.gz
.\ara\ara.exe --help
```

Windows 请保留与 `ara.exe` 同目录的 `wintun.dll`。查看房间可以用普通权限。创建虚拟网卡时，Windows 需要管理员权限，Linux 需要 root 权限。

### GUI（Windows 桌面客户端）

Windows 10 2004 及更新版本的 x64 用户可下载 [Ara-Setup-x64.exe](https://github.com/srf-27/Ara/releases/latest/download/Ara-Setup-x64.exe)，或在 PowerShell 中执行以下命令。安装后从开始菜单打开「Ara」。安装器也包含 CLI 和服务端程序。

```powershell
curl.exe -fLO https://github.com/srf-27/Ara/releases/latest/download/Ara-Setup-x64.exe
Start-Process -FilePath .\Ara-Setup-x64.exe -Wait
```

便携使用时，按上面的 Windows 便携包命令下载并完整解压，然后在 PowerShell 运行 `.\ara\ara-gui.exe`。

[最新发行版](https://github.com/srf-27/Ara/releases/latest) 提供源码归档。

## 架构

```
小服务器（ara-server）          客户端（ara）
  ├─ WebSocket 信令              ├─ TUN 虚拟网卡（wintun / /dev/net/tun）
  ├─ STUN（NAT 映射探测）        ├─ boringtun（每 peer 一条 WireGuard 隧道）
  └─ 虚拟 IP 分配 / 在线管理     └─ 打洞：向对方全部候选地址发 WG 握手
```

- 虚拟网段 `10.99.0.0/24`，按注册顺序分配；房间存续期间可按公钥找回原 IP。单房间硬上限 8。
- 入网模型（M1/M2）：网络名 + 共享密钥；M3 改为房间短码 + 房间密码 + 服务端验证文件（见 `docs/m3-plan.md`）。
- 设备本地生成 WireGuard 密钥对；ID 即公钥。
- 单 UDP socket 共用 STUN 与 WireGuard（默认端口 23947），STUN 反射地址即 WG 真实映射。
- 保活 25s；信令断线 1~30s 指数退避重连；心跳 15s，服务器 45s 判离线。

## 构建

- Linux 构建 CLI 和服务端使用 `cargo build --release --locked -p ara -p ara-server`。
- Windows 构建 GUI、CLI 和服务端使用 `pwsh -File scripts/build-windows.ps1`。工具链与 Inno Setup 安装器选项见 [打包说明](docs/packaging.md)。

## 快速开始

在信令服务器的同一工作目录生成验证文件并启动 WSS。将 `vpn.example.com` 换成客户端实际访问的域名或 IP，放行 TCP 和 UDP 23947。

```sh
./ara-server gen-access --server vpn.example.com:23947
./ara-server --port 23947 --tls --tls-host vpn.example.com
```

通过可信渠道把生成的 `access-file.json` 交给成员。它包含访问令牌和固定证书。服务端的 `access.json` 和密钥留在服务端。Windows GUI 可在启动时选择「浏览房间」，选择「服务器验证文件」后点击「连接并查看房间」。在大厅更换配置时，进入「服务器设置」并点击「应用服务器设置」。退出当前房间后才能创建或加入另一间。CLI 以管理员或 root 启动房间会话。创建者公布生成的房号并单独分享房间密码。

```sh
ara up --access access-file.json --create --password '<房间密码>'
ara up --access access-file.json --room '<房间号>' --password '<房间密码>'
```

### 局域网与离线直连

房间列表只由信令服务器提供，同一局域网的客户端也通过信令服务器建房和入房。局域网内可运行一份 `ara-server`，两台客户端通过它发现房间，并在可达时直接传输。现有 `--no-stun` 只关闭服务端的 STUN 地址探测。

没有可用的信令服务器时，从 GUI 打开「离线直连」，或用 `ara ip-connect --help` 查看命令。两端手动交换可达的局域网地址、UDP 端口和设备公钥，并分别设置不同的虚拟 IP 地址。用 `--port` 可固定 CLI 的本地 UDP 端口，启动后也会输出实际端口。

最后一位成员离开、被踢出或被判定离线后，服务器立即删除房间号及其虚拟 IP 分配。服务器每次启动时清空旧房间快照，包括升级前留下的房间。重启后需要重新建房。

升级内置文件收发时先升级接收方。新版保留已有同名文件。旧版留下的部分文件仍在原位置，请改名后重发。接收目录所在文件系统须支持硬链接。

## 源码导航

- [客户端命令行](ara/src/cli/mod.rs) 负责参数和命令入口，[信令与离线直连](ara/src/client/mod.rs) 负责会话，[数据面](ara/src/engine/mod.rs) 处理网络包和传输路径，[文件收发](ara/src/transfer/mod.rs) 维护传输协议与落盘。
- [Windows 桌面界面](ara-gui/windows/README.md) 使用 WinUI 3，通过 [Rust 桥接](ara-gui/src/app/bridge.rs) 驱动 [桌面端会话](ara-gui/src/app/mod.rs)。
- [服务端房间状态](ara-server/src/state/mod.rs) 负责成员、权限与空房清理，[运行时](ara-server/src/runtime/mod.rs) 处理信令和中继，[快照](ara-server/src/snapshot.rs) 供管理命令查看房间分配。

## 测试

```sh
cargo test --workspace --locked --no-fail-fast
```

集成测试验证网络路径和 CLI 文件传输。真实 TUN 验收命令与当前失败用例见 [全量验收报告](docs/validation-2026-11-21.md)。M3 方案见 [`docs/m3-plan.md`](docs/m3-plan.md)，GUI 规范见 [`docs/ui-guidelines.md`](docs/ui-guidelines.md)。

## 范围与限制

- 已实现（M1/M2）：注册 / 稳定虚拟 IP / STUN / IPv6 与 LAN 直连 / 锥型 NAT 打洞 / 对称 NAT 端口预测 / TCP 直连 / peer 一跳中继 / 服务器中继兜底 / 背压不死锁 / 发布安装脚本。
- M3：房间短码与验证文件、Windows GUI、内置文件传输、WSS 与身份挑战。
- 限制：仅 L3，无二层广播发现；双对称 NAT 且无 IPv6 时可能退中继；macOS 暂不支持。
