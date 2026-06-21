using System;
using System.Runtime.InteropServices;

namespace Yeti.Sdk;

// P/Invoke surface over the yeti-sdk-dotnet cdylib (the C ABI adapter on the
// shared yeti-sdk-client core). Nothing public; the idiomatic wrappers in
// Client/Store/Log/ScanCursor sit on top. The native library name "yeti_sdk_dotnet"
// resolves to libyeti_sdk_dotnet.{dylib,so}/yeti_sdk_dotnet.dll via the
// NuGet runtimes/<rid>/native payload.
internal static class NativeMethods
{
    private const string Lib = "yeti_sdk_dotnet";

    // An owned byte buffer handed back by the library; released by yeti_buf_free.
    [StructLayout(LayoutKind.Sequential)]
    internal struct YetiBuf
    {
        public IntPtr Ptr;
        public UIntPtr Len;
    }

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void yeti_buf_free(YetiBuf buf);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern IntPtr yeti_last_error();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int yeti_connect(
        [MarshalAs(UnmanagedType.LPUTF8Str)] string addr,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string serverName,
        out IntPtr handle);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int yeti_connect_pinned(
        [MarshalAs(UnmanagedType.LPUTF8Str)] string addr,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string serverName,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string caPem,
        out IntPtr handle);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void yeti_client_free(IntPtr handle);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int yeti_store_put(
        IntPtr handle,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string table,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string key,
        byte[] value, UIntPtr valueLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int yeti_store_get(
        IntPtr handle,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string table,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string key,
        out YetiBuf outBuf, out int found);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int yeti_store_delete(
        IntPtr handle,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string table,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string key,
        out int result);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int yeti_store_exists(
        IntPtr handle,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string table,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string key,
        out int result);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int yeti_store_put_if_absent(
        IntPtr handle,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string table,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string key,
        byte[] value, UIntPtr valueLen, out int inserted);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int yeti_store_count_prefix(
        IntPtr handle,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string table,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string prefix,
        out uint count);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int yeti_store_scan(
        IntPtr handle,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string table,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string prefix,
        out YetiBuf outBuf);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int yeti_store_scan_prefix(
        IntPtr handle,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string table,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string prefix,
        out YetiBuf outBuf);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int yeti_store_get_many(
        IntPtr handle,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string table,
        byte[] keys, UIntPtr keysLen, out YetiBuf outBuf);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int yeti_store_put_many(
        IntPtr handle,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string table,
        byte[] entries, UIntPtr entriesLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int yeti_store_delete_many(
        IntPtr handle,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string table,
        byte[] keys, UIntPtr keysLen, out uint removed);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int yeti_store_open_scan(
        IntPtr handle,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string table,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string prefix,
        out IntPtr cursor);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int yeti_cursor_next(
        IntPtr cursor, uint max, out YetiBuf outBuf, out int done);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int yeti_cursor_close(IntPtr cursor);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void yeti_cursor_free(IntPtr cursor);

    // The outcome of a rate-limit check; mirrors the C ABI's YetiRateDecision.
    [StructLayout(LayoutKind.Sequential)]
    internal struct YetiRateDecision
    {
        [MarshalAs(UnmanagedType.U1)] public bool Allowed;
        public uint Remaining;
        public uint RetryAfterMs;
    }

    // --- query: FIQL filter builder ---

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int yeti_store_open_query(
        IntPtr handle,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string table,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string fiql,
        out IntPtr query);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int yeti_query_sort_by(
        IntPtr query,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string field,
        [MarshalAs(UnmanagedType.U1)] bool ascending);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int yeti_query_limit(IntPtr query, uint n);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int yeti_query_offset(IntPtr query, uint n);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int yeti_query_execute(IntPtr query, out YetiBuf outBuf);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int yeti_query_count(IntPtr query, out uint count);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int yeti_query_each(IntPtr query, out IntPtr stream);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int yeti_query_close(IntPtr query);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void yeti_query_free(IntPtr query);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int yeti_record_stream_next(
        IntPtr stream, out YetiBuf outBuf, out int done);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void yeti_record_stream_free(IntPtr stream);

    // --- messaging: publish / subscribe ---

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int yeti_publish(
        IntPtr handle,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string table,
        byte op,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string key,
        byte[] value, UIntPtr valueLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int yeti_subscribe(
        IntPtr handle,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string table,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string? filter,
        out IntPtr subscription);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int yeti_subscription_next(
        IntPtr subscription,
        out byte op,
        out YetiBuf key,
        out YetiBuf value,
        out ulong timestampMs,
        out int done);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern void yeti_subscription_free(IntPtr subscription);

    // --- ingress: rate-limit ---

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int yeti_ratelimit_check(
        IntPtr handle,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string bucket,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string key,
        out YetiRateDecision outDecision);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    internal static extern int yeti_log_emit(
        IntPtr handle, byte severity,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string target,
        [MarshalAs(UnmanagedType.LPUTF8Str)] string message,
        byte[] fields, UIntPtr fieldsLen);

    // Copy out an owned buffer and release the native allocation.
    internal static byte[] TakeBuf(YetiBuf buf)
    {
        if (buf.Ptr == IntPtr.Zero || (ulong)buf.Len == 0)
        {
            if (buf.Ptr != IntPtr.Zero) yeti_buf_free(buf);
            return Array.Empty<byte>();
        }
        int n = checked((int)(ulong)buf.Len);
        var managed = new byte[n];
        Marshal.Copy(buf.Ptr, managed, 0, n);
        yeti_buf_free(buf);
        return managed;
    }

    internal static string LastError()
    {
        IntPtr p = yeti_last_error();
        return p == IntPtr.Zero ? "unknown error" : Marshal.PtrToStringUTF8(p) ?? "unknown error";
    }
}
