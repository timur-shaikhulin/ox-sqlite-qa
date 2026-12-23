"""Zone files that zic does not write, made from one that it did.
Usage: craft.py FAT_ZONE_FILE DIRECTORY"""
import struct
import sys

src, out = sys.argv[1], sys.argv[2]
d = open(src, "rb").read()


def end(at, size):
    """The end of the data block whose header is at `at`, with times of `size` bytes."""
    isut, isstd, leap, times, types, chars = struct.unpack(">6l", d[at + 20:at + 44])
    return at + 44 + times * (size + 1) + types * 6 + chars + leap * (size + 4) + isstd + isut


one = end(0, 4)
two = end(one, 8)
if d[:4] != b"TZif" or d[two:two + 1] != b"\n" or d[-1:] != b"\n":
    sys.exit("not a zone file as expected: " + src)
made = {
    "v1_only": d[:4] + b"\0" + d[5:one],
    "footer_empty": d[:two] + b"\n\n",
    "footer_of_another_zone": d[:two] + b"\nMSK-3\n",
    "footer_one_date": d[:two] + b"\nCET-1CEST,M3.5.0\n",
    "footer_without_newline": d[:-1],
    "bytes_after_footer": d + b"xyz",
    "cut_in_the_middle": d[: len(d) // 2],
    "no_bytes": b"",
}
for name, data in made.items():
    with open(out + "/" + name, "wb") as f:
        f.write(data)
