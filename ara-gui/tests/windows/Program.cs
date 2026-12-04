using System.Text;
using System.Text.Json;
using System.Text.RegularExpressions;
using Ara.Desktop;

static void Check(bool condition, string description)
{
    if (!condition) throw new InvalidOperationException(description);
    Console.WriteLine($"PASS {description}");
}

var temp = Directory.CreateTempSubdirectory("ara-desktop-tests-");
Environment.SetEnvironmentVariable("APPDATA", temp.FullName);
try {
    var languages = new Languages();
    var builtIn = languages.Refresh().Packs;
    var english = builtIn.Single(pack => pack.Id == "en");
    var chinese = builtIn.Single(pack => pack.Id == "zh");
    Check(english.Strings.Keys.Order().SequenceEqual(chinese.Strings.Keys.Order()), "English and Chinese contain the same resource keys");
    static IEnumerable<string> Placeholders(string text) =>
        Regex.Matches(text, @"\{[0-9]+\}").Select(match => match.Value).Order();
    Check(english.Strings.All(entry => Placeholders(entry.Value).SequenceEqual(Placeholders(chinese.Strings[entry.Key]))),
        "English and Chinese agree on placeholders");
    var template = Languages.CopyTemplate();
    Check(File.ReadAllBytes(template).SequenceEqual(File.ReadAllBytes(Path.Combine(AppContext.BaseDirectory, "Languages", "en.json"))),
        "Copying the English template keeps its UTF-8 contents");
    void Pack(string file, string json) => File.WriteAllText(Path.Combine(Languages.DirectoryPath, file), json);
    Pack("custom.json", """{"name":"Custom","strings":{"nav.connect":"A long translated connection label for window wrapping"}}""");
    Pack("bad-placeholders.json", """{"name":"Broken","strings":{"log.saved":"Path {1}"}}""");
    Pack("unknown.json", """{"name":"Unknown","strings":{"nav.nonexistent":"Unknown"}}""");
    Pack("duplicate.json", """{"name":"Duplicate","strings":{"nav.connect":"One","nav.connect":"Two"}}""");
    File.WriteAllBytes(Path.Combine(Languages.DirectoryPath, "invalid-utf8.json"), [0xFF, 0xFE, 0x41, 0]);
    var (packs, errors) = languages.Refresh();
    Check(packs.Count == 3 && errors.Count == 4, "Invalid UTF-8, duplicate keys, unknown keys and bad placeholders report errors");
    languages.Select(packs.Single(pack => pack.Id == "custom"));
    Check(languages.Text("nav.connect").StartsWith("A long", StringComparison.Ordinal) && languages.Text("nav.settings") == "Settings",
        "Long custom translations load and missing keys fall back to English");
    languages.Select(chinese);
    Check(languages.Text("log.level_info") == "信息" && languages.Text("log.saved", "会话.log").EndsWith("会话.log", StringComparison.Ordinal),
        "Chinese localizes the log level and retains the original filename");
    var preferences = new DesktopPreferences(Language: "zh", Volume: 17);
    preferences.Save();
    Check(DesktopPreferences.Load() == preferences, "Language and volume survive reopening preferences");

    var dir = Directory.CreateDirectory(Path.Combine(temp.FullName, "会话日志")).FullName;
    var time = new DateTimeOffset(2026, 12, 4, 15, 30, 45, TimeSpan.FromHours(8));
    var name = LogExport.DefaultName(dir, time);
    Check(name == "ara-session-2026-12-04_15-30-45+0800.log", "Default name uses local time, seconds and numeric zone");
    var path = Path.Combine(dir, name);
    const string snapshot = "[2026-12-04 15:30:45] [INFO] Connected\n[2026-12-04 15:30:46] [错误] 原始诊断\n继续";
    await LogExport.Save(path, snapshot, false);
    Check(File.ReadAllBytes(path).SequenceEqual(Encoding.UTF8.GetBytes(snapshot)), "Chinese path and UTF-8 snapshot retain exact sequence and newlines");
    Check(LogExport.DefaultName(dir, time) == "ara-session-2026-12-04_15-30-45+0800-2.log", "Filename collisions get a free default");
    try {
        await LogExport.Save(path, "replacement", false);
        throw new InvalidOperationException("A racing file was overwritten.");
    } catch (IOException) {
        Check(File.ReadAllText(path) == snapshot && !Directory.EnumerateFiles(dir, "*.tmp").Any(),
            "A failed commit preserves the existing file and removes the temporary file");
    }
    await LogExport.Save(path, "replacement", true);
    Check(File.ReadAllText(path) == "replacement", "Explicitly approved replacement commits");
    await UpdateChecks.Run(Check);
} finally {
    temp.Delete(true);
}
