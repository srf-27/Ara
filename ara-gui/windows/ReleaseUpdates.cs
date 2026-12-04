using System;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Net.Http;
using System.Security.Cryptography;
using System.Text.Json;
using System.Text.Json.Serialization;
using System.Threading;
using System.Threading.Tasks;
using Microsoft.Win32;

namespace Ara.Desktop;

internal sealed record ReleaseAsset(Uri Url, long Size, byte[] Digest);

internal sealed record AvailableUpdate(Version Version, Uri Notes, ReleaseAsset? Installer,
    Version? MinimumVersion, string? Warning, bool CompatibilityUnknown)
{
    internal bool IsCompatible(Version current) => !CompatibilityUnknown && (MinimumVersion == null || current >= MinimumVersion);
    internal bool NeedsWarning(Version current) => Warning != null || Version.Major != current.Major
        || (current.Major == 0 && Version.Minor != current.Minor);
}

internal sealed class ReleaseUpdates(HttpClient client)
{
    private const string Releases = "https://github.com/srf-27/Ara/releases/";
    private const string Latest = "https://api.github.com/repos/srf-27/Ara/releases/latest";
    private const string UninstallKey = @"Software\Microsoft\Windows\CurrentVersion\Uninstall\srf-27.Ara_is1";
    internal const string InstallerName = "Ara-Setup-x64.exe";
    private const string CompatibilityName = "ara-update.json";
    private static readonly JsonSerializerOptions JsonOptions = new(JsonSerializerDefaults.Web);
    internal static ReleaseUpdates GitHub { get; } = new(CreateClient());
    internal static Version CurrentVersion { get; } = new(typeof(ReleaseUpdates).Assembly.GetName().Version!.ToString(3));

    private static HttpClient CreateClient()
    {
        var client = new HttpClient(new HttpClientHandler { AllowAutoRedirect = false }) {
            Timeout = TimeSpan.FromSeconds(15), MaxResponseContentBufferSize = 1024 * 1024,
        };
        client.DefaultRequestHeaders.UserAgent.ParseAdd("Ara-Desktop");
        return client;
    }

    private sealed record GitHubRelease([property: JsonPropertyName("tag_name")] string? Tag,
        bool Draft, bool Prerelease, GitHubAsset?[]? Assets);
    private sealed record GitHubAsset(string? Name, string? State, long Size, string? Digest);

    [JsonUnmappedMemberHandling(JsonUnmappedMemberHandling.Disallow)]
    private sealed record Compatibility(string? MinimumVersion, string? Warning);

    private static Version? ParseVersion(string? value) =>
        Version.TryParse(value, out var parsed) && parsed.Build >= 0 && parsed.Revision < 0
            && parsed.ToString(3) == value ? parsed : null;

    internal async Task<AvailableUpdate?> CheckAsync(Version current, CancellationToken cancellation)
    {
        using var deadline = CancellationTokenSource.CreateLinkedTokenSource(cancellation);
        deadline.CancelAfter(TimeSpan.FromSeconds(20));
        using var response = await client.GetAsync(Latest, deadline.Token);
        response.EnsureSuccessStatusCode();
        using var content = await response.Content.ReadAsStreamAsync(deadline.Token);
        var latest = await JsonSerializer.DeserializeAsync<GitHubRelease>(content, JsonOptions, deadline.Token);
        if (latest is not { Draft: false, Prerelease: false, Tag: string tag } || !tag.StartsWith('v')
            || ParseVersion(tag[1..]) is not { } version || version <= current) return null;

        var assets = latest.Assets ?? [];
        var update = new AvailableUpdate(version, new Uri(Releases + "tag/" + tag),
            FindAsset(assets, tag, InstallerName, 1024L * 1024 * 1024), null, null, false);
        if (!assets.Any(asset => asset?.Name == CompatibilityName)) return update;
        var compatibility = FindAsset(assets, tag, CompatibilityName, 16 * 1024);
        if (compatibility == null) return update with { CompatibilityUnknown = true };
        try {
            using var metadata = new MemoryStream();
            await DownloadAsync(compatibility, metadata, deadline.Token);
            metadata.Position = 0;
            var policy = await JsonSerializer.DeserializeAsync<Compatibility>(metadata, JsonOptions, deadline.Token);
            if (policy == null) return update with { CompatibilityUnknown = true };
            var minimum = ParseVersion(policy.MinimumVersion);
            var warning = policy.Warning?.Trim();
            return update with {
                MinimumVersion = minimum,
                Warning = string.IsNullOrEmpty(warning) ? null : warning,
                CompatibilityUnknown = (policy.MinimumVersion != null && (minimum == null || minimum > version))
                    || warning?.Length > 2000,
            };
        } catch (Exception error) when (!cancellation.IsCancellationRequested &&
            error is HttpRequestException or IOException or InvalidDataException or JsonException or OperationCanceledException) {
            return update with { CompatibilityUnknown = true };
        }
    }

    private static ReleaseAsset? FindAsset(GitHubAsset?[] assets, string tag, string name, long limit)
    {
        var matches = assets.Where(asset => asset?.Name == name).ToArray();
        if (matches.Length != 1 || matches[0] is not { State: "uploaded", Digest: string digest } asset
            || asset.Size <= 0 || asset.Size > limit || digest.Length != 71
            || !digest.StartsWith("sha256:", StringComparison.Ordinal)) return null;
        try {
            return new ReleaseAsset(new Uri(Releases + $"download/{tag}/{name}"), asset.Size,
                Convert.FromHexString(digest.AsSpan(7)));
        } catch (FormatException) { return null; }
    }

    internal async Task DownloadAsync(ReleaseAsset asset, Stream destination, CancellationToken cancellation)
    {
        using var response = await OpenAssetAsync(asset.Url, cancellation);
        using var input = await response.Content.ReadAsStreamAsync(cancellation);
        using var hash = IncrementalHash.CreateHash(HashAlgorithmName.SHA256);
        var buffer = new byte[64 * 1024];
        var remaining = asset.Size;
        int read;
        while ((read = await input.ReadAsync(buffer, cancellation)) != 0) {
            remaining -= read;
            if (remaining < 0) throw new InvalidDataException("The update file exceeds its published size.");
            hash.AppendData(buffer, 0, read);
            await destination.WriteAsync(buffer.AsMemory(0, read), cancellation);
        }
        if (remaining != 0 || !CryptographicOperations.FixedTimeEquals(hash.GetHashAndReset(), asset.Digest))
            throw new InvalidDataException("The update file does not match its published SHA-256 digest.");
    }

    private async Task<HttpResponseMessage> OpenAssetAsync(Uri url, CancellationToken cancellation)
    {
        for (var hop = 0; hop < 4; hop++) {
            if (url.Scheme != Uri.UriSchemeHttps || !url.IsDefaultPort || url.UserInfo.Length != 0 ||
                url.Host is not ("github.com" or "release-assets.githubusercontent.com" or "objects.githubusercontent.com"))
                throw new InvalidDataException("The update file was redirected outside GitHub.");
            var response = await client.GetAsync(url, HttpCompletionOption.ResponseHeadersRead, cancellation);
            if (response.IsSuccessStatusCode) return response;
            using (response) {
                if ((int)response.StatusCode is 301 or 302 or 303 or 307 or 308
                    && Uri.TryCreate(url, response.Headers.Location, out var redirect)) {
                    url = redirect;
                    continue;
                }
                response.EnsureSuccessStatusCode();
            }
        }
        throw new InvalidDataException("Too many redirects for the update file.");
    }

    internal static bool IsInstalledAt(string directory)
    {
        foreach (var view in new[] { RegistryView.Registry64, RegistryView.Registry32 }) {
            using var registry = RegistryKey.OpenBaseKey(RegistryHive.CurrentUser, view);
            using var record = registry.OpenSubKey(UninstallKey);
            var path = record?.GetValue("InstallLocation") as string;
            if (string.IsNullOrEmpty(path)) path = record?.GetValue("Inno Setup: App Path") as string;
            if (path == null || !Path.IsPathFullyQualified(path)) continue;
            try {
                if (string.Equals(Path.TrimEndingDirectorySeparator(Path.GetFullPath(path)),
                    Path.TrimEndingDirectorySeparator(directory), StringComparison.OrdinalIgnoreCase))
                    return true;
            } catch (ArgumentException) { }
        }
        return false;
    }

    internal static bool MatchesInstallerVersion(string path, Version expected)
    {
        var file = FileVersionInfo.GetVersionInfo(path);
        return file.FileMajorPart == expected.Major && file.FileMinorPart == expected.Minor
            && file.FileBuildPart == expected.Build;
    }
}
