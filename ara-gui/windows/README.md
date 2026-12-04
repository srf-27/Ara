# Ara Windows XAML 客户端

Windows 前端使用 WinUI 3，Rust 子进程负责服务器验证、会话、虚拟网卡及文件传输。启动发布目录中的 ara-gui.exe 会打开 Ara.Desktop.exe。界面通过重定向的标准输入和标准输出向同目录的 ara-backend.exe 提交 JSON 命令并读取状态。退出 Ara 会结束会话。最小化或隐藏到通知区域时，接收监听继续运行，收件请求可在传输页查看。

## DevToys 源码来源

上游为 [DevToys 1.0.14.0](https://github.com/DevToys-app/DevToys/tree/3ad0ff2d96f93db167a2c2a0b3b669db389a248a)，固定提交为 3ad0ff2d96f93db167a2c2a0b3b669db389a248a。

- Controls/ExpandableSettingControl.xaml 及其代码后置来自上游 src/dev/impl/DevToys/UI/Controls 中的同名文件。
- Controls/ExpandableSettingHeaderControl.xaml 及其代码后置来自上游同目录的同名文件，包含图标、标题、说明、右侧操作列与 CompactState 响应式换行。
- Converters/NullToBooleanConverter.cs 来自上游 UI/Converters 中的同名文件。
- MainPage.xaml 的 NavigationView、视觉状态、内容 Grid、标题与 Frame 结构改自上游 Views/MainPage.xaml。工具目录、搜索与 DevToys ViewModel 绑定已替换为 Ara 页面与事件。

控件的移植修改包括命名空间 DevToys → Ara.Desktop、Windows.UI.Xaml → Microsoft.UI.Xaml。原 UWP 窗口宿主改为 WinUI 3 桌面 Window。自定义标题栏容纳导航开关和应用标识，窗口控制按钮与标题栏系统交互由 Windows 提供。窗口使用 Mica、ContentDialog、TextBox、PasswordBox 和 NavigationView。许可证随源码和发布包保存在 LICENSE.DevToys.txt。

## 构建

需要 Windows x64、Rust MSVC 工具链、.NET 8 SDK 和 Windows 10 SDK 19041 或更新版本。

从仓库根目录运行 pwsh -File scripts/build-windows.ps1。脚本构建 Rust 工作区并将自包含的 .NET 与 Windows App SDK 运行库发布到 target/dist/ara。

最低运行系统为 Windows 10 2004。此限制来自所选 Windows App SDK 与 .NET Windows 目标框架。

## 语言和日志

Ara 随包提供英文和简体中文。设置中的语言选择和收件提示音音量保存在当前用户的 `%APPDATA%\Ara`。要添加语言，从设置复制英文模板，在 `%APPDATA%\Ara\Languages` 中将副本另存为自定义名称的 UTF-8 JSON。保留资源键和 `{0}` 等位置参数，重新进入设置即可选择。缺少的资源使用英文。

会话日志在生成时使用当前界面语言。另存为会导出打开对话框时的完整快照，包含时间、级别、原始文件名和底层诊断。对话框每次从实际运行的 Ara.Desktop.exe 所在目录打开。
