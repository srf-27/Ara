using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Text.Json;
using System.Threading.Tasks;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Windows.ApplicationModel.DataTransfer;
using Windows.System;
using Ara.Desktop.Controls;
using Forms = System.Windows.Forms;

namespace Ara.Desktop;

public sealed partial class MainPage : Page
{
    private readonly BackendClient backend = new();
    private readonly Languages language = new();
    private JsonElement state;
    private string tab = "";
    private string backendTab = "";
    private string rooms = "";
    private string members = "";
    private string file = "";
    private string? accessDraft;
    private ulong? serverApplyVersion;
    private bool rendering;
    private bool initialized;
    private bool pickerOpen;
    private bool settingsOpen;
    private bool serverSettingsOpen;
    private bool stopRequested;
    private bool exiting;
    private bool closeAfterDialog;
    private ContentDialog? activeDialog;
    private Control? returnFocus;
    private (string Key, object[] Args)? feedback;
    private (string Key, object[] Args)? exportMessage;
    private readonly Queue<string> logLines = new();
    private ulong latestLogId;
    private string logSnapshot = "";

    public MainPage()
    {
        InitializeComponent();
        LoadSettings();
        NavigationView.SelectedItem = ConnectionNavigation;
        AllowDrop = true;
        DragOver += (_, e) => e.AcceptedOperation = DataPackageOperation.Copy;
        Drop += OnDrop;
        backend.StateChanged += value => DispatcherQueue.TryEnqueue(() => Render(value));
        backend.Failed += (key, detail) => DispatcherQueue.TryEnqueue(() =>
            ShowError(key, detail == null ? [] : [detail]));
        App.MainWindow.AppWindow.Closing += OnClosing;
        App.Desktop.ExitRequested += Shutdown;
        SetupInbox();
        Loaded += async (_, _) => {
            if (initialized) return;
            initialized = true;
            try { backend.Start(); }
            catch (Win32Exception error) { ShowError("error.backend_start", error.Message); }
            if (!App.IsAdmin) await Startup();
            if (!stopRequested) await CheckForUpdate();
        };
    }

    internal async void Shutdown()
    {
        if (stopRequested) return;
        stopRequested = true;
        updateCancellation.Cancel();
        activeDialog?.Hide();
        DisposeInbox();
        await backend.DisposeAsync();
        exiting = true;
        App.MainWindow.Close();
    }

    internal void ElevationFailed(string reason) => ShowError("error.elevation", reason);

    private string T(string key) => language.Text(key);
    private string T(string key, params object[] args) => language.Text(key, args);
    private string AppTitle => App.MainWindow.Title;

    internal void AttachTitleBar(string iconPath)
    {
        var window = App.MainWindow;
        window.ExtendsContentIntoTitleBar = true;
        window.SetTitleBar(TitleBarDragRegion);
        var caption = window.AppWindow.TitleBar;
        caption.PreferredHeightOption = TitleBarHeightOption.Tall;
        caption.ButtonBackgroundColor = Microsoft.UI.Colors.Transparent;
        caption.ButtonInactiveBackgroundColor = Microsoft.UI.Colors.Transparent;

        if (File.Exists(iconPath)) {
            using var icon = File.OpenRead(iconPath);
            var image = new Microsoft.UI.Xaml.Media.Imaging.BitmapImage();
            image.SetSource(icon.AsRandomAccessStream());
            TitleBarIcon.Source = image;
        }

        TitleBar.Loaded += (_, _) => {
            TitleBar.XamlRoot.Changed += (_, _) => UpdateCaptionInsets();
            UpdateCaptionInsets();
        };
        window.AppWindow.Changed += (_, _) => UpdateCaptionInsets();

        void UpdateCaptionInsets()
        {
            if (TitleBar.XamlRoot is not { } root) return;
            CaptionLeft.Width = new GridLength(caption.LeftInset / root.RasterizationScale);
            CaptionRight.Width = new GridLength(caption.RightInset / root.RasterizationScale);
        }
    }

    private void ToggleNavigation(object sender, RoutedEventArgs args) => NavigationView.IsPaneOpen = !NavigationView.IsPaneOpen;

    private string Text(string name) => ValueText(state, name);
    private static string ValueText(JsonElement value, string name) =>
        value.ValueKind == JsonValueKind.Object && value.TryGetProperty(name, out var property)
            && property.ValueKind != JsonValueKind.Null ? property.ToString() : "";
    private bool Flag(string name) => state.GetProperty(name).ValueKind == JsonValueKind.True;
    private static Visibility Visible(bool value) => value ? Visibility.Visible : Visibility.Collapsed;
    private void Navigate(int destination) => backend.Send(new { action = "navigate", tab = destination });
    private string Message(JsonElement value)
    {
        var key = ValueText(value, "key");
        return value.GetProperty("arg").ValueKind == JsonValueKind.Null ? T(key) : T(key, ValueText(value, "arg"));
    }

    private string Message(string name) => state.TryGetProperty(name, out var message) ? Message(message) : "";

    private void CaptureLogs()
    {
        var previous = latestLogId;
        foreach (var line in state.GetProperty("logs").EnumerateArray()) {
            var id = line.GetProperty("id").GetUInt64();
            if (id <= latestLogId) continue;
            latestLogId = id;
            var level = T(line.GetProperty("err").GetBoolean() ? "log.level_error" : "log.level_info");
            logLines.Enqueue($"{ValueText(line, "ts")} [{level}] {Message(line.GetProperty("msg"))}");
            if (logLines.Count > 200) logLines.Dequeue();
        }
        if (latestLogId == previous) return;
        logSnapshot = string.Join("\n", logLines);
        LogText.Text = logSnapshot;
    }

    private void ShowError(string key, params object[] args)
    {
        feedback = (key, args);
        RenderFeedback();
    }

    private void RenderFeedback()
    {
        Feedback.Message = feedback is { } local ? T(local.Key, local.Args)
            : state.ValueKind == JsonValueKind.Object && Flag("error") ? Message("status") : "";
        Feedback.IsOpen = Feedback.Message.Length > 0;
        Feedback.Severity = InfoBarSeverity.Error;
        ExportResult.Text = exportMessage is { } export ? T(export.Key, export.Args) : "";
    }

    private async void Copy(string text, Button? button = null)
    {
        try {
            var data = new DataPackage();
            data.SetText(text);
            Clipboard.SetContent(data);
        } catch (Exception error) { ShowError("error.copy", error.Message); return; }
        if (button == null || Equals(button.Content, T("common.copied"))) return;
        var label = button.Content;
        var copied = T("common.copied");
        button.Content = copied;
        await Task.Delay(1500);
        if (Equals(button.Content, copied)) button.Content = label;
    }

    private void Render(JsonElement value)
    {
        if (stopRequested || value.ValueKind != JsonValueKind.Object) return;
        state = value;
        rendering = true;
        var current = Text("tab");
        var next = settingsOpen ? "settings" : serverSettingsOpen && current == "hall" ? "server-settings" : current;
        var changed = next != tab;
        if (changed && settingsOpen) {
            SelectLanguage(RefreshLanguages());
            Bindings.Update();
        }
        var connected = Text("phase") == "connected";
        var idle = Text("phase") == "idle";
        var roomConnected = connected && Text("room_code") != "";
        HeaderTextBlock.Text = next switch {
            "hall" => roomConnected ? T("connection.room", Text("room_code")) : T("connection.lobby"),
            "room" => T(Flag("create") ? "room.create" : "room.join"),
            "server-settings" => T("connection.setup_server"),
            "direct" => T("connection.direct"), "transfer" => T("nav.transfer"),
            "log" => T("nav.diagnostics"), "settings" => T("nav.settings"), _ => T("nav.connect"),
        };
        ConnectPanel.Visibility = Visible(next is "connect" or "server-settings");
        ConnectionSetupLabel.Visibility = ConnectionActions.Visibility = Visible(next != "server-settings");
        ServerActions.Visibility = Visible(next == "server-settings");
        HallPanel.Visibility = Visible(next == "hall" && !roomConnected);
        MembersPanel.Visibility = Visible(next == "hall" && roomConnected);
        RoomPanel.Visibility = Visible(next == "room");
        DirectPanel.Visibility = Visible(next == "direct");
        TransferPanel.Visibility = Visible(next == "transfer");
        LogPanel.Visibility = Visible(next == "log");
        SettingsPanel.Visibility = Visible(next == "settings");
        NavigationView.SelectedItem = NavigationView.MenuItems[next switch { "transfer" => 1, "log" => 2, "settings" => 3, _ => 0 }];
        if (changed) ContentRootScrollViewer.ChangeView(null, 0, null, true);
        StatusText.Text = connected && !roomConnected
            ? T(Flag("direct_ready") ? "direct.linked" : "direct.waiting") : Message("status");
        DirectState.Text = connected && !roomConnected
            ? T("direct.summary", Text("vip"), Text("direct_port"), T(Flag("direct_ready") ? "direct.linked" : "direct.await_peer"))
            : T("direct.instructions");
        RenderFeedback();
        ElevateButton.Visibility = Visible(!Flag("admin"));
        DisconnectButton.Visibility = Visible(!idle);
        DisconnectButton.Content = T(Text("phase") == "connecting" ? "connection.cancel" : roomConnected ? "connection.leave" : "direct.disconnect");
        CreateButton.IsEnabled = JoinButton.IsEnabled = Flag("admin") && Flag("online") && idle && !Flag("validating_server");
        RefreshButton.IsEnabled = !Flag("refreshing");
        RenderServerSettings();
        HallMessage.Text = Flag("refreshing") ? T("room.fetching") : Text("refresh_error") != ""
            ? T("room.refresh_failed", Text("refresh_error")) : state.GetProperty("rooms").GetArrayLength() == 0 ? T("room.empty") : "";
        var createRoom = Flag("create");
        RoomNumber.Visibility = Visible(!createRoom);
        if (current != backendTab && current == "room") {
            RoomNumber.Text = Text("room");
            Nickname.Text = Text("nickname");
            RoomPassword.Password = "";
        }
        SubmitRoomButton.Content = T(createRoom ? "room.create" : "room.join");
        SubmitRoomButton.IsEnabled = CreateButton.IsEnabled;
        RoomNumber.IsEnabled = RoomPassword.IsEnabled = Nickname.IsEnabled = idle;
        if (changed && next == "room") {
            Control first = !createRoom && RoomNumber.Text == "" ? RoomNumber : RoomPassword;
            DispatcherQueue.TryEnqueue(() => {
                if (RoomPanel.Visibility == Visibility.Visible) first.Focus(FocusState.Programmatic);
            });
        }
        DirectButton.IsEnabled = Flag("admin") && idle && !Flag("validating_server");
        foreach (var edit in new[] { DirectPort, OwnIp, PeerEndpoint, PeerKey, PeerIp }) edit.IsEnabled = Flag("admin") && idle;
        RoomSummary.Text = T("direct.self", Text("vip"));
        RenderRooms();
        RenderMembers();
        SendButton.IsEnabled = Flag("admin") && Flag("tun_ready") && connected && !Flag("sending");
        SendAvailability.Text = !Flag("admin") ? T("send.admin") : !Flag("tun_ready") || !connected
            ? T("send.connect_first") : Flag("sending") ? T("send.in_progress") : "";
        FileButton.IsEnabled = !Flag("sending");
        RenderFile();
        SendResult.Text = $"{Text("send_label")}\n{Message("send_result")}".Trim();
        ReceiveSetting.Description = Text("receive_directory");
        ReceiveDirectoryButton.IsEnabled = idle;
        var listener = state.GetProperty("listener");
        var listenerError = listener.ValueKind == JsonValueKind.Object && listener.TryGetProperty("Err", out _);
        RetryReceive.Visibility = Visible(listenerError);
        ReceiveResult.Text = listenerError ? T("receive.paused", ValueText(listener, "Err")) : T(
            listener.ValueKind == JsonValueKind.Object ? "receive.ready" : Flag("tun_ready") ? "receive.starting" : "receive.connect_first");
        DiagnosticSetting.Description = T("diagnostics.details", T(Flag("online") ? "diagnostics.online" : "diagnostics.offline"),
            T(Flag("tun_ready") ? "diagnostics.ready" : "diagnostics.disabled"), Text("vip"), Text("direct_port"));
        CaptureLogs();
        tab = next;
        backendTab = current;
        rendering = false;
        RenderInbox();
        if (changed && next == "hall" && returnFocus != null) {
            var target = returnFocus;
            returnFocus = null;
            DispatcherQueue.TryEnqueue(() => {
                if (HallPanel.Visibility != Visibility.Visible) return;
                if (target.XamlRoot == XamlRoot && target.Focus(FocusState.Programmatic)) return;
                (JoinButton.IsEnabled ? JoinButton : RefreshButton).Focus(FocusState.Programmatic);
            });
        }
    }

    private void RenderRooms()
    {
        var data = state.GetProperty("rooms");
        var signature = data.GetRawText() + CreateButton.IsEnabled;
        if (signature == rooms) return;
        rooms = signature;
        RoomList.Items.Clear();
        foreach (var room in data.EnumerateArray()) {
            var code = ValueText(room, "code");
            var count = room.GetProperty("members").GetInt32();
            var limit = room.GetProperty("limit").GetInt32();
            var creator = ValueText(room, "creator");
            var row = new StackPanel { Spacing = 8, Margin = new Thickness(0, 6, 0, 6) };
            row.Children.Add(new TextBlock {
                Text = T("room.row", code, creator == "" ? T("room.unnamed") : creator, count, limit), TextWrapping = TextWrapping.Wrap,
            });
            var join = ActionButton(count >= limit ? "room.full" : "room.join_short", (sender, _) => {
                returnFocus = (Button)sender;
                backend.Send(new { action = "select_room", create = false, code });
            });
            join.IsEnabled = count < limit && CreateButton.IsEnabled;
            AutomationProperties.SetName(join, T("room.join_named", code));
            row.Children.Add(join);
            RoomList.Items.Add(row);
        }
    }

    private void RenderMembers()
    {
        var data = state.GetProperty("members");
        var signature = data.GetRawText() + Text("target");
        if (signature == members) return;
        members = signature;
        MemberList.Items.Clear();
        var address = Recipient.Text;
        Recipient.Items.Clear();
        foreach (var member in data.EnumerateArray()) {
            var ip = ValueText(member, "virtual_ip");
            var nickname = ValueText(member, "nickname");
            var key = ValueText(member, "public_key");
            Recipient.Items.Add(ip);
            var row = new StackPanel { Spacing = 8, Margin = new Thickness(0, 6, 0, 6) };
            row.Children.Add(new TextBlock { Text = nickname == "" ? ip : $"{nickname} · {ip}", TextWrapping = TextWrapping.Wrap });
            var actions = new WrapPanel();
            actions.Children.Add(ActionButton("send.title", (_, _) => { Recipient.Text = ip; Navigate(1); }));
            actions.Children.Add(ActionButton("direct.copy_key", (sender, _) => Copy(key, (Button)sender)));
            row.Children.Add(actions);
            MemberList.Items.Add(row);
        }
        Recipient.Text = address == "" ? Text("target") : address;
    }

    private Button ActionButton(string key, RoutedEventHandler click)
    {
        var button = new Button { Content = T(key), ContentTemplate = (DataTemplate)Resources["WrappingLabel"] };
        button.Click += click;
        return button;
    }

    private async Task<ContentDialogResult> Present(ContentDialog dialog)
    {
        activeDialog = dialog;
        try { return await dialog.ShowAsync(); }
        finally {
            activeDialog = null;
            if (closeAfterDialog && !stopRequested) {
                closeAfterDialog = false;
                DispatcherQueue.TryEnqueue(RequestClose);
            }
        }
    }

    private ScrollViewer DialogBody(UIElement body) => new() {
        Content = body, MaxHeight = Math.Max(72, ActualHeight - 185), HorizontalScrollMode = ScrollMode.Disabled,
    };

    private async Task Startup()
    {
        var dialog = new WrappingDialog((DataTemplate)Resources["WrappingLabel"]) {
            XamlRoot = XamlRoot, Title = T("startup.title"),
            Content = DialogBody(new TextBlock { Text = T("startup.message"), TextWrapping = TextWrapping.Wrap }),
            PrimaryButtonText = T("startup.browse"), SecondaryButtonText = T("common.elevate"),
            DefaultButton = ContentDialogButton.Primary,
        };
        if (await Present(dialog) == ContentDialogResult.Secondary && !stopRequested) App.RestartElevated();
    }

    private void OnClosing(AppWindow sender, AppWindowClosingEventArgs args)
    {
        if (exiting) return;
        args.Cancel = true;
        if (stopRequested || pickerOpen) return;
        if (activeDialog != null) {
            closeAfterDialog = true;
            activeDialog.Hide();
            return;
        }
        RequestClose();
    }

    private async void RequestClose()
    {
        var connected = state.ValueKind == JsonValueKind.Object && Text("phase") != "idle";
        var transferring = connected && (Flag("sending") || state.GetProperty("receipts").EnumerateArray()
            .Any(record => ValueText(record, "state") == "receiving"));
        var actions = new StackPanel { Spacing = 8 };
        actions.Children.Add(new TextBlock { Text = T(transferring ? "close.sending" : connected ? "close.connected" : "close.idle"), TextWrapping = TextWrapping.Wrap });
        var dialog = new WrappingDialog((DataTemplate)Resources["WrappingLabel"]) {
            XamlRoot = XamlRoot, Title = T("close.title"), Content = DialogBody(actions),
            CloseButtonText = T("common.cancel"), DefaultButton = ContentDialogButton.Close };
        actions.Children.Add(ActionButton("close.minimize", (_, _) => {
            dialog.Hide();
            (App.MainWindow.AppWindow.Presenter as OverlappedPresenter)?.Minimize();
        }));
        actions.Children.Add(ActionButton("close.tray", (_, _) => { dialog.Hide(); App.MainWindow.AppWindow.Hide(); }));
        actions.Children.Add(ActionButton("close.exit", (_, _) => Shutdown()));
        await Present(dialog);
    }

    private void NavigationChanged(NavigationView sender, NavigationViewSelectionChangedEventArgs args)
    {
        if (rendering || !initialized || args.SelectedItem is not NavigationViewItem item) return;
        settingsOpen = (string)item.Tag == "settings";
        if (settingsOpen) Render(state);
        else {
            var index = int.Parse((string)item.Tag);
            Navigate(index);
            if (tab == "settings" && (index == 1 ? backendTab == "transfer" : index == 2 ? backendTab == "log" : backendTab is not ("transfer" or "log")))
                Render(state);
        }
    }
    private void NavigationDisplayModeChanged(NavigationView sender, NavigationViewDisplayModeChangedEventArgs args)
        => VisualStateManager.GoToState(this, $"NavigationView{args.DisplayMode}", false);
    private void Refresh(object sender, RoutedEventArgs e) { feedback = null; backend.Send(new { action = "refresh" }); }
    private void OpenConnection(object sender, RoutedEventArgs e) => Navigate(5);
    private void OpenDirect(object sender, RoutedEventArgs e) => Navigate(4);
    private void OpenCreate(object sender, RoutedEventArgs e) { returnFocus = CreateButton; backend.Send(new { action = "select_room", create = true, code = (string?)null }); }
    private void OpenJoin(object sender, RoutedEventArgs e) { returnFocus = JoinButton; backend.Send(new { action = "select_room", create = false, code = "" }); }
    private void ReturnHall(object sender, RoutedEventArgs e) => Navigate(3);
    private void SubmitRoom(object sender, RoutedEventArgs e) => backend.Send(new { action = "connect", room = RoomNumber.Text, password = RoomPassword.Password, nickname = Nickname.Text });
    private void SubmitDirect(object sender, RoutedEventArgs e) => backend.Send(new { action = "direct", port = DirectPort.Text, own_ip = OwnIp.Text, peer = PeerEndpoint.Text, key = PeerKey.Text, peer_ip = PeerIp.Text });
    private void Disconnect(object sender, RoutedEventArgs e) => backend.Send(new { action = "disconnect" });
    private void Elevate(object sender, RoutedEventArgs e) => App.RestartElevated();
    private void ClearAccess(object sender, RoutedEventArgs e) => SetAccessDraft("");
    private void CopyAccess(object sender, RoutedEventArgs e) => Copy(accessDraft ?? Text("access_path"), sender as Button);
    private void CopyRoom(object sender, RoutedEventArgs e) => Copy(Text("room_code"), sender as Button);
    private void CopyDeviceKey(object sender, RoutedEventArgs e) => Copy(Text("device_key"), sender as Button);
    private void CopyReceiveDirectory(object sender, RoutedEventArgs e) => Copy(Text("receive_directory"), sender as Button);
    private void CopySummary(object sender, RoutedEventArgs e) => Copy(DiagnosticSetting.Description, sender as Button);
    private void RetryListener(object sender, RoutedEventArgs e) => backend.Send(new { action = "retry_listener" });
    private void SendFile(object sender, RoutedEventArgs e) => backend.Send(new { action = "send", target = Recipient.Text, path = file });
    private void ServerKeyDown(object sender, KeyRoutedEventArgs e) { if (e.Key == VirtualKey.Enter && ServerSubmitButton.IsEnabled) { e.Handled = true; ApplyServer(sender, e); } }
    private void RoomKeyDown(object sender, KeyRoutedEventArgs e) { if (e.Key == VirtualKey.Enter && SubmitRoomButton.IsEnabled) { e.Handled = true; SubmitRoom(sender, e); } }

    private sealed class PickerOwner : Forms.IWin32Window { public nint Handle => App.Handle; }

    private void PickAccess(object sender, RoutedEventArgs e)
    {
        using var picker = new Forms.OpenFileDialog { Filter = $"{T("access.filter")}|*.json", CheckFileExists = true };
        Pick(picker, SetAccessDraft, () => picker.FileName);
    }
    private void PickSendFile(object sender, RoutedEventArgs e)
    {
        using var picker = new Forms.OpenFileDialog { CheckFileExists = true };
        Pick(picker, SelectFile, () => picker.FileName);
    }
    private void PickReceiveDirectory(object sender, RoutedEventArgs e)
    {
        using var picker = new Forms.FolderBrowserDialog { SelectedPath = Text("receive_directory"),
            UseDescriptionForTitle = true, Description = T("receive.select_directory") };
        Pick(picker, path => backend.Send(new { action = "receive_directory", path }), () => picker.SelectedPath);
    }
    private void Pick(Forms.CommonDialog picker, Action<string> selected, Func<string> path)
    {
        pickerOpen = true;
        try {
            if (picker.ShowDialog(new PickerOwner()) == Forms.DialogResult.OK) selected(path());
        } catch (Exception error) when (error is IOException or UnauthorizedAccessException or ExternalException) {
            ShowError("error.picker", error.Message);
        } finally { pickerOpen = false; }
    }
    private void SelectFile(string path) { file = path; RenderFile(); }
    private void RenderFile()
    {
        FileSetting.Description = file == "" ? T("send.no_file") : file;
        FileButton.Content = T(file == "" ? "common.choose_file" : "common.choose_another");
    }

    private async void SaveLog(object sender, RoutedEventArgs e)
    {
        var snapshot = logSnapshot;
        var button = (Button)sender;
        button.IsEnabled = false;
        try {
            pickerOpen = true;
            (string Path, bool Overwrite)? destination;
            try {
                var directory = Path.GetDirectoryName(Environment.ProcessPath!)!;
                destination = LogExport.Pick(App.Handle, directory, T("log.filter"), T("log.text_filter"));
            } finally { pickerOpen = false; }
            if (destination is { } target) {
                await LogExport.Save(target.Path, snapshot, target.Overwrite);
                exportMessage = ("log.saved", [target.Path]);
            } else exportMessage = ("log.cancelled", []);
        } catch (Exception error) when (error is IOException or UnauthorizedAccessException or ExternalException or ArgumentException) {
            exportMessage = ("log.failed", [error.Message]);
        } finally {
            button.IsEnabled = true;
            RenderFeedback();
        }
    }

    private async void OnDrop(object sender, DragEventArgs e)
    {
        var deferral = e.GetDeferral();
        try {
            if (!e.DataView.Contains(StandardDataFormats.StorageItems)) return;
            var items = await e.DataView.GetStorageItemsAsync();
            if (items.FirstOrDefault() is not Windows.Storage.StorageFile picked) return;
            if ((tab is "connect" or "server-settings") && AccessSetting.IsEnabled && picked.FileType.Equals(".json", StringComparison.OrdinalIgnoreCase))
                SetAccessDraft(picked.Path);
            else if (tab == "transfer" && !Flag("sending")) SelectFile(picked.Path);
        } catch (Exception error) when (error is IOException or UnauthorizedAccessException or ExternalException) {
            ShowError("error.drop", error.Message);
        } finally { deferral.Complete(); }
    }
}
