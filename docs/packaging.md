# 发布和安装

产物在 `target/dist/`（已被 `.gitignore` 忽略，不进仓库）。Windows 客户端内嵌官方 wintun.dll，首启自动释放到 exe 同目录；包里另附一份供离线排错。

## 构建

```sh
bash scripts/build-release.sh                 # Windows：GUI、CLI 与服务端；Linux：CLI 与服务端
bash scripts/build-release.sh --musl          # Linux musl：静态客户端和服务端
```

产物命名：`ara-<target>.tar.gz`，解压后固定为 `ara/` 目录（含二进制、`ara.toml.example`、README）。

### Windows x64 安装器

Windows 发布包构建完毕后，在 PowerShell 里用 Inno Setup 编译安装器。`-dVCRuntime` 指向 Visual Studio C++ Build Tools 下的 `VC\Redist\MSVC\<版本>\x64\Microsoft.VC143.CRT\vcruntime140.dll`。 [Inno Setup 下载](https://jrsoftware.org/inno-setup/downloads)

```powershell
ISCC.exe '-dVCRuntime=C:\path\to\vcruntime140.dll' scripts\installer.iss
```

编译器目录的 `Languages` 下有 `ChineseSimplified.isl` 时，安装器也会提供简体中文。 [Inno Setup 翻译文件](https://jrsoftware.org/inno-setup/translations)

把 `target/dist/Ara-Setup-x64.exe` 发给 Windows x64 用户。双击即可选择安装目录，一次装好 GUI、CLI、服务端程序和所需的 Wintun、Visual C++ 运行库。安装过程可以离线完成。Wintun 虚拟网卡在 Ara 首次使用网卡功能时创建，此时 Windows 会提示授予管理员权限。

安装完成后，从开始菜单打开「Ara」，再导入你收到的服务器验证 JSON。安装器保留已有的 `ara.toml`。

## 安装（离线优先，不依赖装 Rust）

```sh
# Linux / WSL：把 dist 目录或 tar 包传给脚本
ARA_PREFIX=~/ara-bin bash scripts/install.sh target/dist/ara
ARA_PREFIX=~/ara-bin bash scripts/install.sh --server target/dist/ara-x86_64-unknown-linux-musl.tar.gz

# Windows PowerShell：装到用户目录，无需管理员；网卡功能才需要管理员
powershell -File scripts/install.ps1 -Source target\dist\ara
```

`install.sh` 无参数时从 `${ARA_MIRROR}/<ARA_ASSET>` 下载，默认镜像为 ghfast.top 代理 GitHub Releases，`install.ps1` 同理（`-Mirror`）。镜像与 asset 名都可用环境变量/参数覆盖；**当前仓库尚未发布 Release assets**，联网安装需先把产物托管到可达地址并设 `ARA_MIRROR`。

## 验证

```sh
ara --help                                    # clap 帮助，证明二进制可运行
bash -n scripts/build-release.sh scripts/install.sh
ARA_PREFIX=/tmp/ara-test bash scripts/install.sh target/dist/ara && /tmp/ara-test/ara --help
```

安装脚本不写 DNS、不改路由、不动防火墙；只复制二进制和配置样例。Windows 安装后可打开 `ara-gui.exe` 并导入验证文件。服务端包内的 `ara-server.exe` 可单独部署。Linux 安装脚本默认安装客户端，`--server` 安装服务端。WSS 启动及加入步骤见 [快速开始](https://github.com/srf-27/Ara#快速开始)。

## 已知限制

- 预编译二进制未发布到线上；联网安装路径只有下载+解压逻辑，未做外网连通验证。
- 未做服务化（systemd / Windows 服务）与自动升级，需要时再加。
