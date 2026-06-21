using System;
using System.Collections.Generic;

namespace Yeti.Sdk;

/// A FIQL filter query held as a connection-scoped resource on the peer
/// (<see cref="Store.Query"/>). <see cref="SortBy"/>/<see cref="Limit"/>/
/// <see cref="Offset"/> refine the builder; <see cref="Execute"/> materializes
/// the matched records (each as the bytes the SDK decodes), <see cref="Count"/>
/// returns the match count, and <see cref="Each"/> streams the records one at a
/// time. The handle persists across terminal calls (you can <see cref="Execute"/>
/// then <see cref="Count"/> the same query); <see cref="Close"/> (or
/// <see cref="Dispose"/>) an abandoned one early — otherwise the peer reaps it
/// when the connection drops.
public sealed class Query : IDisposable
{
    private IntPtr _handle;
    private bool _closed;

    internal Query(IntPtr handle) => _handle = handle;

    private IntPtr Handle =>
        _handle != IntPtr.Zero ? _handle : throw new ObjectDisposedException(nameof(Query));

    /// Add a sort key (applied in call order). `ascending` is the direction.
    public void SortBy(string field, bool ascending)
    {
        YetiException.Check(NativeMethods.yeti_query_sort_by(Handle, field, ascending));
    }

    /// Cap the number of records this query returns.
    public void Limit(uint n)
    {
        YetiException.Check(NativeMethods.yeti_query_limit(Handle, n));
    }

    /// Skip the first `n` matched records.
    public void Offset(uint n)
    {
        YetiException.Check(NativeMethods.yeti_query_offset(Handle, n));
    }

    /// Materialize the matched records, each as the raw bytes the SDK decodes.
    /// The handle persists; you may <see cref="Execute"/> then <see cref="Count"/>
    /// the same query.
    public List<byte[]> Execute()
    {
        YetiException.Check(NativeMethods.yeti_query_execute(Handle, out var buf));
        var entries = Wire.DecodeEntries(NativeMethods.TakeBuf(buf));
        var rows = new List<byte[]>(entries.Count);
        foreach (var e in entries) rows.Add(e.Value);
        return rows;
    }

    /// Count the matched records.
    public uint Count()
    {
        YetiException.Check(NativeMethods.yeti_query_count(Handle, out uint count));
        return count;
    }

    /// Open the streaming variant of <see cref="Execute"/> — a
    /// <see cref="RecordStream"/> drained one record at a time.
    public RecordStream Each()
    {
        YetiException.Check(NativeMethods.yeti_query_each(Handle, out IntPtr stream));
        return new RecordStream(stream);
    }

    /// Release the peer-side query resource early (idempotent).
    public void Close()
    {
        if (_closed || _handle == IntPtr.Zero) return;
        YetiException.Check(NativeMethods.yeti_query_close(_handle));
        _closed = true;
    }

    /// Close (if still open) and free the native handle.
    public void Dispose()
    {
        if (_handle == IntPtr.Zero) return;
        if (!_closed)
        {
            // Best-effort early release; swallow so Dispose never throws.
            try { NativeMethods.yeti_query_close(_handle); } catch { /* ignore */ }
        }
        NativeMethods.yeti_query_free(_handle);
        _handle = IntPtr.Zero;
    }
}

/// A record stream — drains a peer-held <see cref="Query.Each"/>, one decoded
/// record (raw bytes) per element. The synchronous analogue of the
/// `IAsyncEnumerable` surface the streaming ops will grow into.
public sealed class RecordStream : IDisposable
{
    private IntPtr _handle;
    private bool _done;

    internal RecordStream(IntPtr handle) => _handle = handle;

    /// Pull the next record. `null` once the peer closes the stream.
    public byte[]? Next()
    {
        if (_done) return null;
        var h = _handle != IntPtr.Zero ? _handle : throw new ObjectDisposedException(nameof(RecordStream));
        YetiException.Check(NativeMethods.yeti_record_stream_next(h, out var buf, out int done));
        if (done != 0)
        {
            _done = true;
            NativeMethods.TakeBuf(buf);
            return null;
        }
        return NativeMethods.TakeBuf(buf);
    }

    /// Stream every record until the peer closes it.
    public IEnumerable<byte[]> Enumerate()
    {
        for (byte[]? rec = Next(); rec is not null; rec = Next())
        {
            yield return rec;
        }
    }

    /// Free the native handle. The stream has no peer-side teardown of its own.
    public void Dispose()
    {
        if (_handle == IntPtr.Zero) return;
        NativeMethods.yeti_record_stream_free(_handle);
        _handle = IntPtr.Zero;
    }
}
