using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;
using System.Text.Json;
using System.Text.RegularExpressions;

namespace Ara.Desktop;

internal sealed class Languages
{
    private const string Template = "en.template.json";
    private static readonly string EnglishPath = Path.Combine(AppContext.BaseDirectory, "Languages", "en.json");
    internal static string DirectoryPath => Path.Combine(DesktopPreferences.DirectoryPath, "Languages");
    private static readonly Regex Placeholder = new(@"\{([0-9]+)\}");
    private static readonly UTF8Encoding Utf8 = new(false, true);
    internal sealed record Pack(string Id, string Name, Dictionary<string, string> Strings)
    {
        public override string ToString() => Name;
    }

    private readonly Pack english = Read("en", EnglishPath);
    private readonly Pack chinese = Read("zh", Path.Combine(AppContext.BaseDirectory, "Languages", "zh.json"));
    private Pack? active;

    internal string Text(string key, params object[] args)
    {
        if (key.Length == 0) return "";
        var value = active?.Strings.GetValueOrDefault(key) ?? english.Strings[key];
        return args.Length == 0 ? value : string.Format(CultureInfo.CurrentCulture, value, args);
    }

    internal void Select(Pack pack) => active = pack;

    internal (List<Pack> Packs, List<string> Errors) Refresh()
    {
        var packs = new List<Pack> { english, chinese };
        var errors = new List<string>();
        if (!Directory.Exists(DirectoryPath)) return (packs, errors);
        try {
            foreach (var file in Directory.EnumerateFiles(DirectoryPath, "*.json").Order(StringComparer.OrdinalIgnoreCase)) {
                var id = Path.GetFileNameWithoutExtension(file);
                if (id.Equals("en", StringComparison.OrdinalIgnoreCase) || id.Equals("zh", StringComparison.OrdinalIgnoreCase)
                    || Path.GetFileName(file).Equals(Template, StringComparison.OrdinalIgnoreCase)) continue;
                try {
                    var pack = Read(id, file, (key, args) => Text(key, args));
                    foreach (var (key, value) in pack.Strings) {
                        if (!english.Strings.TryGetValue(key, out var original))
                            throw new FormatException(Text("language.unknown_key", key));
                        if (!Fields(original).SequenceEqual(Fields(value)) || Placeholder.Replace(value, "").IndexOfAny(['{', '}']) >= 0)
                            throw new FormatException(Text("language.placeholders", key));
                    }
                    packs.Add(pack);
                } catch (Exception error) when (error is IOException or UnauthorizedAccessException or JsonException or FormatException or DecoderFallbackException) {
                    errors.Add(Text("language.invalid", Path.GetFileName(file), error.Message));
                }
            }
        } catch (Exception error) when (error is IOException or UnauthorizedAccessException) {
            errors.Add(Text("language.directory_error", error.Message));
        }
        return (packs, errors);
    }

    internal static string CopyTemplate()
    {
        Directory.CreateDirectory(DirectoryPath);
        var path = Path.Combine(DirectoryPath, Template);
        if (!File.Exists(path)) File.Copy(EnglishPath, path);
        return path;
    }

    private static IEnumerable<string> Fields(string value) =>
        Placeholder.Matches(value).Select(match => match.Groups[1].Value).Distinct().Order();

    private static Pack Read(string id, string path, Func<string, object[], string>? format = null)
    {
        var bytes = File.ReadAllBytes(path).AsSpan();
        if (bytes.StartsWith(Encoding.UTF8.Preamble)) bytes = bytes[Encoding.UTF8.Preamble.Length..];
        using var doc = JsonDocument.Parse(Utf8.GetString(bytes));
        var root = doc.RootElement;
        if (root.ValueKind != JsonValueKind.Object || root.EnumerateObject().Count() != 2
            || !root.TryGetProperty("name", out var name) || name.ValueKind != JsonValueKind.String
            || string.IsNullOrWhiteSpace(name.GetString())
            || !root.TryGetProperty("strings", out var strings) || strings.ValueKind != JsonValueKind.Object)
            throw new FormatException(format?.Invoke("language.structure", []) ?? "Invalid packaged language.");
        var entries = new Dictionary<string, string>(StringComparer.Ordinal);
        foreach (var property in strings.EnumerateObject()) {
            if (property.Value.ValueKind != JsonValueKind.String || string.IsNullOrWhiteSpace(property.Value.GetString())
                || !entries.TryAdd(property.Name, property.Value.GetString()!))
                throw new FormatException(format?.Invoke("language.value", [property.Name]) ?? $"Invalid packaged resource {property.Name}.");
        }
        return new Pack(id, name.GetString()!, entries);
    }
}

internal sealed record DesktopPreferences(string Owner = "srf-27.Ara", string Language = "en", int Volume = 50)
{
    internal static string DirectoryPath => Path.Combine(
        Environment.GetEnvironmentVariable("APPDATA") ?? Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), "Ara");
    private static string SettingsPath => Path.Combine(DirectoryPath, "desktop-settings.json");

    internal static DesktopPreferences Load()
    {
        try {
            var value = JsonSerializer.Deserialize<DesktopPreferences>(File.ReadAllText(SettingsPath));
            if (value is { Owner: "srf-27.Ara", Language.Length: > 0, Volume: >= 0 and <= 100 }) return value;
            throw new FormatException("Invalid Ara desktop preferences.");
        } catch (Exception error) when (error is FileNotFoundException or DirectoryNotFoundException) {
            return new DesktopPreferences();
        }
    }

    internal void Save()
    {
        Directory.CreateDirectory(DirectoryPath);
        if (File.Exists(SettingsPath)) Load();
        var pending = Path.Combine(DirectoryPath, $".desktop-settings-{Guid.NewGuid():N}.tmp");
        try {
            using (var output = new FileStream(pending, FileMode.CreateNew, FileAccess.Write))
                JsonSerializer.Serialize(output, this);
            File.Move(pending, SettingsPath, true);
        } finally { File.Delete(pending); }
    }
}
