using Xunit;
using Yeti.Sdk;

namespace Yeti.Sdk.UnitTests;

/// Coverage of <see cref="YetiException"/>'s status mapping and the success
/// short-circuit in <see cref="YetiException.Check"/>. The non-zero path reads
/// the native last-error string, which needs the cdylib, so that round-trip is
/// proven by the end-to-end Yeti.Sdk.Tests project; here we pin the pure
/// managed behavior: a zero status never throws, and each code maps to its
/// <see cref="YetiErrorKind"/>.
public class YetiExceptionTests
{
    [Fact]
    public void Check_OnSuccessStatus_DoesNotThrow()
    {
        var ex = Record.Exception(() => YetiException.Check(0));
        Assert.Null(ex);
    }

    [Theory]
    [InlineData(1, YetiErrorKind.Connection)]
    [InlineData(2, YetiErrorKind.Remote)]
    [InlineData(3, YetiErrorKind.Codec)]
    [InlineData(4, YetiErrorKind.NullArgument)]
    [InlineData(5, YetiErrorKind.Utf8)]
    public void Kind_MapsEachStatusCodeToItsErrorKind(int code, YetiErrorKind expected)
    {
        // The internal ctor mirrors the Rust ERR_* codes one-for-one; this guards
        // against the two enums drifting apart.
        var ex = new YetiException(code, "msg");
        Assert.Equal(expected, ex.Kind);
        Assert.Equal("msg", ex.Message);
    }
}
