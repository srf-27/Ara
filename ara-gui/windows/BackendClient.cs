using System;
using System.Diagnostics;
using System.IO;
using System.Text;
using System.Text.Json;
using System.Threading.Tasks;

namespace Ara.Desktop;

internal sealed class BackendClient : IAsyncDisposable
{
    private readonly Process process;
    internal event Action<JsonElement>? StateChanged;
    internal event Action<string, string?>? Failed;
    private bool started;

    internal BackendClient()
    {
        var path = Path.Combine(AppContext.BaseDirectory, "ara-backend.exe");
        process = new Process {
            StartInfo = new ProcessStartInfo(path, "--backend") {
                UseShellExecute = false, CreateNoWindow = true,
                RedirectStandardInput = true, RedirectStandardOutput = true,
                RedirectStandardError = true, StandardInputEncoding = new UTF8Encoding(false),
                StandardOutputEncoding = Encoding.UTF8,
                WorkingDirectory = AppContext.BaseDirectory,
            },
        };
    }

    internal void Start()
    {
        process.Start();
        started = true;
        _ = ReadStates();
        _ = process.StandardError.ReadToEndAsync();
    }

    private async Task ReadStates()
    {
        try {
            while (await process.StandardOutput.ReadLineAsync() is { } line) {
                using var document = JsonDocument.Parse(line);
                StateChanged?.Invoke(document.RootElement.Clone());
            }
            if (!disposing) Failed?.Invoke("error.backend_closed", null);
        } catch (Exception error) when (error is IOException or JsonException or InvalidOperationException) {
            if (!disposing) Failed?.Invoke("error.backend_read", error.Message);
        }
    }

    internal void Send(object command)
    {
        try {
            process.StandardInput.WriteLine(JsonSerializer.Serialize(command));
            process.StandardInput.Flush();
        } catch (Exception error) when (error is IOException or InvalidOperationException) {
            if (!disposing) Failed?.Invoke("error.backend_send", error.Message);
        }
    }

    private bool disposing;
    public async ValueTask DisposeAsync()
    {
        disposing = true;
        if (started && !process.HasExited) {
            Send(new { action = "shutdown" });
            try { process.StandardInput.Close(); }
            catch (IOException) { }
            await process.WaitForExitAsync();
        }
        process.Dispose();
    }
}
