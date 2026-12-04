using System;
using System.Diagnostics;
using System.IO;
using System.Security.Principal;
using System.Threading;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Media;

namespace Ara.Desktop;

public partial class App : Microsoft.UI.Xaml.Application
{
    private Mutex? instance;
    internal static Window MainWindow { get; private set; } = null!;
    internal static DesktopWindow Desktop { get; private set; } = null!;
    internal static bool IsAdmin => new WindowsPrincipal(WindowsIdentity.GetCurrent())
        .IsInRole(WindowsBuiltInRole.Administrator);
    internal static nint Handle => WinRT.Interop.WindowNative.GetWindowHandle(MainWindow);

    public App()
    {
        InitializeComponent();
        UnhandledException += (_, args) => {
            File.WriteAllText(Path.Combine(Path.GetTempPath(), "ara-desktop-error.log"), args.Message + Environment.NewLine + args.Exception);
        };
    }

    protected override void OnLaunched(LaunchActivatedEventArgs args)
    {
        var directory = AppContext.BaseDirectory.TrimEnd(Path.DirectorySeparatorChar).ToUpperInvariant();
        var pathId = Convert.ToHexString(System.Security.Cryptography.SHA256.HashData(System.Text.Encoding.UTF8.GetBytes(directory)));
        instance = new Mutex(true, $"Local\\Ara.Xaml.Desktop.{pathId}", out var first);
        if (!first) {
            if (!Array.Exists(Environment.GetCommandLineArgs(), arg => arg == "--elevated-restart")) { Exit(); return; }
            try { if (!instance.WaitOne(5000)) { Exit(); return; } }
            catch (AbandonedMutexException) { }
        }
        MainWindow = new Window { Title = "Ara", SystemBackdrop = new MicaBackdrop() };
        Desktop = new DesktopWindow(MainWindow);
        var icon = Path.Combine(AppContext.BaseDirectory, "ara.ico");
        if (File.Exists(icon)) MainWindow.AppWindow.SetIcon(icon);
        var page = new MainPage();
        MainWindow.Content = page;
        page.AttachTitleBar(icon);
        Desktop.Place();
        MainWindow.Activate();
    }

    internal static void RestartElevated()
    {
        try {
            Process.Start(new ProcessStartInfo(Environment.ProcessPath!) {
                UseShellExecute = true, Verb = "runas", Arguments = "--elevated-restart",
            });
        } catch (System.ComponentModel.Win32Exception error) {
            ((MainPage)MainWindow.Content).ElevationFailed(error.Message);
            return;
        }
        ((MainPage)MainWindow.Content).Shutdown();
    }
}
