using System;

namespace Yeti.Sdk;

/// The error class a Yeti SDK call surfaces, mirroring the shared core's
/// ClientError (connection / remote / codec).
public enum YetiErrorKind
{
    /// The connection could not be established or was lost.
    Connection = 1,
    /// The remote replied with an error frame (or refused the op).
    Remote = 2,
    /// A request/response payload could not be encoded or decoded.
    Codec = 3,
    /// A null/invalid argument was passed across the binding.
    NullArgument = 4,
    /// A string argument was not valid UTF-8.
    Utf8 = 5,
}

/// Raised when a Yeti SDK call fails. <see cref="Kind"/> carries the class.
public sealed class YetiException : Exception
{
    /// The error class.
    public YetiErrorKind Kind { get; }

    internal YetiException(int code, string message)
        : base(message) => Kind = (YetiErrorKind)code;

    // Throw the last-error from the native layer for a non-zero status code.
    internal static void Check(int code)
    {
        if (code != 0)
        {
            throw new YetiException(code, NativeMethods.LastError());
        }
    }
}
