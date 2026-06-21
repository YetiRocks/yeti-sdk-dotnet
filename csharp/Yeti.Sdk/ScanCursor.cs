using System;
using System.Collections.Generic;

namespace Yeti.Sdk;

/// A paged scan cursor over a server-held `open-scan` resource. An exhausted
/// cursor is released server-side automatically; <see cref="Close"/> (or
/// <see cref="Dispose"/>) an abandoned one early — otherwise the server reaps
/// it when the connection drops.
public sealed class ScanCursor : IDisposable
{
    private IntPtr _handle;
    private bool _done;

    internal ScanCursor(IntPtr handle) => _handle = handle;

    /// Pull the next page (up to `max` entries). `null` once exhausted.
    public List<Entry>? Next(uint max)
    {
        if (_done) return null;
        var h = _handle != IntPtr.Zero ? _handle : throw new ObjectDisposedException(nameof(ScanCursor));
        YetiException.Check(NativeMethods.yeti_cursor_next(h, max, out var buf, out int done));
        if (done != 0)
        {
            _done = true;
            NativeMethods.TakeBuf(buf);
            return null;
        }
        return Wire.DecodeEntries(NativeMethods.TakeBuf(buf));
    }

    /// Stream every entry, pulling `pageSize`-bounded pages under the hood.
    /// The idiomatic enumeration over a large scan; the synchronous analogue of
    /// the `IAsyncEnumerable` surface the streaming ops will grow into.
    public IEnumerable<Entry> Enumerate(uint pageSize = 256)
    {
        for (List<Entry>? page = Next(pageSize); page is not null; page = Next(pageSize))
        {
            foreach (var e in page) yield return e;
        }
    }

    /// Release the server-side resource early (idempotent).
    public void Close()
    {
        if (_done || _handle == IntPtr.Zero) return;
        YetiException.Check(NativeMethods.yeti_cursor_close(_handle));
        _done = true;
    }

    /// Close (if still open) and free the native handle.
    public void Dispose()
    {
        if (_handle == IntPtr.Zero) return;
        if (!_done)
        {
            // Best-effort early release; swallow so Dispose never throws.
            try { NativeMethods.yeti_cursor_close(_handle); } catch { /* ignore */ }
        }
        NativeMethods.yeti_cursor_free(_handle);
        _handle = IntPtr.Zero;
    }
}
