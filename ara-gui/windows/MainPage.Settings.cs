using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Text.Json;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;

namespace Ara.Desktop;

public sealed partial class MainPage
{
    private DesktopPreferences preferences = new();
    private bool updatingSettings;
    private (string Key, object[] Args)? languageMessage;

    private string CurrentVersionLabel => T("settings.version", ReleaseUpdates.CurrentVersion);
    private bool HasServerDraft => accessDraft != null || ServerAddress.Text.Trim() != Text("server").Trim();
    private Button ServerSubmitButton => ServerActions.Visibility == Visibility.Visible ? ApplyServerButton : ConnectButton;

    private void RenderServerSettings()
    {
        var version = state.GetProperty("server_apply_version").GetUInt64();
        if (serverApplyVersion != version) {
            serverApplyVersion = version;
            accessDraft = null;
            ServerAddress.Text = Text("server");
        }
        var access = accessDraft ?? Text("access_path");
        AccessSetting.Description = access == "" ? T("access.description") : accessDraft == null
            ? $"{Path.GetFileName(access)}\n{Text("server")}\n{T(Text("certificate"))}" : Path.GetFileName(access);
        AccessDetails.Text = access;
        CopyAccessButton.IsEnabled = ClearAccessButton.IsEnabled = access != "";
        AccessFileButton.Content = T(access == "" ? "common.choose_file" : "common.choose_another");
        AccessSetting.IsEnabled = Text("phase") == "idle" && !Flag("validating_server")
            && (ServerActions.Visibility == Visibility.Visible || !Flag("refreshing"));
        ServerAddress.IsEnabled = AccessSetting.IsEnabled && access == "";

        var error = state.GetProperty("server_validation_error");
        ServerValidationFeedback.IsOpen = error.ValueKind == JsonValueKind.Object;
        ServerValidationFeedback.Message = ServerValidationFeedback.IsOpen ? Message(error) : "";
        ApplyServerButton.Content = T(Flag("validating_server") ? "connection.validating" : "connection.apply_server");
        ConnectButton.Content = T(Flag("validating_server") ? "connection.validating" : Flag("refreshing") ? "connection.connecting"
            : ServerValidationFeedback.IsOpen || Text("refresh_error") != "" ? "connection.retry" : "connection.browse");
        UpdateServerApply();
    }

    private void UpdateServerApply()
    {
        var access = accessDraft ?? Text("access_path");
        ConnectButton.IsEnabled = AccessSetting.IsEnabled && (access != "" || ServerAddress.Text.Trim().Length > 0);
        ApplyServerButton.IsEnabled = ConnectButton.IsEnabled && HasServerDraft;
    }

    private void ServerDraftChanged(object sender, TextChangedEventArgs e)
    {
        if (!rendering && state.ValueKind == JsonValueKind.Object) UpdateServerApply();
    }

    private void SetAccessDraft(string path)
    {
        accessDraft = path == "" && Text("access_path") == "" ? null : path;
        RenderServerSettings();
    }

    private void ApplyServer(object sender, RoutedEventArgs e)
    {
        if (!ServerSubmitButton.IsEnabled) return;
        if (!HasServerDraft) {
            Refresh(sender, e);
            return;
        }
        ApplyServerButton.IsEnabled = ConnectButton.IsEnabled = ServerAddress.IsEnabled = AccessSetting.IsEnabled = false;
        feedback = null;
        backend.Send(new { action = "apply_server", server = ServerAddress.Text.Trim(), path = accessDraft ?? Text("access_path") });
    }

    private void OpenServerSettings(object sender, RoutedEventArgs e)
    {
        serverSettingsOpen = true;
        Render(state);
        DispatcherQueue.TryEnqueue(() => {
            if (tab == "server-settings")
                (ServerAddress.IsEnabled ? (Control)ServerAddress : AccessFileButton).Focus(FocusState.Programmatic);
        });
    }

    private void ReturnFromServerSettings(object sender, RoutedEventArgs e)
    {
        serverSettingsOpen = false;
        returnFocus = ServerSettingsButton;
        Render(state);
    }

    private void LoadSettings()
    {
        try { preferences = DesktopPreferences.Load(); }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException or JsonException or FormatException) {
            languageMessage = ("language.preferences", [error.Message]);
        }
        SelectLanguage(RefreshLanguages());
        Bindings.Update();
    }

    private Languages.Pack RefreshLanguages()
    {
        var (packs, errors) = language.Refresh();
        var selected = packs.FirstOrDefault(pack => pack.Id.Equals(preferences.Language, StringComparison.OrdinalIgnoreCase)) ?? packs[0];
        updatingSettings = true;
        try {
            SoundVolume.Value = preferences.Volume;
            LanguageChoice.ItemsSource = packs;
            LanguageChoice.SelectedItem = selected;
        } finally { updatingSettings = false; }
        ShowLanguageFeedback(errors);
        return selected;
    }

    private void ShowLanguageFeedback(List<string>? errors = null)
    {
        errors ??= language.Refresh().Errors;
        if (languageMessage is { } message) errors.Insert(0, T(message.Key, message.Args));
        LanguageFeedback.Text = string.Join("\n", errors);
    }

    private void SelectLanguage(Languages.Pack pack)
    {
        language.Select(pack);
        rooms = members = "";
        RefreshUpdateNotice();
        RefreshInboxLanguage();
    }

    private void LanguageChanged(object sender, SelectionChangedEventArgs e)
    {
        if (!initialized || updatingSettings || LanguageChoice.SelectedItem is not Languages.Pack pack) return;
        SelectLanguage(pack);
        preferences = preferences with { Language = pack.Id };
        SavePreferences();
        Bindings.Update();
        ShowLanguageFeedback();
        Render(state);
    }

    private void VolumeChanged(object sender, RangeBaseValueChangedEventArgs e)
    {
        if (!initialized || updatingSettings || preferences.Volume == (int)e.NewValue) return;
        preferences = preferences with { Volume = (int)e.NewValue };
        if (!SavePreferences()) ShowLanguageFeedback();
    }

    private bool SavePreferences()
    {
        try {
            preferences.Save();
            languageMessage = null;
            return true;
        } catch (Exception error) when (error is IOException or UnauthorizedAccessException or JsonException or FormatException) {
            languageMessage = ("language.save_preferences", [error.Message]);
            return false;
        }
    }

    private void OpenLanguages(object sender, RoutedEventArgs e)
    {
        try {
            Directory.CreateDirectory(Languages.DirectoryPath);
            Process.Start(new ProcessStartInfo(Languages.DirectoryPath) { UseShellExecute = true });
        } catch (Exception error) when (error is IOException or UnauthorizedAccessException or System.ComponentModel.Win32Exception) {
            languageMessage = ("language.directory_error", [error.Message]);
            ShowLanguageFeedback();
        }
    }

    private void CopyLanguageTemplate(object sender, RoutedEventArgs e)
    {
        try { languageMessage = ("language.template_saved", [Languages.CopyTemplate()]); }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException) {
            languageMessage = ("language.template_error", [error.Message]);
        }
        ShowLanguageFeedback();
    }
}
