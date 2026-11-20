# Ara

自研 P2P 虚拟局域网工具：把分布在不同 NAT 后的设备组成同一个三层内网（任意协议互访、传文件、局域网游戏）。Rust 实现，Windows / Linux。M1/M2 为 CLI；M3 起 Windows 提供 GUI，Linux 保持 CLI。

数据面 WireGuard 加密，路径优先级：**UDP 直连/打洞（IPv6 优先）→ TCP 直连 → peer 一跳中继 → 服务器中继兜底**。一台 1~3M 带宽的小设备只做控制面（信令 + STUN + 打洞协调）+ 中继兜底，数据面尽量直连。

## 架构

```
小服务器（ara-server）          客户端（ara）
  ├─ WebSocket 信令              ├─ TUN 虚拟网卡（wintun / /dev/net/tun）
  ├─ STUN（NAT 映射探测）        ├─ boringtun（每 peer 一条 WireGuard 隧道）
  └─ 虚拟 IP 分配 / 在线管理     └─ 打洞：向对方全部候选地址发 WG 握手
```

- 虚拟网段 `10.99.0.0/24`，按注册顺序分配，按公钥找回原 IP；单房间硬上限 8。
- 入网模型（M1/M2）：网络名 + 共享密钥；M3 改为房间短码 + 房间密码 + 服务端验证文件（见 `docs/m3-plan.md`）。
- 设备本地生成 WireGuard 密钥对；ID 即公钥。
- 单 UDP socket 共用 STUN 与 WireGuard（默认端口 23947），STUN 反射地址即 WG 真实映射。
- 保活 25s；信令断线 1~30s 指数退避重连；心跳 15s，服务器 45s 判离线。

## 构建

```sh
cargo build --release --locked --workspace  # Windows
# Linux: cargo build --release --locked -p ara -p ara-server
```

产物包含客户端 `ara`、服务端 `ara-server` 和 Windows 桌面端 `ara-gui.exe`。创建虚拟网卡需要 Windows 管理员权限或 Linux root。安装步骤见 [打包说明](docs/packaging.md)。

## 快速开始

在信令服务器的同一工作目录生成验证文件并启动 WSS。将 `vpn.example.com` 换成客户端实际访问的域名或 IP，放行 TCP 和 UDP 23947。

```sh
./ara-server gen-access --server vpn.example.com:23947 > access.json.client
./ara-server --port 23947 --tls --tls-host vpn.example.com
```

通过可信渠道把 `access.json.client` 交给成员。它包含访问令牌和固定证书。Windows GUI 中导入验证文件，连接服务器后创建或加入房间。CLI 以管理员或 root 启动，创建者公布生成的房号并单独分享房间密码。

```sh
ara up --access access.json.client --create --password '<房间密码>'
ara up --access access.json.client --room '<房间号>' --password '<房间密码>'
```

信令使用明文 WebSocket 的旧配置仅用于可信的隔离网络。离线直连用 `ara ip-connect --help` 查看参数。可用 `--port` 固定本地 UDP 端口，启动后会输出实际端口；对端还需知道可达的 IP，经过 NAT 时可能需要端口映射。

升级内置文件收发时先升级接收方。新版保留已有同名文件。旧版留下的部分文件仍在原位置，请改名后重发。接收目录所在文件系统须支持硬链接。

## 测试

```sh
cargo test --workspace --locked --no-fail-fast
```

集成测试验证网络路径和 CLI 文件传输。真实 TUN 验收命令与当前失败用例见 [全量验收报告](docs/validation-2026-11-21.md)。M3 方案见 [`docs/m3-plan.md`](docs/m3-plan.md)，GUI 规范见 [`docs/ui-guidelines.md`](docs/ui-guidelines.md)。

## 范围与限制

- 已实现（M1/M2）：注册 / 稳定虚拟 IP / STUN / IPv6 与 LAN 直连 / 锥型 NAT 打洞 / 对称 NAT 端口预测 / TCP 直连 / peer 一跳中继 / 服务器中继兜底 / 背压不死锁 / 发布安装脚本。
- M3：房间短码与验证文件、Windows GUI、内置文件传输、WSS 与身份挑战。
- 限制：仅 L3，无二层广播发现；双对称 NAT 且无 IPv6 时可能退中继；macOS 暂不支持。
