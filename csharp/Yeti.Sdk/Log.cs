using System;
using System.Collections.Generic;

namespace Yeti.Sdk;

/// Typed logging facade over `telemetry/logs` — records land in the peer node's
/// `tracing` subscriber, attributed to this caller.
public sealed class Log
{
    private readonly IntPtr _handle;

    internal Log(IntPtr handle) => _handle = handle;

    /// Ship one log record (fire-and-acknowledge).
    public void Emit(
        Severity severity,
        string target,
        string message,
        IReadOnlyList<KeyValuePair<string, string>>? fields = null)
    {
        fields ??= Array.Empty<KeyValuePair<string, string>>();
        var frame = Wire.EncodeFields(fields);
        YetiException.Check(NativeMethods.yeti_log_emit(
            _handle, (byte)severity, target, message, frame, (UIntPtr)frame.Length));
    }
}
