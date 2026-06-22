<p align="center">
  <img src="https://cdn.prod.website-files.com/68e09cef90d613c94c3671c0/697e805a9246c7e090054706_logo_horizontal_grey.png" alt="Yeti" width="200" />
</p>

---

# Yeti.Sdk

[![NuGet](https://img.shields.io/badge/nuget-Yeti.Sdk-blue.svg)](https://www.nuget.org/packages/Yeti.Sdk)
[![License](https://img.shields.io/badge/license-Apache--2.0-green.svg)](LICENSE)
[![.NET](https://img.shields.io/badge/.NET-10.0-512BD4.svg)](https://dotnet.microsoft.com/)
[![Tests](https://img.shields.io/badge/tests-xUnit%20%2B%20cargo-success.svg)](#testing)

> The .NET binding for the Yeti SDK: a synchronous C# client that P/Invokes a thin C ABI over the shared `yeti-sdk` Rust core, dialing a Yeti host-rpc endpoint over TLS to read and write tables, run FIQL queries, stream changes, check rate limits, and emit logs — the same one source the Python/Swift/Kotlin (uniffi) and Node/TS (napi) bindings wrap, so the languages cannot drift.

This is a real binding, not a hand-rolled wire client. `Yeti.Sdk` P/Invokes the
`yeti_sdk_dotnet` cdylib, which adapts `yeti-sdk` to a C ABI and adds the
blocking-over-async bridge P/Invoke needs (P/Invoke is synchronous; the core is
async). Widening happens once in `yeti-sdk`; every binding follows on a rebuild
(ADR-025, YTC-411/YTC-520).

---

## Install

```sh
dotnet add package Yeti.Sdk
```

The package bundles the native cdylib under `runtimes/<rid>/native` (e.g.
`osx-arm64`), so adding `Yeti.Sdk` pulls the C ABI library in transparently — no
separate native install.

> NuGet publish is held under YTC-516. Until then, build the package locally with
> [`./build.sh`](build.sh) (it runs `cargo build --release` then
> `dotnet pack csharp/Yeti.Sdk -c Release -o local-nuget`) and add `local-nuget/`
> as a package source.

---

## Quickstart

```csharp
using System.Text;
using Yeti.Sdk;

// Dial a Yeti host-rpc endpoint over TLS (host verified against its certificate).
using var client = Client.Connect("127.0.0.1", 7799);

// persistence/store: tables are first-class on the wire.
client.Store.Put("notes", "greeting", Encoding.UTF8.GetBytes("hello"));
byte[]? value = client.Store.Get("notes", "greeting");   // null on a miss

// Page a large scan without loading it all into memory.
using var cursor = client.Store.OpenScan("notes", "lang-");
foreach (Entry e in cursor.Enumerate(pageSize: 256))
    Console.WriteLine(e.Key);

// telemetry/logs: records land in the peer node's tracing subscriber.
client.Log.Emit(Severity.Info, "app", "done");
```

For a node that presents a certificate signed by a private CA (the dev /
self-host path — e.g. an mkcert root), pin the trust roots instead of the public
WebPKI store:

```csharp
string caPem = File.ReadAllText("rootCA.pem");
using var client = Client.ConnectPinned("localhost:7799", "localhost", caPem);
```

The dial is always TLS-only — there is no plaintext or skip-verify path.

---

## API overview

Every capability hangs off a connected [`Client`](csharp/Yeti.Sdk/Client.cs). The
facades are cheap value wrappers over the shared connection.

| Facade | Source | What it does |
|--------|--------|--------------|
| `client.Store` | [`Store.cs`](csharp/Yeti.Sdk/Store.cs) | `persistence/store`: `Put` / `Get` / `Delete` / `Exists` / `PutIfAbsent` / `CountPrefix`, the batch `GetMany` / `PutMany` / `DeleteMany`, `Scan` / `ScanPrefix`, the paged `OpenScan` cursor, and the FIQL `Query` builder. |
| `client.Log` | [`Log.cs`](csharp/Yeti.Sdk/Log.cs) | `telemetry/logs`: `Emit(severity, target, message, fields?)`. |
| `client.Publisher` | [`Messaging.cs`](csharp/Yeti.Sdk/Messaging.cs) | `messaging/publisher`: `Publish(table, op, key, value)` — fire a change out to a table's subscribers. |
| `client.Subscriber` | [`Messaging.cs`](csharp/Yeti.Sdk/Messaging.cs) | `messaging/subscriber`: `Subscribe(table, filter?)` → a `Subscription` you drain with `Next()` / `Enumerate()`. |
| `client.RateLimit` | [`RateLimit.cs`](csharp/Yeti.Sdk/RateLimit.cs) | `ingress/rate-limit`: `Check(bucket, key)` → a `RateDecision` (`Allowed`, `Remaining`, `RetryAfterMs`). |

Streaming and stateful resources (`ScanCursor`, `Query`, `RecordStream`,
`Subscription`) are `IDisposable` — `using` them, or `Close()` an abandoned one
early; otherwise the peer reaps its side when the connection drops. Fallible
calls throw [`YetiException`](csharp/Yeti.Sdk/YetiException.cs), whose `Kind`
(`Connection` / `Remote` / `Codec` / `NullArgument` / `Utf8`) mirrors the shared
core's error class.

### How it fits together

```
Yeti.Sdk (C#)  ──P/Invoke──▶  yeti_sdk_dotnet (cdylib, C ABI)  ──▶  yeti-sdk (Rust core)  ──TLS──▶  Yeti node
```

- [`Cargo.toml`](Cargo.toml) / [`src/`](src) — the `yeti_sdk_dotnet` cdylib: a C ABI adapter over `yeti-sdk`. It owns one process-wide tokio runtime for the blocking-over-async bridge and holds no logic of its own. The crate is split into focused modules: `error`, `runtime`, `buffer`, `handles`, `frame`, and one module per capability (`store`, `cursor`, `query`, `messaging`, `ratelimit`, `log`).
- [`csharp/Yeti.Sdk/`](csharp/Yeti.Sdk) — the idiomatic C# package (one type per file, XML-documented).
- [`csharp/Yeti.Sdk.UnitTests/`](csharp/Yeti.Sdk.UnitTests) — xUnit coverage of the server-free logic (the `Wire` codec, value types, error mapping).
- [`csharp/Yeti.Sdk.Tests/`](csharp/Yeti.Sdk.Tests) — an end-to-end round-trip against a live `yeti-host-rpc-server`.

The cdylib's C ABI exposes opaque handles (`Client`, `ScanCursor`, …), owned byte
buffers (`YetiBuf`, released by `yeti_buf_free`), and an `i32` status per
fallible call with the message via a thread-local `yeti_last_error`. Collection
arguments and results cross as length-framed buffers (little-endian); that
framing is the FFI's own, not the Yeti wire protocol (which lives in the Rust
core).

---

## Testing

**Unit tests** (no server, no native library — pure managed logic):

```sh
dotnet test csharp/Yeti.Sdk.UnitTests
```

These pin the `Wire` length-framed codec that mirrors the Rust `frame` module
(its byte layout is the contract both binding halves share), the public value
types, and the `YetiException` status mapping.

**Rust unit tests** (the cdylib's pure framing + error logic):

```sh
cargo test
```

**End-to-end round-trip** against a live node — drives the full Store surface
plus `Log.Emit` through P/Invoke, proving the binding shares the `yeti-sdk` core:

```sh
# from the repo root: the canonical demo store server
cargo build -p yeti-host-rpc --bin yeti-host-rpc-server
./target/debug/yeti-host-rpc-server 127.0.0.1:7799 &

dotnet run --project csharp/Yeti.Sdk.Tests -- 7799
# -> OK: full capability surface round-trip via P/Invoke .NET binding
```

---

## License

Apache-2.0. See [LICENSE](LICENSE).
