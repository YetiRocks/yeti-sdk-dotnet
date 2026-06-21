using System;
using System.Collections.Generic;

namespace Yeti.Sdk;

/// Typed persistence facade over the canonical table-aware `persistence/store`
/// contract. Tables are first-class on the wire; on a production node a table
/// must exist in the deployment's schema.
public sealed class Store
{
    private readonly IntPtr _handle;

    internal Store(IntPtr handle) => _handle = handle;

    /// Store `value` under `(table, key)`.
    public void Put(string table, string key, byte[] value)
    {
        YetiException.Check(NativeMethods.yeti_store_put(
            _handle, table, key, value, (UIntPtr)value.Length));
    }

    /// Fetch the bytes under `(table, key)`, or `null` if absent.
    public byte[]? Get(string table, string key)
    {
        YetiException.Check(NativeMethods.yeti_store_get(
            _handle, table, key, out var buf, out int found));
        byte[] bytes = NativeMethods.TakeBuf(buf);
        return found != 0 ? bytes : null;
    }

    /// Delete `(table, key)`; returns whether the key existed.
    public bool Delete(string table, string key)
    {
        YetiException.Check(NativeMethods.yeti_store_delete(_handle, table, key, out int r));
        return r != 0;
    }

    /// Whether `(table, key)` is present.
    public bool Exists(string table, string key)
    {
        YetiException.Check(NativeMethods.yeti_store_exists(_handle, table, key, out int r));
        return r != 0;
    }

    /// Store `value` under `(table, key)` only if absent; returns whether it
    /// was inserted.
    public bool PutIfAbsent(string table, string key, byte[] value)
    {
        YetiException.Check(NativeMethods.yeti_store_put_if_absent(
            _handle, table, key, value, (UIntPtr)value.Length, out int inserted));
        return inserted != 0;
    }

    /// Count the keys under `table` starting with `prefix`.
    public uint CountPrefix(string table, string prefix)
    {
        YetiException.Check(NativeMethods.yeti_store_count_prefix(
            _handle, table, prefix, out uint count));
        return count;
    }

    /// List the keys under `table` starting with `prefix`.
    public List<string> Scan(string table, string prefix)
    {
        YetiException.Check(NativeMethods.yeti_store_scan(_handle, table, prefix, out var buf));
        return Wire.DecodeKeys(NativeMethods.TakeBuf(buf));
    }

    /// List `(key, value)` entries under `table` starting with `prefix`.
    public List<Entry> ScanPrefix(string table, string prefix)
    {
        YetiException.Check(NativeMethods.yeti_store_scan_prefix(_handle, table, prefix, out var buf));
        return Wire.DecodeEntries(NativeMethods.TakeBuf(buf));
    }

    /// Fetch many keys at once; one slot per requested key, in order, `null`
    /// where absent.
    public List<byte[]?> GetMany(string table, IReadOnlyList<string> keys)
    {
        var frame = Wire.EncodeKeys(keys);
        YetiException.Check(NativeMethods.yeti_store_get_many(
            _handle, table, frame, (UIntPtr)frame.Length, out var buf));
        return Wire.DecodeValues(NativeMethods.TakeBuf(buf));
    }

    /// Store many `(key, value)` entries under `table` in one call.
    public void PutMany(string table, IReadOnlyList<Entry> entries)
    {
        var frame = Wire.EncodeEntries(entries);
        YetiException.Check(NativeMethods.yeti_store_put_many(
            _handle, table, frame, (UIntPtr)frame.Length));
    }

    /// Delete many keys under `table`; returns how many existed and were removed.
    public uint DeleteMany(string table, IReadOnlyList<string> keys)
    {
        var frame = Wire.EncodeKeys(keys);
        YetiException.Check(NativeMethods.yeti_store_delete_many(
            _handle, table, frame, (UIntPtr)frame.Length, out uint removed));
        return removed;
    }

    /// Open a paged scan cursor over `(table, prefix)` — the server holds the
    /// scan as a connection-scoped resource and <see cref="ScanCursor.Next"/>
    /// pulls pages, bounding message sizes for large scans.
    public ScanCursor OpenScan(string table, string prefix)
    {
        YetiException.Check(NativeMethods.yeti_store_open_scan(
            _handle, table, prefix, out IntPtr cursor));
        return new ScanCursor(cursor);
    }

    /// Open a FIQL filter <see cref="Sdk.Query"/> over `(table, fiql)` — the peer
    /// holds the query as a connection-scoped resource. Refine it with
    /// <see cref="Sdk.Query.SortBy"/> / <see cref="Sdk.Query.Limit"/> /
    /// <see cref="Sdk.Query.Offset"/>, then materialize it with
    /// <see cref="Sdk.Query.Execute"/> / <see cref="Sdk.Query.Count"/> /
    /// <see cref="Sdk.Query.Each"/>.
    public Query Query(string table, string fiql)
    {
        YetiException.Check(NativeMethods.yeti_store_open_query(
            _handle, table, fiql, out IntPtr query));
        return new Query(query);
    }
}
