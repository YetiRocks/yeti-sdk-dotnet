// End-to-end round-trip for the P/Invoke .NET binding (Yeti.Sdk).
// Drives the full Store surface + Log.emit against a live yeti-host-rpc-server
// (canonical contract), proving the binding shares the yeti-sdk-client core
// with the uniffi (Python/Swift/Kotlin) and napi (Node/TS) bindings.
//
// Usage: dotnet run -- <port>   (default 7799)

using System.Text;
using Yeti.Sdk;

int port = args.Length > 0 ? int.Parse(args[0]) : 7799;

byte[] B(string s) => Encoding.UTF8.GetBytes(s);
void AssertEq<T>(T actual, T expected, string what)
{
    if (!EqualityComparer<T>.Default.Equals(actual, expected))
        throw new Exception($"FAIL {what}: expected {expected}, got {actual}");
}
void AssertBytes(byte[]? actual, byte[]? expected, string what)
{
    if (actual is null || expected is null)
    {
        if (!ReferenceEquals(actual, expected) && (actual is null) != (expected is null))
            throw new Exception($"FAIL {what}: null mismatch");
        return;
    }
    if (!actual.AsSpan().SequenceEqual(expected))
        throw new Exception($"FAIL {what}: byte mismatch");
}

using var client = Client.Connect("127.0.0.1", port);
var store = client.Store;

// Self-clean: the server may be shared/long-lived (e.g. the example ran first
// against the same store); remove every key we assert on, including any
// stray lang- keys other clients left behind.
store.DeleteMany("notes", new[] { "greeting" });
store.DeleteMany("notes", store.Scan("notes", "lang-"));
store.DeleteMany("kv", new[] { "k1" });
store.DeleteMany("batch", new[] { "a", "b" });
store.DeleteMany("pages", new[] { "k0", "k1", "k2", "k3", "k4" });

// put / get round-trip with binary value
store.Put("notes", "greeting", B("hello"));
AssertBytes(store.Get("notes", "greeting"), B("hello"), "get(greeting)");

// absent -> null
AssertBytes(store.Get("notes", "absent"), null, "get(absent)");

// exists
AssertEq(store.Exists("notes", "greeting"), true, "exists(greeting)");
AssertEq(store.Exists("notes", "absent"), false, "exists(absent)");

// tables are first-class on the canonical wire: same key, other table
AssertBytes(store.Get("other", "greeting"), null, "get(other/greeting)");

// scan keys by prefix
store.Put("notes", "lang-cs", B("12"));
store.Put("notes", "lang-fs", B("8"));
var keys = store.Scan("notes", "lang-");
keys.Sort();
AssertEq(string.Join(",", keys), "lang-cs,lang-fs", "scan(lang-)");

// delete reports prior existence
AssertEq(store.Delete("notes", "greeting"), true, "delete(greeting) #1");
AssertEq(store.Delete("notes", "greeting"), false, "delete(greeting) #2");

// put_if_absent inserts once, then refuses
AssertEq(store.PutIfAbsent("kv", "k1", B("v1")), true, "putIfAbsent #1");
AssertEq(store.PutIfAbsent("kv", "k1", B("v2")), false, "putIfAbsent #2");
AssertBytes(store.Get("kv", "k1"), B("v1"), "get(kv/k1)");

// put_many / scan_prefix / count_prefix
store.PutMany("batch", new[] { new Entry("a", B("A")), new Entry("b", B("B")) });
var entries = store.ScanPrefix("batch", "");
entries.Sort((x, y) => string.CompareOrdinal(x.Key, y.Key));
AssertEq(entries.Count, 2, "scanPrefix(batch) count");
AssertEq(entries[0].Key, "a", "scanPrefix[0].key");
AssertBytes(entries[0].Value, B("A"), "scanPrefix[0].value");
AssertEq(entries[1].Key, "b", "scanPrefix[1].key");
AssertBytes(entries[1].Value, B("B"), "scanPrefix[1].value");
AssertEq(store.CountPrefix("batch", ""), 2u, "countPrefix(batch)");

// get_many: one slot per key, in order, null where absent
var vals = store.GetMany("batch", new[] { "a", "absent", "b" });
AssertEq(vals.Count, 3, "getMany count");
AssertBytes(vals[0], B("A"), "getMany[0]");
AssertBytes(vals[1], null, "getMany[1]");
AssertBytes(vals[2], B("B"), "getMany[2]");

// delete_many returns how many existed
AssertEq(store.DeleteMany("batch", new[] { "a", "b", "absent" }), 2u, "deleteMany(batch)");

// --- scan cursor (paged pull over a server-held resource) ---
for (int i = 0; i < 5; i++)
    store.Put("pages", $"k{i}", new[] { (byte)i });
using (var cursor = store.OpenScan("pages", "k"))
{
    var pageSizes = new List<int>();
    for (var page = cursor.Next(2); page is not null; page = cursor.Next(2))
    {
        if (page.Count > 2) throw new Exception("FAIL: page larger than max");
        pageSizes.Add(page.Count);
    }
    AssertEq(string.Join(",", pageSizes), "2,2,1", "cursor page sizes");
    // exhausted cursor: Next() stays null
    AssertBytes(cursor.Next(2) is null ? null : Array.Empty<byte>(), null, "cursor exhausted");
}

// Enumerate(): streaming helper pulls every entry
using (var stream = store.OpenScan("pages", "k"))
{
    int n = stream.Enumerate(2).Count();
    AssertEq(n, 5, "cursor enumerate count");
}

// early close releases the server-side resource
using (var early = store.OpenScan("pages", "k"))
{
    var first = early.Next(1);
    AssertEq(first!.Count, 1, "early page size");
    early.Close();
}

// --- telemetry/logs: fire-and-acknowledge into the peer's tracing ---
var log = client.Log;
log.Emit(Severity.Info, "roundtrip", "hello from dotnet",
    new[] { new KeyValuePair<string, string>("lang", "csharp") });
log.Emit(Severity.Warn, "roundtrip", "and a warning");

Console.WriteLine("OK: full capability surface round-trip via P/Invoke .NET binding");
return 0;
