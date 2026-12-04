using System;
using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.Net.Http;
using System.Security.Cryptography;
using System.Text.Json;
using System.Threading;
using System.Threading.Tasks;
using Ara.Desktop.Controls;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Windows.System;

namespace Ara.Desktop;

public sealed partial class MainPage
{
    private readonly CancellationTokenSource updateCancellation = new();
    private AvailableUpdate? availableUpdate;
    private bool downloadingUpdate;
    private bool UpdateNeedsIdleSession => state.ValueKind == JsonValueKind.Object && Text("phase") != "idle";

    private async Task CheckForUpdate()
    {
        try {
            availableUpdate = await ReleaseUpdates.GitHub.CheckAsync(ReleaseUpdates.CurrentVersion, updateCancellation.Token);
        } catch (Exception error) when (error is HttpRequestException or IOException or JsonException or OperationCanceledException) {
            return;
        }
        if (availableUpdate == null || stopRequested) return;
        RefreshUpdateNotice();
        UpdateNotice.Visibility = Visibility.Visible;
        UpdateNotice.IsOpen = true;
        if (App.Desktop.IsForeground) await ShowUpdate();
    }

    private void RefreshUpdateNotice()
    {
        if (availableUpdate == null) return;
        UpdateNotice.Title = T("update.title", availableUpdate.Version);
        UpdateNotice.Message = downloadingUpdate ? T("update.downloading") : "";
        UpdateDetails.IsEnabled = !downloadingUpdate;
    }

    private async void OpenUpdate(object sender, RoutedEventArgs e) => await ShowUpdate();

    private void UpdateNoticeClosed(InfoBar sender, InfoBarClosedEventArgs args) => sender.Visibility = Visibility.Collapsed;

    private async Task ShowUpdate()
    {
        if (stopRequested || activeDialog != null || pickerOpen || downloadingUpdate || availableUpdate is not { } update) return;
        var current = ReleaseUpdates.CurrentVersion;
        var message = T("update.version", current, update.Version);
        var block = update.CompatibilityUnknown ? T("update.compatibility_unknown")
            : !update.IsCompatible(current) ? T("update.requires_version", update.MinimumVersion!)
            : update.Installer == null ? T("update.no_installer")
            : !ReleaseUpdates.IsInstalledAt(AppContext.BaseDirectory) ? T("update.portable")
            : UpdateNeedsIdleSession ? T("update.leave_room") : null;
        if (update.NeedsWarning(current)) message += "\n\n" + T("update.back_up");
        if (!update.CompatibilityUnknown && update.Warning is { } warning) message += "\n\n" + warning;
        if (block != null) message += "\n\n" + block;
        var dialog = new WrappingDialog((DataTemplate)Resources["WrappingLabel"]) {
            XamlRoot = XamlRoot, Title = T("update.title", update.Version),
            Content = DialogBody(new TextBlock { Text = message, TextWrapping = TextWrapping.Wrap }),
            PrimaryButtonText = block == null ? T("update.install") : "",
            SecondaryButtonText = T("update.notes"), CloseButtonText = T("update.later"),
            DefaultButton = ContentDialogButton.Close,
        };
        var result = await Present(dialog);
        if (stopRequested) return;
        if (result == ContentDialogResult.Secondary) await Launcher.LaunchUriAsync(update.Notes);
        if (result == ContentDialogResult.Primary && block == null) await InstallUpdate(update);
    }

    private async Task InstallUpdate(AvailableUpdate update)
    {
        downloadingUpdate = true;
        RefreshUpdateNotice();
        UpdateNotice.IsOpen = true;
        string? directory = null;
        string? path = null;
        using var deadline = CancellationTokenSource.CreateLinkedTokenSource(updateCancellation.Token);
        deadline.CancelAfter(TimeSpan.FromMinutes(10));
        try {
            directory = Directory.CreateTempSubdirectory("ara-update-").FullName;
            path = Path.Combine(directory, ReleaseUpdates.InstallerName);
            var asset = update.Installer!;
            await using (var output = new FileStream(path, FileMode.CreateNew, FileAccess.Write, FileShare.None))
                await ReleaseUpdates.GitHub.DownloadAsync(asset, output, deadline.Token);
            if (stopRequested) return;
            if (UpdateNeedsIdleSession) { ShowError("update.leave_room"); return; }
            if (!ReleaseUpdates.IsInstalledAt(AppContext.BaseDirectory)) { ShowError("update.portable"); return; }
            Process installer;
            await using (var verified = File.OpenRead(path)) {
                if (!CryptographicOperations.FixedTimeEquals(await SHA256.HashDataAsync(verified, deadline.Token), asset.Digest)
                    || !ReleaseUpdates.MatchesInstallerVersion(path, update.Version)) {
                    ShowError("update.wrong_package");
                    return;
                }
                if (stopRequested) return;
                if (UpdateNeedsIdleSession) { ShowError("update.leave_room"); return; }
                var start = new ProcessStartInfo(path) { UseShellExecute = true };
                var destination = Path.TrimEndingDirectorySeparator(AppContext.BaseDirectory);
                start.ArgumentList.Add("/DIR=" + destination);
                start.ArgumentList.Add("/AraUpdate=" + destination);
                installer = Process.Start(start) ?? throw new InvalidOperationException("No installer process was started.");
            }
            using (installer) await installer.WaitForExitAsync();
        } catch (Exception error) when (error is HttpRequestException or IOException or InvalidDataException
            or Win32Exception or InvalidOperationException or UnauthorizedAccessException or OperationCanceledException) {
            if (!stopRequested) ShowError("update.failed", error.Message);
        } finally {
            try {
                if (path != null) File.Delete(path);
                if (directory != null) Directory.Delete(directory);
            } catch (Exception error) when (error is IOException or UnauthorizedAccessException) { }
            downloadingUpdate = false;
            if (!stopRequested) RefreshUpdateNotice();
        }
    }
}
