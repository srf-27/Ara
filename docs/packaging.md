# 发布和安装

产物在 `target/dist/`（已被 `.gitignore` 忽略，不进仓库）。Windows 客户端内嵌官方 wintun.dll，首启自动释放到 exe 同目录；包里另附一份供离线排错。

## 构建

Windows XAML 客户端需要 .NET 8 SDK、Rust MSVC 工具链以及 Windows SDK。最低运行系统为 Windows 10 2004。发布目录携带 .NET 和 Windows App SDK 运行库，离线安装包含这些文件。

```powershell
pwsh -File scripts/build-windows.ps1
```

发布目录中的 ara-gui.exe 启动 Ara.Desktop.exe，后者使用 ara-backend.exe 运行 Rust 会话。整个 ara 目录需一起分发。上游 DevToys 控件的 MIT 许可证保存在 LICENSE.DevToys.txt。

```sh
bash scripts/build-release.sh                 # Windows：GUI、CLI 与服务端；Linux：CLI 与服务端
bash scripts/build-release.sh --musl          # Linux musl：静态客户端和服务端
```

产物命名：`ara-<target>.tar.gz`，解压后固定为 `ara/` 目录（含二进制、`ara.toml.example`、README）。

### Windows x64 安装器

在发布命令中指定 Inno Setup 编译器和 Visual C++ 运行库。运行库位于 Visual Studio C++ Build Tools 下的 `VC\Redist\MSVC\<版本>\x64\Microsoft.VC143.CRT\vcruntime140.dll`。 [Inno Setup 下载](https://jrsoftware.org/inno-setup/downloads)

```powershell
pwsh -File scripts/build-windows.ps1 -InnoCompiler ISCC.exe -VCRuntime 'C:\path\to\vcruntime140.dll'
```

编译器目录的 `Languages` 下有 `ChineseSimplified.isl` 时，安装器也会提供简体中文。 [Inno Setup 翻译文件](https://jrsoftware.org/inno-setup/translations)

把 `target/dist/Ara-Setup-x64.exe` 发给 Windows x64 用户。双击即可选择安装目录，一次装好 GUI、CLI、服务端程序和所需的 Wintun、Visual C++ 运行库。安装过程可以离线完成。Wintun 虚拟网卡在 Ara 首次使用网卡功能时创建，此时 Windows 会提示授予管理员权限。

安装完成后，从开始菜单打开「Ara」，再导入服务器验证 JSON。再次打开同版本安装器会显示已安装的版本、目录和卸载选项。较新版可覆盖升级。使用旧版 0.2.0 的用户可下载并运行 0.2.1 安装器，升级后即可使用内置更新检查。升级和修复沿用当前用户已登记的目录与 AppId `srf-27.Ara`，保留 `ara.toml`、设备密钥和每用户偏好。已为所有用户安装的副本应使用原安装器升级。便携包解压后在 `ara` 目录运行 `ara-gui.exe`。

从 Windows「已安装的应用」卸载 Ara。卸载器先请求安装目录中的 Ara 正常退出，再依据 Inno Setup 的安装记录清理部署的文件、开始菜单快捷方式和安装注册表记录。普通卸载会删除具有 Ara 归属标记的 `%APPDATA%\Ara\desktop-settings.json`。选择「清除本机配置和设备身份」会同时删除安装目录下的 `ara.toml` 和默认 `%APPDATA%\Ara\identity.key`。重装后 Ara 会生成新的设备公钥。无人值守卸载可用 `/VERYSILENT`，同时指定 `/CLEARLOCALDATA` 才会清除这两项。

发送源文件、收件、断点续传数据、日志、验证文件和自定义语言包保留原位，包括用户保存到安装根目录的日志。旧版留下的昵称、验证文件路径指针和 CLI 共用的房间快照保留在用户资料目录。「已安装的应用」启动的卸载器会写入详细日志，清理失败时可查到路径和 Windows 错误。

### GitHub 版本更新

Windows 桌面端启动后查询 GitHub 最新的稳定发行版。确认「下载并安装」后，Ara 核对安装器与发布资产的 SHA-256、文件大小及版本，再启动正常安装向导。便携版通过发布页获取新便携包。

发布时将 Windows 桌面项目的 `Version` 设置为新版本，使用对应的 `vX.Y.Z` 标签发布稳定版，并上传同版本的 `Ara-Setup-x64.exe`。需要提醒用户备份、说明文件格式变化或限制直接升级时，额外上传 UTF-8 格式的 `ara-update.json`，例如：

```json
{
  "minimumVersion": "0.2.1",
  "warning": "此次升级会迁移本地数据。请先备份配置和接收目录。"
}
```

两个字段都可省略。`minimumVersion` 是允许运行此安装器的最低来源版本，低于该版本时桌面端只提供发布说明入口。`warning` 会在安装前显示。可用版本更换主版本号，或从一个 `0.x` 次版本跨到另一个时，桌面端也会主动提示检查兼容性和备份文件。

## 安装（离线优先，不依赖装 Rust）

```sh
# Linux / WSL：把 dist 目录或 tar 包传给脚本
ARA_PREFIX=~/ara-bin bash scripts/install.sh target/dist/ara
ARA_PREFIX=~/ara-bin bash scripts/install.sh --server target/dist/ara-x86_64-unknown-linux-musl.tar.gz

# Windows PowerShell：装到用户目录，无需管理员；网卡功能才需要管理员
powershell -File scripts/install.ps1 -Source target\dist\Ara-Setup-x64.exe
```

`install.sh` 无参数时从 `${ARA_MIRROR}/<ARA_ASSET>` 下载，默认镜像为 ghfast.top 代理 GitHub Releases，`install.ps1` 同理（`-Mirror`）。也可以从 [GitHub Releases](https://github.com/srf-27/Ara/releases/latest) 直接下载，再将本地文件路径传给安装脚本。

## 验证

```sh
ara --help                                    # clap 帮助，证明二进制可运行
bash -n scripts/build-release.sh scripts/install.sh
ARA_PREFIX=/tmp/ara-test bash scripts/install.sh target/dist/ara && /tmp/ara-test/ara --help
```

安装脚本不写 DNS、不改路由、不动防火墙；只复制二进制和配置样例。Windows 安装后可打开 `ara-gui.exe` 并导入验证文件。服务端包内的 `ara-server.exe` 可单独部署。Linux 安装脚本默认安装客户端，`--server` 安装服务端。WSS 启动及加入步骤见 [快速开始](https://github.com/srf-27/Ara#快速开始)。

## 已知限制

- 未做服务化（systemd / Windows 服务）。
