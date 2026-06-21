using System;
using System.Collections.Generic;

namespace Yeti.Sdk;

/// Fire-and-forget publish facade over `messaging/publisher` — fans a change out
/// to a table's subscribers on the peer node. Derive via
/// <see cref="Client.Publisher"/>. The streaming sibling is
/// <see cref="Subscriber"/>: a publish on one peer reaches a subscribe on the
/// same peer through its pubsub fabric.
public sealed class Publisher
{
    private readonly IntPtr _handle;

    internal Publisher(IntPtr handle) => _handle = handle;

    /// Fire a change out to a table's subscribers (fire-and-forget). `op` is the
    /// `pubsub-op`: <see cref="PubsubOp.Create"/> / <see cref="PubsubOp.Update"/>
    /// / <see cref="PubsubOp.Delete"/>.
    public void Publish(string table, byte op, string key, byte[] value)
    {
        YetiException.Check(NativeMethods.yeti_publish(
            _handle, table, op, key, value, (UIntPtr)value.Length));
    }

    /// As <see cref="Publish(string, byte, string, byte[])"/> with a typed `op`.
    public void Publish(string table, PubsubOp op, string key, byte[] value) =>
        Publish(table, (byte)op, key, value);
}

/// The `pubsub-op` carried by a publish and a <see cref="PubsubEvent"/>.
public enum PubsubOp : byte
{
    /// A record was created.
    Create = 0,
    /// A record was updated.
    Update = 1,
    /// A record was deleted.
    Delete = 2,
}

/// Subscribe facade over `messaging/subscriber` — opens a table's update stream
/// on the peer. Derive via <see cref="Client.Subscriber"/>. The streaming
/// sibling of <see cref="Publisher"/>.
public sealed class Subscriber
{
    private readonly IntPtr _handle;

    internal Subscriber(IntPtr handle) => _handle = handle;

    /// Open a table's update stream on the peer. `filter` is an optional
    /// server-side FIQL expression — pass `null` to subscribe to every change.
    public Subscription Subscribe(string table, string? filter = null)
    {
        YetiException.Check(NativeMethods.yeti_subscribe(
            _handle, table, filter, out IntPtr subscription));
        return new Subscription(subscription);
    }
}

/// A remote subscription — drains a peer-held `subscribe` stream, one decoded
/// <see cref="PubsubEvent"/> per change. <see cref="Dispose"/> an abandoned one
/// to release the local receiver; the peer reaps its side when the connection
/// drops.
public sealed class Subscription : IDisposable
{
    private IntPtr _handle;
    private bool _done;

    internal Subscription(IntPtr handle) => _handle = handle;

    /// Pull the next event. `null` once the peer closes the stream.
    public PubsubEvent? Next()
    {
        if (_done) return null;
        var h = _handle != IntPtr.Zero ? _handle : throw new ObjectDisposedException(nameof(Subscription));
        YetiException.Check(NativeMethods.yeti_subscription_next(
            h, out byte op, out var keyBuf, out var valueBuf, out ulong ts, out int done));
        if (done != 0)
        {
            _done = true;
            NativeMethods.TakeBuf(keyBuf);
            NativeMethods.TakeBuf(valueBuf);
            return null;
        }
        byte[] keyBytes = NativeMethods.TakeBuf(keyBuf);
        byte[] value = NativeMethods.TakeBuf(valueBuf);
        string key = System.Text.Encoding.UTF8.GetString(keyBytes);
        return new PubsubEvent(op, key, value, ts);
    }

    /// Stream every event until the peer closes the subscription.
    public IEnumerable<PubsubEvent> Enumerate()
    {
        for (PubsubEvent? ev = Next(); ev is not null; ev = Next())
        {
            yield return ev;
        }
    }

    /// Free the native handle, releasing the local receiver.
    public void Dispose()
    {
        if (_handle == IntPtr.Zero) return;
        NativeMethods.yeti_subscription_free(_handle);
        _handle = IntPtr.Zero;
    }
}
