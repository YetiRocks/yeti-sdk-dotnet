# yeti-sdk-dotnet

The **.NET binding** for the Yeti SDK: a P/Invoke wrapper over the shared
`yeti-sdk` Rust core (ADR-025, YTC-411/YTC-520). The same one source the
uniffi bindings (Python/Swift/Kotlin) and the napi binding (Node/TS) wrap, so
the languages cannot drift — widening happens in `yeti-sdk` and every
binding follows on a rebuild.

This is a real binding, not a hand-rolled wire client; the `Yeti.Sdk` C# package
P/Invokes a thin C ABI on the core.

## Layout

- `Cargo.toml` / `src/lib.rs` — the `yeti_sdk_dotnet` **cdylib**: a C ABI
  adapter over `yeti-sdk` plus the blocking-over-async bridge P/Invoke
  needs (P/Invoke is synchronous; the core is async). It owns one process-wide
  tokio runtime and forbids no logic of its own.
- `csharp/Yeti.Sdk/` — the idiomatic C# package: `Client.Connect(...)`,
  `client.Store` (full canonical `persistence/store` surface + the `open-scan`
  cursor) and `client.Log` (`telemetry/logs`). `ScanCursor.Enumerate()` is the
  streaming helper (the synchronous analogue of the `IAsyncEnumerable` surface
  the streaming ops will grow into).
- `csharp/Yeti.Sdk.Tests/` — an end-to-end round-trip against a live
  `yeti-host-rpc-server` (exit-code test, no framework dependency).

## ABI

The cdylib exposes opaque handles (`Client`, `ScanCursor`), owned byte buffers
(`YetiBuf`, released by `yeti_buf_free`), and an `i32` status per fallible call
with the message via a thread-local `yeti_last_error`. Collection arguments and
results cross as length-framed buffers (little-endian); this framing is the
FFI's own, not the Yeti wire protocol (which lives in the Rust core).

## Build

```sh
./build.sh
# == cargo build --release  (the cdylib)
#  + dotnet pack csharp/Yeti.Sdk -c Release -o local-nuget  (the NuGet package)
```

The package bundles the native lib under `runtimes/<rid>/native` (e.g.
`osx-arm64`), so a consumer that adds `Yeti.Sdk` gets the cdylib transparently.

**No publish** (NuGet held under YTC-516); `local-nuget/` is a local source
only.

## Round-trip test

```sh
# from the repo root: the canonical demo store server
cargo build -p yeti-host-rpc --bin yeti-host-rpc-server
./target/debug/yeti-host-rpc-server 127.0.0.1:7799 &

dotnet run --project csharp/Yeti.Sdk.Tests -- 7799
# -> OK: full capability surface round-trip via P/Invoke .NET binding
```

## Use it

```csharp
using System.Text;
using Yeti.Sdk;

using var client = Client.Connect("127.0.0.1", 7799);
client.Store.Put("notes", "greeting", Encoding.UTF8.GetBytes("hello"));
byte[]? v = client.Store.Get("notes", "greeting");
client.Log.Emit(Severity.Info, "app", "done");
```
