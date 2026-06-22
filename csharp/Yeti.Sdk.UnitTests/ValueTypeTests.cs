using Xunit;
using Yeti.Sdk;

namespace Yeti.Sdk.UnitTests;

/// Coverage of the binding's public value types — the records and enums that
/// cross the surface (<see cref="Entry"/>, <see cref="PubsubEvent"/>,
/// <see cref="RateDecision"/>) and the integer encodings the wire pins
/// (<see cref="Severity"/>, <see cref="PubsubOp"/>).
public class ValueTypeTests
{
    [Fact]
    public void Entry_ExposesKeyAndValueVerbatim()
    {
        var value = new byte[] { 1, 2, 3 };
        var entry = new Entry("k", value);
        Assert.Equal("k", entry.Key);
        Assert.Same(value, entry.Value);
    }

    [Fact]
    public void PubsubEvent_ExposesEveryDecodedField()
    {
        var ev = new PubsubEvent(op: 1, key: "row", value: new byte[] { 9 }, timestampMs: 1234);
        Assert.Equal(1, ev.Op);
        Assert.Equal("row", ev.Key);
        Assert.Equal(new byte[] { 9 }, ev.Value);
        Assert.Equal(1234ul, ev.TimestampMs);
    }

    [Fact]
    public void RateDecision_CarriesAllowedRemainingAndRetryHint()
    {
        var allowed = new RateDecision(allowed: true, remaining: 5, retryAfterMs: 0);
        Assert.True(allowed.Allowed);
        Assert.Equal(5u, allowed.Remaining);
        Assert.Equal(0u, allowed.RetryAfterMs);

        var denied = new RateDecision(allowed: false, remaining: 0, retryAfterMs: 250);
        Assert.False(denied.Allowed);
        Assert.Equal(250u, denied.RetryAfterMs);
    }

    [Theory]
    [InlineData(Severity.Trace, 0)]
    [InlineData(Severity.Debug, 1)]
    [InlineData(Severity.Info, 2)]
    [InlineData(Severity.Warn, 3)]
    [InlineData(Severity.Error, 4)]
    public void Severity_MatchesTheWireIntegerEncoding(Severity severity, byte wire)
    {
        // The host maps these integers back to its own Severity; the values must
        // not drift from the Rust severity_of mapping.
        Assert.Equal(wire, (byte)severity);
    }

    [Theory]
    [InlineData(PubsubOp.Create, 0)]
    [InlineData(PubsubOp.Update, 1)]
    [InlineData(PubsubOp.Delete, 2)]
    public void PubsubOp_MatchesTheWireIntegerEncoding(PubsubOp op, byte wire)
    {
        Assert.Equal(wire, (byte)op);
    }
}
