using System.IO;
using uniffi.goby_core;

namespace Goby;

/// The library's storage: each key a file under the notes folder, as `core/cxx/src/files.rs` does it.
sealed class FileHost(string root) : LibraryHost {
    // One write or removal at a time: a folder emptied by one mustn't go while another puts a file in it.
    readonly Lock _lock = new();

    string PathOf(string key) => Path.Combine(root, key.Replace('/', Path.DirectorySeparatorChar));

    public byte[]? Load(string key) => File.Exists(PathOf(key)) ? File.ReadAllBytes(PathOf(key)) : null;

    public string[] Keys(string prefix) {
        var folder = PathOf(prefix.Contains('/') ? prefix[..prefix.LastIndexOf('/')] : "");
        if (!Directory.Exists(folder)) return [];
        return [.. Directory.EnumerateFiles(folder, "*", SearchOption.AllDirectories)
            .Select(f => Path.GetRelativePath(root, f).Replace(Path.DirectorySeparatorChar, '/'))
            .Where(k => k.StartsWith(prefix, StringComparison.Ordinal) && !k.Split('/').Any(part => part.StartsWith('.')))];
    }

    public Stored[] LoadPrefix(string prefix) =>
        [.. Keys(prefix).Select(k => (Key: k, Data: Load(k))).Where(s => s.Data is not null).Select(s => new Stored(s.Key, s.Data!))];

    public void Put(string key, byte[] data) {
        lock (_lock) {
            var path = PathOf(key);
            var beside = Path.Combine(Path.GetDirectoryName(path)!, $".{Path.GetFileName(path)}.tmp");
            // shortcut: a failed write is only logged, as in the Qt app; tell the person when there's a real app.
            try {
                Directory.CreateDirectory(Path.GetDirectoryName(path)!);
                File.WriteAllBytes(beside, data);
                File.Move(beside, path, overwrite: true);
            } catch (Exception e) when (e is IOException or UnauthorizedAccessException) { Console.Error.WriteLine($"Goby: couldn't write {key}: {e.Message}"); }
        }
    }

    public void Remove(string key) {
        lock (_lock) {
            var path = PathOf(key);
            if (!File.Exists(path)) return;
            try {
                File.Delete(path);
                // The folders it was in go once they're empty.
                for (var d = Path.GetDirectoryName(path)!; d != root && !Directory.EnumerateFileSystemEntries(d).Any(); d = Path.GetDirectoryName(d)!) Directory.Delete(d);
            } catch (Exception e) when (e is IOException or UnauthorizedAccessException) { Console.Error.WriteLine($"Goby: couldn't remove {key}: {e.Message}"); }
        }
    }

    public string StampText(string date, string kind) => date;

    public string[] LegacyIds() => [.. Directory.EnumerateFiles(root, "*.json").Select(f => Path.GetFileNameWithoutExtension(f)!).Where(n => !n.StartsWith('.'))];
    public string? ReadLegacy(string id) => File.Exists(PathOf($"{id}.json")) ? File.ReadAllText(PathOf($"{id}.json")) : null;
    public void BackupLegacy(string id) {
        Directory.CreateDirectory(PathOf("json-backup"));
        try { File.Move(PathOf($"{id}.json"), PathOf($"json-backup/{id}.json"), overwrite: true); }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { Console.Error.WriteLine($"Goby: couldn't back up {id}.json: {e.Message}"); }
    }

    public void Changed(string id, string? note) { }
    public void LinksChanged(string[] ids) { }
}
