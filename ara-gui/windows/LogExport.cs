using System;
using System.Globalization;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading.Tasks;

namespace Ara.Desktop;

internal static class LogExport
{
    internal static string DefaultName(string directory, DateTimeOffset now)
    {
        var stamp = now.ToString("yyyy-MM-dd_HH-mm-sszzz", CultureInfo.InvariantCulture).Replace(":", "");
        var stem = $"ara-session-{stamp}";
        var name = stem + ".log";
        for (var number = 2; Path.Exists(Path.Combine(directory, name)); number++)
            name = $"{stem}-{number}.log";
        return name;
    }

    internal static async Task Save(string path, string snapshot, bool overwrite)
    {
        var pending = Path.Combine(Path.GetDirectoryName(path)!, $".ara-log-{Guid.NewGuid():N}.tmp");
        try {
            await using (var output = new FileStream(pending, FileMode.CreateNew, FileAccess.Write, FileShare.None, 4096, true)) {
                await output.WriteAsync(Encoding.UTF8.GetBytes(snapshot));
                output.Flush(true);
            }
            File.Move(pending, path, overwrite);
        } catch (Exception error) {
            try { File.Delete(pending); }
            catch (Exception cleanup) { throw new IOException($"{error.Message}\n{cleanup.Message}", error); }
            throw;
        }
    }

    internal static (string Path, bool Overwrite)? Pick(nint owner, string directory, string logFilter, string textFilter)
    {
        var factory = Type.GetTypeFromCLSID(new Guid("C0B4E2F3-BA21-4773-8DBA-335EC946EB8B"), true)!;
        var dialog = (IFileDialog)Activator.CreateInstance(factory)!;
        var events = new SaveEvents();
        try {
            var iid = typeof(IShellItem).GUID;
            SHCreateItemFromParsingName(directory, 0, ref iid, out var folder);
            try { dialog.SetFolder(folder); }
            finally { Marshal.ReleaseComObject(folder); }
            dialog.SetOptions(0x2 | 0x8 | 0x40 | 0x800 | 0x8000 | 0x02000000);
            dialog.SetFileTypes(2, [new Filter(logFilter, "*.log"), new Filter(textFilter, "*.txt")]);
            dialog.SetDefaultExtension("log");
            dialog.SetFileName(DefaultName(directory, DateTimeOffset.Now));
            dialog.Advise(events, out var cookie);
            try {
                var result = dialog.Show(owner);
                if (result == unchecked((int)0x800704C7)) return null;
                Marshal.ThrowExceptionForHR(result);
                dialog.GetResult(out var file);
                try {
                    var path = FilePath(file);
                    return (path, string.Equals(path, events.OverwritePath, StringComparison.OrdinalIgnoreCase));
                } finally { Marshal.ReleaseComObject(file); }
            } finally { dialog.Unadvise(cookie); }
        } finally { Marshal.ReleaseComObject(dialog); }
    }

    private static string FilePath(IShellItem item)
    {
        item.GetDisplayName(0x80058000, out var name);
        try { return Marshal.PtrToStringUni(name)!; }
        finally { Marshal.FreeCoTaskMem(name); }
    }

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private readonly record struct Filter(
        [field: MarshalAs(UnmanagedType.LPWStr)] string Name,
        [field: MarshalAs(UnmanagedType.LPWStr)] string Spec);

    [ComImport, Guid("43826D1E-E718-42EE-BC55-A1E261C37BFE"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IShellItem
    {
        void BindToHandler();
        void GetParent();
        void GetDisplayName(uint kind, out nint value);
    }

    [ComImport, Guid("42F85136-DB7E-439C-85F1-E4075D135FC8"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IFileDialog
    {
        [PreserveSig] int Show(nint owner);
        void SetFileTypes(uint count, [MarshalAs(UnmanagedType.LPArray, SizeParamIndex = 0)] Filter[] filters);
        void SetFileTypeIndex(uint index);
        void GetFileTypeIndex(out uint index);
        void Advise(IFileDialogEvents events, out uint cookie);
        void Unadvise(uint cookie);
        void SetOptions(uint options);
        void GetOptions(out uint options);
        void SetDefaultFolder(IShellItem folder);
        void SetFolder(IShellItem folder);
        void GetFolder(out IShellItem folder);
        void GetCurrentSelection(out IShellItem item);
        void SetFileName([MarshalAs(UnmanagedType.LPWStr)] string name);
        void GetFileName(out nint name);
        void SetTitle([MarshalAs(UnmanagedType.LPWStr)] string title);
        void SetOkButtonLabel([MarshalAs(UnmanagedType.LPWStr)] string label);
        void SetFileNameLabel([MarshalAs(UnmanagedType.LPWStr)] string label);
        void GetResult(out IShellItem result);
        void AddPlace(IShellItem item, int where);
        void SetDefaultExtension([MarshalAs(UnmanagedType.LPWStr)] string extension);
    }

    [ComImport, Guid("973510DB-7D7F-452B-8975-74A85828D354"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IFileDialogEvents
    {
        [PreserveSig] int OnFileOk(IFileDialog dialog);
        [PreserveSig] int OnFolderChanging(IFileDialog dialog, IShellItem folder);
        [PreserveSig] int OnFolderChange(IFileDialog dialog);
        [PreserveSig] int OnSelectionChange(IFileDialog dialog);
        [PreserveSig] int OnShareViolation(IFileDialog dialog, IShellItem file, out uint response);
        [PreserveSig] int OnTypeChange(IFileDialog dialog);
        [PreserveSig] int OnOverwrite(IFileDialog dialog, IShellItem file, out uint response);
    }

    private sealed class SaveEvents : IFileDialogEvents
    {
        internal string? OverwritePath { get; private set; }
        public int OnFileOk(IFileDialog dialog) => 0;
        public int OnFolderChanging(IFileDialog dialog, IShellItem folder) => 0;
        public int OnFolderChange(IFileDialog dialog) { OverwritePath = null; return 0; }
        public int OnSelectionChange(IFileDialog dialog) { OverwritePath = null; return 0; }
        public int OnShareViolation(IFileDialog dialog, IShellItem file, out uint response) { response = 0; return 0; }
        public int OnTypeChange(IFileDialog dialog) => 0;
        public int OnOverwrite(IFileDialog dialog, IShellItem file, out uint response)
        {
            response = 0;
            OverwritePath = FilePath(file);
            return 0;
        }
    }

    [DllImport("shell32.dll", CharSet = CharSet.Unicode, ExactSpelling = true, PreserveSig = false)]
    private static extern void SHCreateItemFromParsingName(string path, nint context, ref Guid iid, out IShellItem item);
}
