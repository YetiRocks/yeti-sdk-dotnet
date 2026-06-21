using System;

namespace Yeti.Sdk;

/// A `(key, value)` pair — the record for batch ops, scans, and cursor pages.
public sealed class Entry
{
    /// The record key.
    public string Key { get; }
    /// The raw value bytes.
    public byte[] Value { get; }

    /// Construct an entry.
    public Entry(string key, byte[] value)
    {
        Key = key;
        Value = value;
    }
}

/// One change delivered over a <see cref="Subscription"/> — the decoded
/// `pubsub-event` the peer fans out to a table's subscribers.
public sealed class PubsubEvent
{
    /// The `pubsub-op`: `0` create, `1` update, `2` delete.
    public byte Op { get; }
    /// The record key the change applies to.
    public string Key { get; }
    /// The record value bytes (empty for a delete).
    public byte[] Value { get; }
    /// The event time, epoch milliseconds.
    public ulong TimestampMs { get; }

    /// Construct a pubsub event.
    public PubsubEvent(byte op, string key, byte[] value, ulong timestampMs)
    {
        Op = op;
        Key = key;
        Value = value;
        TimestampMs = timestampMs;
    }
}

/// The outcome of a rate-limit <see cref="RateLimit.Check"/> — whether a token
/// was available and consumed, the tokens left, and a retry hint when denied.
public sealed class RateDecision
{
    /// Whether a token was available and consumed.
    public bool Allowed { get; }
    /// Tokens left after this check.
    public uint Remaining { get; }
    /// Suggested wait before retrying when denied (`0` when allowed).
    public uint RetryAfterMs { get; }

    /// Construct a rate decision.
    public RateDecision(bool allowed, uint remaining, uint retryAfterMs)
    {
        Allowed = allowed;
        Remaining = remaining;
        RetryAfterMs = retryAfterMs;
    }
}

/// Log severities, mirroring the wire's integer encoding.
public enum Severity : byte
{
    /// Finest-grained diagnostic detail.
    Trace = 0,
    /// Debug-level detail.
    Debug = 1,
    /// Routine information.
    Info = 2,
    /// Something unexpected but recoverable.
    Warn = 3,
    /// An error.
    Error = 4,
}

/// One connection to a Yeti host-rpc endpoint. <see cref="Store"/> and
/// <see cref="Log"/> derive capability facades that share this connection.
/// A thin P/Invoke wrapper over the shared yeti-sdk-client core (ADR-025);
/// the same implementation the uniffi (Python/Swift/Kotlin) and napi (Node/TS)
/// bindings wrap — one source, no drift.
public sealed class Client : IDisposable
{
    private IntPtr _handle;

    private Client(IntPtr handle) => _handle = handle;

    /// Connect to a Yeti host-rpc endpoint over TLS.
    ///
    /// <paramref name="serverName"/> is the hostname verified against the peer's
    /// leaf certificate. The dial is TLS-only (the SDK <c>connect</c> has no
    /// plaintext path): trust is the public WebPKI root store, so the peer must
    /// present a certificate chaining to a public CA — mirroring
    /// <c>yeti-sdk-node</c>'s minimal <c>connect(addr, serverName)</c> surface.
    public static Client Connect(string address, string serverName)
    {
        YetiException.Check(NativeMethods.yeti_connect(address, serverName, out IntPtr handle));
        return new Client(handle);
    }

    /// Connect to `host:port`, verifying the peer certificate against
    /// <paramref name="host"/> as the TLS server name.
    public static Client Connect(string host, int port) => Connect($"{host}:{port}", host);

    /// Connect to a Yeti host-rpc endpoint over TLS, trusting exactly the CA
    /// cert(s) in <paramref name="caCertPem"/> instead of the public WebPKI root
    /// store — the dev / self-host path where the node presents a certificate
    /// signed by a private CA (e.g. an mkcert root) that the public roots reject.
    ///
    /// <paramref name="serverName"/> is the hostname verified against the peer's
    /// leaf certificate. The dial stays TLS-only (no plaintext, no skip-verify
    /// path): a bad CA PEM or an untrusted peer fails. Use <see cref="Connect(string, string)"/>
    /// for a peer whose certificate chains to a public CA.
    public static Client ConnectPinned(string address, string serverName, string caCertPem)
    {
        YetiException.Check(
            NativeMethods.yeti_connect_pinned(address, serverName, caCertPem, out IntPtr handle));
        return new Client(handle);
    }

    /// The `persistence/store` capability over this connection.
    public Store Store => new Store(Handle);

    /// The `telemetry/logs` capability over this connection.
    public Log Log => new Log(Handle);

    /// The `messaging/publisher` capability over this connection — fire a
    /// change out to a table's subscribers on the peer.
    public Publisher Publisher => new Publisher(Handle);

    /// The `messaging/subscriber` capability over this connection — open a
    /// table's update stream on the peer and drain its events.
    public Subscriber Subscriber => new Subscriber(Handle);

    /// The `ingress/rate-limit` capability over this connection — consume a
    /// token from the peer's `(bucket, key)` slot.
    public RateLimit RateLimit => new RateLimit(Handle);

    internal IntPtr Handle =>
        _handle != IntPtr.Zero ? _handle : throw new ObjectDisposedException(nameof(Client));

    /// Close the connection and release the native handle.
    public void Dispose()
    {
        if (_handle != IntPtr.Zero)
        {
            NativeMethods.yeti_client_free(_handle);
            _handle = IntPtr.Zero;
        }
    }
}
