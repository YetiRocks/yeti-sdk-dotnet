using System;

namespace Yeti.Sdk;

/// Rate-limit facade over `ingress/rate-limit` — consumes a token from the peer
/// node's bucket for `(bucket, key)`. Derive via <see cref="Client.RateLimit"/>.
public sealed class RateLimit
{
    private readonly IntPtr _handle;

    internal RateLimit(IntPtr handle) => _handle = handle;

    /// Consume one token from the peer's `(bucket, key)` slot; the returned
    /// <see cref="RateDecision"/> carries `Allowed = false` (with a retry hint)
    /// when the bucket is exhausted.
    public RateDecision Check(string bucket, string key)
    {
        YetiException.Check(NativeMethods.yeti_ratelimit_check(
            _handle, bucket, key, out var decision));
        return new RateDecision(decision.Allowed, decision.Remaining, decision.RetryAfterMs);
    }
}
