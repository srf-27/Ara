using System.Net;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using Ara.Desktop;

internal static class UpdateChecks
{
    private sealed class Reply(Func<Uri, HttpResponseMessage> response) : HttpMessageHandler
    {
        protected override Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken cancellationToken) =>
            Task.FromResult(response(request.RequestUri!));
    }

    internal static async Task Run(Action<bool, string> check)
    {
        var current = new Version(0, 2, 0);
        var package = Encoding.UTF8.GetBytes("sample installer payload");
        var policy = """{"minimumVersion":"0.2.2","warning":"Back up the device data."}"""u8.ToArray();
        static object Asset(string name, byte[] bytes, bool verified = true) => new {
            name, state = "uploaded", size = bytes.Length,
            digest = verified ? "sha256:" + Convert.ToHexString(SHA256.HashData(bytes)) : null,
            browser_download_url = "https://example.test/ignored",
        };
        static HttpResponseMessage Body(byte[] bytes) => new(HttpStatusCode.OK) { Content = new ByteArrayContent(bytes) };
        HttpClient Fixture(string tag, byte[]? metadata = null, bool verified = true, bool draft = false,
            bool prerelease = false, byte[]? installerBody = null) => new(new Reply(uri => {
                if (uri.Host == "api.github.com") {
                    var assets = new List<object> { Asset(ReleaseUpdates.InstallerName, package, verified) };
                    if (metadata != null) assets.Add(Asset("ara-update.json", metadata));
                    return Body(JsonSerializer.SerializeToUtf8Bytes(new { tag_name = tag, draft, prerelease, assets }));
                }
                if (uri.Host != "github.com") throw new InvalidOperationException("Unexpected asset origin.");
                return Body(uri.AbsolutePath.EndsWith("/ara-update.json") ? metadata! : installerBody ?? package);
            }));

        using (var http = Fixture("v0.2.1")) {
            var updater = new ReleaseUpdates(http);
            var update = await updater.CheckAsync(current, default);
            check(update is { Installer: not null } && update.IsCompatible(current) && !update.NeedsWarning(current),
                "Newer stable patch offers an in-place update");
            using var file = new MemoryStream();
            await updater.DownloadAsync(update!.Installer!, file, default);
            check(file.ToArray().SequenceEqual(package), "Verified installer bytes are written from GitHub");
        }
        foreach (var tag in new[] { "v0.2.0", "v0.1.0", "v0.2.1-rc.1" }) {
            using var http = Fixture(tag);
            check(await new ReleaseUpdates(http).CheckAsync(current, default) == null, $"Skip non-upgrade tag {tag}");
        }
        foreach (var (draft, prerelease) in new[] { (true, false), (false, true) }) {
            using var http = Fixture("v0.2.1", draft: draft, prerelease: prerelease);
            check(await new ReleaseUpdates(http).CheckAsync(current, default) == null, "Skip non-public or prerelease updates");
        }
        using (var http = Fixture("v0.3.0", policy)) {
            var update = await new ReleaseUpdates(http).CheckAsync(current, default);
            check(update != null && !update.IsCompatible(current) && update.IsCompatible(new Version(0, 2, 2))
                && update.Warning == "Back up the device data." && update.NeedsWarning(current),
                "Compatibility requirements block unsupported direct upgrades");
        }
        using (var http = Fixture("v0.3.0")) {
            var update = await new ReleaseUpdates(http).CheckAsync(current, default);
            check(update?.NeedsWarning(current) == true, "Pre-1.0 minor updates get a compatibility warning");
        }
        using (var http = Fixture("v0.2.1", """{"minimunVersion":"0.2.0"}"""u8.ToArray())) {
            var update = await new ReleaseUpdates(http).CheckAsync(current, default);
            check(update is { CompatibilityUnknown: true } && !update.IsCompatible(current),
                "Malformed compatibility data blocks installation");
        }
        using (var http = Fixture("v0.2.1", verified: false)) {
            var update = await new ReleaseUpdates(http).CheckAsync(current, default);
            check(update is { Installer: null }, "A release without a digest has no install action");
        }
        using (var http = Fixture("v0.2.1", installerBody: new byte[package.Length])) {
            var updater = new ReleaseUpdates(http);
            var update = await updater.CheckAsync(current, default);
            var rejected = false;
            try { await updater.DownloadAsync(update!.Installer!, Stream.Null, default); }
            catch (InvalidDataException) { rejected = true; }
            check(rejected, "An installer with the wrong digest is rejected");
        }
        using (var http = new HttpClient(new Reply(_ => {
            var response = new HttpResponseMessage(HttpStatusCode.Redirect);
            response.Headers.Location = new Uri("https://example.test/untrusted");
            return response;
        }))) {
            var updater = new ReleaseUpdates(http);
            var rejected = false;
            var asset = new ReleaseAsset(new Uri("https://github.com/srf-27/Ara/releases/download/v0.2.1/Ara-Setup-x64.exe"),
                package.Length, SHA256.HashData(package));
            try { await updater.DownloadAsync(asset, Stream.Null, default); }
            catch (InvalidDataException) { rejected = true; }
            check(rejected, "Reject redirects outside GitHub");
        }
    }
}
