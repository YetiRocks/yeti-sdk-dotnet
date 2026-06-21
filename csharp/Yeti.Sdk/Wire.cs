using System;
using System.Buffers.Binary;
using System.Collections.Generic;
using System.IO;
using System.Text;

namespace Yeti.Sdk;

// The length-framed encoding the C ABI uses for collection arguments/results.
// All integers little-endian, matching the Rust frame_*/parse_* helpers in
// yeti-sdk-dotnet's lib.rs. This is the FFI's own framing — not the Yeti wire
// protocol (which lives in the Rust core).
internal static class Wire
{
    // u32 count, then per key: u32 len + utf8 bytes.
    internal static byte[] EncodeKeys(IReadOnlyList<string> keys)
    {
        using var ms = new MemoryStream();
        WriteU32(ms, (uint)keys.Count);
        foreach (var k in keys)
        {
            var b = Encoding.UTF8.GetBytes(k);
            WriteU32(ms, (uint)b.Length);
            ms.Write(b, 0, b.Length);
        }
        return ms.ToArray();
    }

    // u32 count, then per entry: u32 klen + key utf8, u32 vlen + value bytes.
    internal static byte[] EncodeEntries(IReadOnlyList<Entry> entries)
    {
        using var ms = new MemoryStream();
        WriteU32(ms, (uint)entries.Count);
        foreach (var e in entries)
        {
            var k = Encoding.UTF8.GetBytes(e.Key);
            WriteU32(ms, (uint)k.Length);
            ms.Write(k, 0, k.Length);
            WriteU32(ms, (uint)e.Value.Length);
            ms.Write(e.Value, 0, e.Value.Length);
        }
        return ms.ToArray();
    }

    // u32 count, then per field: u32 klen + key, u32 vlen + value (both utf8).
    internal static byte[] EncodeFields(IReadOnlyList<KeyValuePair<string, string>> fields)
    {
        using var ms = new MemoryStream();
        WriteU32(ms, (uint)fields.Count);
        foreach (var f in fields)
        {
            var k = Encoding.UTF8.GetBytes(f.Key);
            WriteU32(ms, (uint)k.Length);
            ms.Write(k, 0, k.Length);
            var v = Encoding.UTF8.GetBytes(f.Value);
            WriteU32(ms, (uint)v.Length);
            ms.Write(v, 0, v.Length);
        }
        return ms.ToArray();
    }

    // entries frame -> list of (key, value).
    internal static List<Entry> DecodeEntries(byte[] buf)
    {
        int off = 0;
        uint count = ReadU32(buf, ref off);
        var entries = new List<Entry>((int)count);
        for (uint i = 0; i < count; i++)
        {
            int klen = (int)ReadU32(buf, ref off);
            string key = Encoding.UTF8.GetString(buf, off, klen);
            off += klen;
            int vlen = (int)ReadU32(buf, ref off);
            var value = new byte[vlen];
            Array.Copy(buf, off, value, 0, vlen);
            off += vlen;
            entries.Add(new Entry(key, value));
        }
        return entries;
    }

    // keys frame -> list of string.
    internal static List<string> DecodeKeys(byte[] buf)
    {
        int off = 0;
        uint count = ReadU32(buf, ref off);
        var keys = new List<string>((int)count);
        for (uint i = 0; i < count; i++)
        {
            int klen = (int)ReadU32(buf, ref off);
            keys.Add(Encoding.UTF8.GetString(buf, off, klen));
            off += klen;
        }
        return keys;
    }

    // values frame (get_many) -> list of byte[]? (null where absent).
    internal static List<byte[]?> DecodeValues(byte[] buf)
    {
        int off = 0;
        uint count = ReadU32(buf, ref off);
        var values = new List<byte[]?>((int)count);
        for (uint i = 0; i < count; i++)
        {
            byte present = buf[off++];
            if (present == 0)
            {
                values.Add(null);
                continue;
            }
            int vlen = (int)ReadU32(buf, ref off);
            var value = new byte[vlen];
            Array.Copy(buf, off, value, 0, vlen);
            off += vlen;
            values.Add(value);
        }
        return values;
    }

    private static void WriteU32(MemoryStream ms, uint n)
    {
        Span<byte> b = stackalloc byte[4];
        BinaryPrimitives.WriteUInt32LittleEndian(b, n);
        ms.Write(b);
    }

    private static uint ReadU32(byte[] buf, ref int off)
    {
        uint v = BinaryPrimitives.ReadUInt32LittleEndian(buf.AsSpan(off, 4));
        off += 4;
        return v;
    }
}
