"""Zone files that zic does not write (RFC 9636 has the format).
Usage: craft.py DIRECTORY"""
import struct
import sys

out = sys.argv[1]
CET, CEST = (3600, 0, 0), (7200, 1, 4)
NAMES = b"CET\0CEST\0"
SPRING, AUTUMN = 954032400, 972781200  # 2000: March 26 and October 29, 01:00


def part(version, width, changes=(), types=(CET,), names=b"CET\0", leaps=(), std=b"", ut=b""):
    form = ">l" if width == 4 else ">q"
    head = b"TZif" + version + b"\0" * 15
    head += struct.pack(">6l", len(ut), len(std), len(leaps), len(changes), len(types), len(names))
    body = b"".join(struct.pack(form, at) for at, _ in changes) + bytes(t for _, t in changes)
    body += b"".join(struct.pack(">lBB", *t) for t in types) + names
    body += b"".join(struct.pack(form, at) + struct.pack(">l", n) for at, n in leaps)
    return head + body + std + ut


def file(footer, version=b"2", first=None, **k):
    return (first or part(version, 4)) + part(version, 8, **k) + b"\n" + footer + b"\n"


two = dict(types=(CET, CEST), names=NAMES)
year = [(SPRING, 1), (AUTUMN, 0)]
leaps = [(1435708800, 1), (1483228801, 2)]  # 2015-06-30 and 2016-12-31, as if the only ones
made = {
    # as they should be
    "control_two_changes": file(b"CET-1CEST,M3.5.0,M10.5.0/3", changes=year, **two),
    "footer_without_changes": file(b"CET-1CEST,M3.5.0,M10.5.0/3", **two),
    "footer_negative_summer": file(b"IST-1GMT0,M10.5.0,M3.5.0/1", changes=year, **two),
    "footer_day_of_the_week_after": file(b"IST-2IDT,M3.4.4/26,M10.5.0", version=b"3", changes=year, **two),
    "footer_before_midnight": file(b"<-02>2<-01>,M3.5.0/-1,M10.5.0/0", version=b"3", changes=year, **two),
    "footer_summer_all_year": file(b"XXX3YYY,0/0,J365/25", version=b"3", changes=year, **two),
    "negative_leap_second": file(b"CET-1", changes=[(AUTUMN, 0)], leaps=[(1435708800, 1), (1483228799, 0)]),
    "leap_seconds_end_v4": file(b"CET-1", version=b"4", changes=[(AUTUMN, 0)], leaps=leaps + [(1766620802, 2)]),
    "leap_seconds_start_late_v4": file(b"CET-1", version=b"4", changes=[(AUTUMN, 0)], leaps=[(1435708825, 26), (1483228826, 27)]),
    "leap_seconds_and_footer": file(b"CET-1CEST,M3.5.0,M10.5.0/3", changes=year, leaps=leaps, **two),
    "offset_of_27_hours": file(b"", changes=[(SPRING, 0)], types=((97200, 0, 0),)),
    "all_types_summer": file(b"", types=(CEST, (10800, 1, 4)), names=NAMES, changes=[(SPRING, 1)]),
    "same_change_twice": file(b"", changes=year + [(AUTUMN, 1)], **two),
    # (the part of 32 bits is over 1 MiB; no reader of 64 bits needs it)
    "first_part_over_1_mib": file(
        b"CET-1CEST,M3.5.0,M10.5.0/3",
        first=part(b"2", 4, changes=[(i, 0) for i in range(300_000)]),
        changes=year,
        **two,
    ),
    # damaged: glibc has UTC for some of them, and rules it can still use
    "more_standard_marks_than_types": part(b"\0", 4, std=b"\0\0"),
    "more_universal_marks_than_types": part(b"\0", 4, std=b"\0", ut=b"\0\0"),
    # (a file with no types at all is left out: the C library crashes on it)
    "type_not_there": part(b"\0", 4, changes=[(SPRING, 3)]),
    "type_neither_summer_nor_not": part(b"\0", 4, types=((3600, 2, 0),)),
    "name_behind_the_names": part(b"\0", 4, types=((3600, 0, 9),)),
    "name_without_end": part(b"\0", 4, names=b"CET"),
    "second_part_missing": part(b"2", 4),
    "second_part_no_header": part(b"2", 4) + b"x" * 60,
    "counts_over_the_file": b"TZif2" + b"\0" * 15 + b"\x7f\xff\xff\xff" * 6 + b"abc",
    "counts_negative": b"TZif2" + b"\0" * 15 + b"\xff\xff\xff\xff" * 6 + b"abc",
    "footer_not_a_rule": file(b"hello", changes=year, **two),
    "footer_with_nul": file(b"MSK-3\0xyz", changes=year, **two),
    "footer_of_two_lines": file(b"MSK-3\nEST5", changes=year, **two),
}
for name, data in made.items():
    with open(out + "/" + name, "wb") as f:
        f.write(data)
    print(name)
