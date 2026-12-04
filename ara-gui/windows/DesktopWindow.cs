using System;
using System.Runtime.InteropServices;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Windows.Graphics;

namespace Ara.Desktop;

internal sealed class DesktopWindow
{
    internal const uint ShutdownMessage = 0x8417;
    internal const uint TrayMessage = 0x8418;
    private readonly nint hwnd;
    private readonly Window window;
    private readonly Subclass callback;
    private bool dragging;

    internal event Action? ExitRequested;
    internal event Action<uint, nuint, nint>? ShellMessage;
    internal static uint TaskbarCreated { get; } = RegisterWindowMessageW("TaskbarCreated");
    internal bool IsForeground => GetForegroundWindow() == hwnd;

    internal DesktopWindow(Window window)
    {
        this.window = window;
        hwnd = WinRT.Interop.WindowNative.GetWindowHandle(window);
        callback = WindowMessage;
        if (!SetWindowSubclass(hwnd, callback, 1, 0))
            throw new System.ComponentModel.Win32Exception();
        foreach (var message in new[] { ShutdownMessage, TrayMessage, TaskbarCreated })
            ChangeWindowMessageFilterEx(hwnd, message, 1, 0);
    }

    internal void Place()
    {
        var area = WorkArea(MonitorFromWindow(hwnd, 2));
        var size = OuterSize(1160, 800, GetDpiForWindow(hwnd));
        var width = Math.Min(size.Width, area.Width);
        var height = Math.Min(size.Height, area.Height);
        window.AppWindow.MoveAndResize(new RectInt32(
            area.Left + (area.Width - width) / 2, area.Top + (area.Height - height) / 2, width, height));
    }

    internal void Restore()
    {
        window.AppWindow.Show();
        if (window.AppWindow.Presenter is OverlappedPresenter { State: OverlappedPresenterState.Minimized } presenter)
            presenter.Restore();
        window.Activate();
        SetForegroundWindow(hwnd);
    }

    private nint WindowMessage(nint handle, uint message, nuint wParam, nint lParam, nuint id, nuint data)
    {
        switch (message) {
            case ShutdownMessage:
                window.DispatcherQueue.TryEnqueue(() => ExitRequested?.Invoke());
                return 0;
            case TrayMessage:
                ShellMessage?.Invoke(message, wParam, lParam);
                return 0;
            case 0x0024: // WM_GETMINMAXINFO
                var result = DefSubclassProc(handle, message, wParam, lParam);
                var limits = Marshal.PtrToStructure<MinMaxInfo>(lParam);
                var area = WorkArea(MonitorFromWindow(hwnd, 2));
                var minimum = OuterSize(640, 400, GetDpiForWindow(hwnd));
                limits.MinTrack = new Point(Math.Min(minimum.Width, area.Width), Math.Min(minimum.Height, area.Height));
                Marshal.StructureToPtr(limits, lParam, false);
                return result;
            case 0x0231: // WM_ENTERSIZEMOVE
                dragging = true;
                break;
            case 0x0232: // WM_EXITSIZEMOVE
                dragging = false;
                window.DispatcherQueue.TryEnqueue(ClampRestoredWindow);
                break;
            case 0x02E0: // WM_DPICHANGED
                if (!IsZoomed(hwnd) && !IsIconic(hwnd)) {
                    var suggested = Marshal.PtrToStructure<Rect>(lParam);
                    var target = WorkArea(MonitorFromRect(ref suggested, 2));
                    var constrained = Fit(suggested, target, !dragging);
                    Marshal.StructureToPtr(constrained, lParam, false);
                }
                break;
            case 0x007E: // WM_DISPLAYCHANGE
            case 0x001A when wParam == 47: // SPI_SETWORKAREA
                window.DispatcherQueue.TryEnqueue(ClampRestoredWindow);
                break;
            case 0x0082: // WM_NCDESTROY
                RemoveWindowSubclass(hwnd, callback, id);
                break;
            default:
                if (message == TaskbarCreated) ShellMessage?.Invoke(message, wParam, lParam);
                break;
        }
        return DefSubclassProc(handle, message, wParam, lParam);
    }

    private void ClampRestoredWindow()
    {
        if (dragging || IsZoomed(hwnd) || IsIconic(hwnd) || !GetWindowRect(hwnd, out var current)) return;
        var fit = Fit(current, WorkArea(MonitorFromWindow(hwnd, 2)), true);
        if (!fit.Equals(current))
            window.AppWindow.MoveAndResize(new RectInt32(fit.Left, fit.Top, fit.Width, fit.Height));
    }

    private static Rect Fit(Rect window, Rect area, bool reposition)
    {
        var width = Math.Min(window.Width, area.Width);
        var height = Math.Min(window.Height, area.Height);
        var x = reposition ? Math.Clamp(window.Left, area.Left, area.Right - width) : window.Left;
        var y = reposition ? Math.Clamp(window.Top, area.Top, area.Bottom - height) : window.Top;
        return new Rect(x, y, x + width, y + height);
    }

    private SizeInt32 OuterSize(int width, int height, uint dpi)
    {
        if (dpi == 0) dpi = 96;
        var rect = new Rect(0, 0, (int)Math.Ceiling(width * dpi / 96.0), (int)Math.Ceiling(height * dpi / 96.0));
        if (window.ExtendsContentIntoTitleBar && !IsZoomed(hwnd) && !IsIconic(hwnd)
            && GetWindowRect(hwnd, out var outer) && GetClientRect(hwnd, out var client)
            && client.Width > 0 && client.Height > 0) {
            return new SizeInt32(rect.Width + outer.Width - client.Width, rect.Height + outer.Height - client.Height);
        }
        AdjustWindowRectExForDpi(ref rect, GetWindowLongW(hwnd, -16), false, GetWindowLongW(hwnd, -20), dpi);
        return new SizeInt32(rect.Width, rect.Height);
    }

    private static Rect WorkArea(nint monitor)
    {
        var info = new MonitorInfo { Size = (uint)Marshal.SizeOf<MonitorInfo>() };
        if (!GetMonitorInfoW(monitor, ref info)) throw new System.ComponentModel.Win32Exception();
        return info.Work;
    }

    [StructLayout(LayoutKind.Sequential)]
    private record struct Point(int X, int Y);

    [StructLayout(LayoutKind.Sequential)]
    private record struct Rect(int Left, int Top, int Right, int Bottom)
    {
        internal readonly int Width => Right - Left;
        internal readonly int Height => Bottom - Top;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct MonitorInfo { internal uint Size; internal Rect Monitor, Work; internal uint Flags; }
    [StructLayout(LayoutKind.Sequential)]
    private struct MinMaxInfo { internal Point Reserved, MaxSize, MaxPosition, MinTrack, MaxTrack; }

    private delegate nint Subclass(nint hwnd, uint message, nuint wParam, nint lParam, nuint id, nuint data);
    [DllImport("comctl32.dll")] private static extern bool SetWindowSubclass(nint hwnd, Subclass callback, nuint id, nuint data);
    [DllImport("comctl32.dll")] private static extern bool RemoveWindowSubclass(nint hwnd, Subclass callback, nuint id);
    [DllImport("comctl32.dll")] private static extern nint DefSubclassProc(nint hwnd, uint message, nuint wParam, nint lParam);
    [DllImport("user32.dll")] private static extern uint GetDpiForWindow(nint hwnd);
    [DllImport("user32.dll")] private static extern int GetWindowLongW(nint hwnd, int index);
    [DllImport("user32.dll")] private static extern bool AdjustWindowRectExForDpi(ref Rect rect, int style, bool menu, int exStyle, uint dpi);
    [DllImport("user32.dll")] private static extern nint MonitorFromWindow(nint hwnd, uint flags);
    [DllImport("user32.dll")] private static extern nint MonitorFromRect(ref Rect rect, uint flags);
    [DllImport("user32.dll")] private static extern bool GetMonitorInfoW(nint monitor, ref MonitorInfo info);
    [DllImport("user32.dll")] private static extern bool GetWindowRect(nint hwnd, out Rect rect);
    [DllImport("user32.dll")] private static extern bool GetClientRect(nint hwnd, out Rect rect);
    [DllImport("user32.dll")] private static extern bool IsZoomed(nint hwnd);
    [DllImport("user32.dll")] private static extern bool IsIconic(nint hwnd);
    [DllImport("user32.dll")] private static extern nint GetForegroundWindow();
    [DllImport("user32.dll")] private static extern bool SetForegroundWindow(nint hwnd);
    [DllImport("user32.dll", CharSet = CharSet.Unicode, ExactSpelling = true)] private static extern uint RegisterWindowMessageW(string name);
    [DllImport("user32.dll")] private static extern bool ChangeWindowMessageFilterEx(nint hwnd, uint message, uint action, nint info);
}
