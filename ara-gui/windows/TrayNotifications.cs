using System;
using System.Collections.Generic;
using System.Drawing;
using System.Linq;
using System.Runtime.InteropServices;

namespace Ara.Desktop;

internal sealed class TrayNotifications : IDisposable
{
    private const uint TrayId = 1;
    private const uint Add = 0, Modify = 1, Delete = 2, SetVersion = 4;
    private const uint Message = 1, Image = 2, Tip = 4, Info = 16, RealTime = 64;
    private const uint BalloonHide = 0x403, BalloonTimeout = 0x404, BalloonClicked = 0x405;
    private readonly Icon icon = Icon.ExtractAssociatedIcon(Environment.ProcessPath!) ?? (Icon)SystemIcons.Application.Clone();
    private readonly Dictionary<uint, ulong> requests = new();
    private uint nextId = TrayId;
    private string tooltip;

    internal event Action<ulong?>? Invoked;

    internal TrayNotifications(string tooltip)
    {
        this.tooltip = tooltip;
        AddIcon(TrayId);
        App.Desktop.ShellMessage += OnMessage;
    }

    private void OnMessage(uint message, nuint wParam, nint lParam)
    {
        if (message == DesktopWindow.TaskbarCreated) {
            AddIcon(TrayId);
            return;
        }
        var id = (uint)wParam;
        switch ((uint)lParam) {
            case BalloonClicked:
                if (requests.TryGetValue(id, out var request)) Invoked?.Invoke(request);
                RemoveIcon(id);
                break;
            case BalloonHide:
            case BalloonTimeout:
                if (id != TrayId) RemoveIcon(id);
                break;
            case 0x0203: // WM_LBUTTONDBLCLK
            case 0x0400: // NIN_SELECT
            case 0x0401: // NIN_KEYSELECT
                Invoked?.Invoke(requests.TryGetValue(id, out var current) ? current : null);
                break;
        }
    }

    internal void SetTooltip(string text)
    {
        tooltip = text;
        var data = Data(TrayId);
        data.Flags = Tip;
        Shell_NotifyIconW(Modify, ref data);
    }

    internal void Show(ulong request, string title, string body)
    {
        // The shell returns the icon ID with the click, even when banners overlap.
        var id = ++nextId;
        if (!AddIcon(id)) return;
        requests[id] = request;
        var data = Data(id);
        data.Flags = Info | RealTime;
        data.InfoTitle = Limit(title, 63);
        data.InfoText = Limit(body, 255);
        data.InfoFlags = 0x1 | 0x10 | 0x80; // Information, no Shell sound, respect quiet time.
        if (!Shell_NotifyIconW(Modify, ref data)) RemoveIcon(id);
    }

    internal void Retain(ICollection<ulong> ids)
    {
        foreach (var id in requests.Where(item => !ids.Contains(item.Value)).Select(item => item.Key).ToArray()) {
            RemoveIcon(id);
            requests.Remove(id);
        }
    }

    private bool AddIcon(uint id)
    {
        var data = Data(id);
        data.Flags = Message | Image | Tip;
        if (!Shell_NotifyIconW(Add, ref data)) return false;
        data.Version = 3;
        Shell_NotifyIconW(SetVersion, ref data);
        return true;
    }

    private void RemoveIcon(uint id)
    {
        var data = Data(id);
        Shell_NotifyIconW(Delete, ref data);
    }

    private NotifyIconData Data(uint id) => new() {
        Size = (uint)Marshal.SizeOf<NotifyIconData>(), Hwnd = App.Handle, Id = id,
        Callback = DesktopWindow.TrayMessage, Icon = icon.Handle,
        Tooltip = Limit(tooltip, 127), InfoText = "", InfoTitle = "",
    };

    private static string Limit(string value, int length)
    {
        if (value.Length <= length) return value;
        return value[..(char.IsHighSurrogate(value[length - 1]) ? length - 1 : length)];
    }

    public void Dispose()
    {
        App.Desktop.ShellMessage -= OnMessage;
        foreach (var id in requests.Keys) RemoveIcon(id);
        RemoveIcon(TrayId);
        icon.Dispose();
    }

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private struct NotifyIconData
    {
        internal uint Size;
        internal nint Hwnd;
        internal uint Id, Flags, Callback;
        internal nint Icon;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] internal string Tooltip;
        internal uint State, StateMask;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 256)] internal string InfoText;
        internal uint Version;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 64)] internal string InfoTitle;
        internal uint InfoFlags;
        internal Guid Guid;
        internal nint BalloonIcon;
    }

    [DllImport("shell32.dll", CharSet = CharSet.Unicode, ExactSpelling = true)]
    private static extern bool Shell_NotifyIconW(uint message, ref NotifyIconData data);
}
