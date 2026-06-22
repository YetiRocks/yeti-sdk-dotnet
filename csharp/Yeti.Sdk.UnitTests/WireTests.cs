using System.Buffers.Binary;
using System.Text;
using Xunit;
using Yeti.Sdk;

namespace Yeti.Sdk.UnitTests;

/// Behavioral coverage of the <see cref="Wire"/> length-framed codec — the FFI's
/// own framing (all integers little-endian) that mirrors the Rust <c>frame</c>
/// module. Encode/decode is the contract both binding halves share, so a drift
/// on either side is a wire bug; these tests pin the byte layout and the
/// roundtrip on the C# side.
public class WireTests
{
    private static byte[] Utf8(string s) => Encoding.UTF8.GetBytes(s);

    [Fact]
    public void EncodeKeys_WritesCountThenEachLengthPrefixedKey()
    {
        byte[] frame = Wire.EncodeKeys(new[] { "ab", "c" });

        // u32 count=2, then [u32 len=2,"ab"], [u32 len=1,"c"] = 4 + 6 + 5 = 15.
        Assert.Equal(15, frame.Length);
        Assert.Equal(2u, BinaryPrimitives.ReadUInt32LittleEndian(frame.AsSpan(0, 4)));
        Assert.Equal(2u, BinaryPrimitives.ReadUInt32LittleEndian(frame.AsSpan(4, 4)));
        Assert.Equal("ab", Encoding.UTF8.GetString(frame, 8, 2));
    }

    [Fact]
    public void Keys_Roundtrip_PreservesOrderAndContent()
    {
        var keys = new[] { "lang-cs", "lang-fs", "" };
        var back = Wire.DecodeKeys(Wire.EncodeKeys(keys));
        Assert.Equal(keys, back);
    }

    [Fact]
    public void Entries_Roundtrip_PreservesBinaryValues()
    {
        var entries = new List<Entry>
        {
            new("a", Utf8("A")),
            new("empty", Array.Empty<byte>()),
            new("bin", new byte[] { 0, 1, 255 }),
        };

        var back = Wire.DecodeEntries(Wire.EncodeEntries(entries));

        Assert.Equal(3, back.Count);
        Assert.Equal("a", back[0].Key);
        Assert.Equal(Utf8("A"), back[0].Value);
        Assert.Empty(back[1].Value);
        Assert.Equal(new byte[] { 0, 1, 255 }, back[2].Value);
    }

    [Fact]
    public void EmptyCollection_EncodesAsBareZeroCount()
    {
        Assert.Equal(new byte[] { 0, 0, 0, 0 }, Wire.EncodeKeys(Array.Empty<string>()));
        Assert.Equal(new byte[] { 0, 0, 0, 0 }, Wire.EncodeEntries(Array.Empty<Entry>()));
        Assert.Empty(Wire.DecodeKeys(new byte[] { 0, 0, 0, 0 }));
        Assert.Empty(Wire.DecodeEntries(new byte[] { 0, 0, 0, 0 }));
    }

    [Fact]
    public void DecodeValues_PreservesAbsentSlots()
    {
        // get_many frame: count=3, [present, len, "A"], [absent], [present, len, "B"].
        var frame = new List<byte>();
        frame.AddRange(BitConverter.GetBytes(3u));
        frame.Add(1);
        frame.AddRange(BitConverter.GetBytes(1u));
        frame.Add((byte)'A');
        frame.Add(0); // absent
        frame.Add(1);
        frame.AddRange(BitConverter.GetBytes(1u));
        frame.Add((byte)'B');

        var values = Wire.DecodeValues(frame.ToArray());

        Assert.Equal(3, values.Count);
        Assert.Equal(Utf8("A"), values[0]);
        Assert.Null(values[1]);
        Assert.Equal(Utf8("B"), values[2]);
    }

    [Fact]
    public void EncodeFields_WritesKeyAndValuePerField()
    {
        var fields = new[]
        {
            new KeyValuePair<string, string>("lang", "csharp"),
            new KeyValuePair<string, string>("k", "v"),
        };

        byte[] frame = Wire.EncodeFields(fields);

        int off = 0;
        Assert.Equal(2u, BinaryPrimitives.ReadUInt32LittleEndian(frame.AsSpan(off, 4)));
        off += 4;
        Assert.Equal(4u, BinaryPrimitives.ReadUInt32LittleEndian(frame.AsSpan(off, 4)));
        off += 4;
        Assert.Equal("lang", Encoding.UTF8.GetString(frame, off, 4));
        off += 4;
        Assert.Equal(6u, BinaryPrimitives.ReadUInt32LittleEndian(frame.AsSpan(off, 4)));
        off += 4;
        Assert.Equal("csharp", Encoding.UTF8.GetString(frame, off, 6));
    }

    [Fact]
    public void DecodeEntries_ReadsTheEmptyKeyRecordShapeQueryExecuteEmits()
    {
        // The Rust frame_records layout: count, then per record [u32 keylen=0,
        // u32 vallen, value]. DecodeEntries must read it as keyless rows.
        var frame = new List<byte>();
        frame.AddRange(BitConverter.GetBytes(2u));
        foreach (var row in new[] { "row1", "row2" })
        {
            frame.AddRange(BitConverter.GetBytes(0u)); // empty key
            var b = Utf8(row);
            frame.AddRange(BitConverter.GetBytes((uint)b.Length));
            frame.AddRange(b);
        }

        var back = Wire.DecodeEntries(frame.ToArray());

        Assert.Equal(2, back.Count);
        Assert.Equal("", back[0].Key);
        Assert.Equal(Utf8("row1"), back[0].Value);
        Assert.Equal(Utf8("row2"), back[1].Value);
    }

    [Fact]
    public void MultiByteUtf8_Roundtrips_ByByteLengthNotCharCount()
    {
        // "héllo→" has more bytes than chars; length prefixes are byte counts.
        var keys = new[] { "héllo→" };
        var back = Wire.DecodeKeys(Wire.EncodeKeys(keys));
        Assert.Equal(keys, back);
    }
}
