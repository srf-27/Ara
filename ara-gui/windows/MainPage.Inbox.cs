using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text.Json;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Windows.Media.Core;
using Windows.Media.Playback;
using Ara.Desktop.Controls;

namespace Ara.Desktop;

public sealed partial class MainPage
{
    private sealed record InboxRow(ContentControl Card, TextBlock Name, TextBlock Details, TextBlock Status,
        Button Accept, Button Reject, Button Cancel);

    private readonly Dictionary<ulong, InboxRow> inboxRows = new();
    private readonly HashSet<MediaPlayer> sounds = new();
    private TrayNotifications? tray;
    private ulong lastNotification;
    private ulong? locateRequest;
    private ulong? dialogRequest;
    private TextBlock? receiveDescription;
    private Button? dialogAccept;
    private string? inboxLanguage;

    private void SetupInbox()
    {
        tray = new TrayNotifications(T("tray.restore"));
        tray.Invoked += id => DispatcherQueue.TryEnqueue(() => {
            if (stopRequested) return;
            App.Desktop.Restore();
            if (id is not { } request) return;
            locateRequest = request;
            settingsOpen = false;
            if (dialogRequest != request) activeDialog?.Hide();
            if (backendTab == "transfer") Render(state);
            else Navigate(1);
        });
    }

    private void DisposeInbox()
    {
        tray?.Dispose();
        foreach (var player in sounds) player.Dispose();
        sounds.Clear();
    }

    private void RefreshInboxLanguage()
    {
        tray?.SetTooltip(T("tray.restore"));
        inboxLanguage = null;
    }

    private void Decide(ulong id, bool accept) => backend.Send(new { action = "decide", id, accept });

    private InboxRow NewInboxRow(ulong id)
    {
        var name = new TextBlock { TextWrapping = TextWrapping.Wrap, FontWeight = Microsoft.UI.Text.FontWeights.SemiBold };
        var details = new TextBlock { TextWrapping = TextWrapping.Wrap };
        var status = new TextBlock { TextWrapping = TextWrapping.Wrap };
        var accept = ActionButton("inbox.accept", (_, _) => Decide(id, true));
        var reject = ActionButton("inbox.reject", (_, _) => Decide(id, false));
        var cancel = ActionButton("inbox.cancel", (_, _) => backend.Send(new { action = "cancel_receive", id }));
        var actions = new WrapPanel();
        actions.Children.Add(accept);
        actions.Children.Add(reject);
        actions.Children.Add(cancel);
        var content = new StackPanel { Spacing = 6, Padding = new Thickness(12) };
        content.Children.Add(name);
        content.Children.Add(details);
        content.Children.Add(status);
        content.Children.Add(actions);
        var card = new ContentControl {
            Content = content, HorizontalContentAlignment = HorizontalAlignment.Stretch, IsTabStop = true,
            Background = (Microsoft.UI.Xaml.Media.Brush)Application.Current.Resources["CardBackgroundFillColorDefaultBrush"],
            CornerRadius = new CornerRadius(6),
        };
        return new InboxRow(card, name, details, status, accept, reject, cancel);
    }

    private string RequestDetails(JsonElement request) => T("inbox.source", ValueText(request, "source"),
        request.GetProperty("size").GetUInt64().ToString("N0", CultureInfo.CurrentCulture),
        DateTimeOffset.FromUnixTimeSeconds(request.GetProperty("received").GetInt64()).ToLocalTime().ToString("g", CultureInfo.CurrentCulture));

    private string RequestStatus(JsonElement request)
    {
        var status = ValueText(request, "state");
        var message = status == "pending" ? T("inbox.countdown", request.GetProperty("seconds").GetUInt64()) : T($"inbox.{status}");
        var detail = ValueText(request, "detail");
        return detail == "" ? message : T("inbox.detail", message, detail);
    }

    private void RenderInbox()
    {
        var records = state.GetProperty("receipts").EnumerateArray()
            .ToDictionary(record => record.GetProperty("id").GetUInt64());
        foreach (var id in inboxRows.Keys.Where(id => !records.ContainsKey(id)).ToArray()) {
            InboxItems.Children.Remove(inboxRows[id].Card);
            inboxRows.Remove(id);
        }
        foreach (var (id, record) in records.Reverse()) {
            if (!inboxRows.TryGetValue(id, out var row)) {
                row = NewInboxRow(id);
                inboxRows.Add(id, row);
                InboxItems.Children.Insert(0, row.Card);
            }
            var status = ValueText(record, "state");
            row.Name.Text = ValueText(record, "name");
            row.Details.Text = RequestDetails(record);
            row.Status.Text = RequestStatus(record);
            row.Accept.Visibility = row.Reject.Visibility = Visible(status == "pending");
            row.Accept.IsEnabled = row.Reject.IsEnabled = status == "pending" && record.GetProperty("seconds").GetUInt64() > 0;
            row.Cancel.Visibility = Visible(status == "queued");
            if (inboxLanguage == null) {
                row.Accept.Content = T("inbox.accept");
                row.Reject.Content = T("inbox.reject");
                row.Cancel.Content = T("inbox.cancel");
            }
            AutomationProperties.SetName(row.Card, $"{row.Name.Text} · {row.Status.Text}");
        }
        inboxLanguage = T("inbox.title");
        InboxEmpty.Visibility = Visible(records.Count == 0);
        tray?.Retain(records.Keys);

        if (dialogRequest is { } current) {
            if (!records.TryGetValue(current, out var record) || ValueText(record, "state") != "pending") activeDialog?.Hide();
            else {
                receiveDescription!.Text = RequestPrompt(record);
                dialogAccept!.IsEnabled = record.GetProperty("seconds").GetUInt64() > 0;
            }
        }
        foreach (var notification in state.GetProperty("notifications").EnumerateArray()) {
            var id = notification.GetProperty("id").GetUInt64();
            if (id <= lastNotification) continue;
            lastNotification = id;
            PlayRequestSound();
            if (!records.TryGetValue(id, out var record) || ValueText(record, "state") != "pending") continue;
            if (activeDialog == null && !pickerOpen && App.Desktop.IsForeground && App.MainWindow.AppWindow.IsVisible)
                ConfirmIncoming(id, record);
            else tray?.Show(id, T("tray.title"), T("tray.incoming", ValueText(record, "name"), ValueText(record, "source")));
        }

        if (tab == "transfer" && locateRequest is { } requestId) {
            locateRequest = null;
            DispatcherQueue.TryEnqueue(() => {
                if (!inboxRows.TryGetValue(requestId, out var row)) { InboxHeading.StartBringIntoView(); return; }
                InboxItems.UpdateLayout();
                row.Card.StartBringIntoView(new BringIntoViewOptions { AnimationDesired = false });
                if (row.Accept.IsEnabled) row.Accept.Focus(FocusState.Programmatic);
                else row.Card.Focus(FocusState.Programmatic);
            });
        }
    }

    private string RequestPrompt(JsonElement record) => $"{ValueText(record, "name")}\n{RequestDetails(record)}\n"
        + $"{T("inbox.destination", Text("receive_directory"))}\n{RequestStatus(record)}";

    private async void ConfirmIncoming(ulong id, JsonElement request)
    {
        dialogRequest = id;
        receiveDescription = new TextBlock { Text = RequestPrompt(request), TextWrapping = TextWrapping.Wrap };
        var actions = new StackPanel { Spacing = 10 };
        actions.Children.Add(receiveDescription);
        var buttons = new WrapPanel();
        var dialog = new WrappingDialog((DataTemplate)Resources["WrappingLabel"]) {
            XamlRoot = XamlRoot, Title = T("inbox.prompt"), Content = DialogBody(actions),
            CloseButtonText = T("common.close"), DefaultButton = ContentDialogButton.Close,
        };
        dialogAccept = ActionButton("inbox.accept", (_, _) => { Decide(id, true); dialog.Hide(); });
        buttons.Children.Add(dialogAccept);
        buttons.Children.Add(ActionButton("inbox.reject", (_, _) => { Decide(id, false); dialog.Hide(); }));
        actions.Children.Add(buttons);
        await Present(dialog);
        dialogRequest = null;
        receiveDescription = null;
        dialogAccept = null;
    }

    private void PlayRequestSound()
    {
        if (preferences.Volume == 0) return;
        var player = new MediaPlayer { Volume = preferences.Volume / 100.0 };
        sounds.Add(player);
        void Release() => DispatcherQueue.TryEnqueue(() => { if (sounds.Remove(player)) player.Dispose(); });
        player.MediaEnded += (_, _) => Release();
        player.MediaFailed += (_, error) => {
            var reason = error.ErrorMessage;
            DispatcherQueue.TryEnqueue(() => { if (!stopRequested) ShowError("error.notification_sound", reason); });
            Release();
        };
        player.Source = MediaSource.CreateFromUri(new Uri(Path.Combine(AppContext.BaseDirectory, "Sounds", "incoming.wav")));
        player.Play();
    }
}
