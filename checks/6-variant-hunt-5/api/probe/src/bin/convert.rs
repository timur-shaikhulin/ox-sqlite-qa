//! Conversions of the optional types (time, chrono, uuid, url, serde_json,
//! i128, u64): every text form and type against every reader, and what is
//! stored. Both crates resolve the same versions of these libraries.
#![allow(deprecated)]
#[path = "../util.rs"]
mod util;

use rusqlite::types::{FromSql, ToSql, Value};
use rusqlite::{Connection, Result};
use std::path::Path;
use util::*;

const TEXTS: &[&str] = &[
    "'2024-02-29'",
    "'2024-02-30'",
    "'2024-02-29 12:34'",
    "'2024-02-29T12:34'",
    "'2024-02-29 12:34:56'",
    "'2024-02-29T12:34:56Z'",
    "'2024-02-29 12:34:56z'",
    "'2024-02-29 12:34:56.7'",
    "'2024-02-29 12:34:56.123456789'",
    "'2024-02-29 12:34:56.1234567891'",
    "'2024-02-29T12:34:56.789+03:30'",
    "'2024-02-29 12:34:56-03:30'",
    "'2024-02-29 12:34:56+0330'",
    "'2024-02-29 12:34+03:30'",
    "'2024-02-29 12:34:56:789 +03:00'",
    "'2024-02-29 12:34:60'",
    "'2024-02-29 24:00:00'",
    "'+12024-02-29 12:34:56'",
    "'-0001-02-28 12:34:56'",
    "' 2024-02-29 12:34:56'",
    "'12:34'",
    "'12:34:56'",
    "'12:34:56.789'",
    "'25:00'",
    "''",
    "'now'",
    "CAST(x'ff' AS TEXT)",
    "CAST(x'323032342d30322d3239ff' AS TEXT)",
    "x'323032342d30322d3239'",
    "0",
    "1709210096",
    "-1",
    "9223372036854775807",
    "1.5",
    "2460370.5",
    "NULL",
];

fn read<T: FromSql + std::fmt::Debug>(c: &Connection, exprs: &[&str]) -> String {
    let mut v = Vec::new();
    for e in exprs {
        let r = c.query_row(&format!("SELECT {e}"), [], |r| r.get::<_, T>(0));
        v.push(val(r));
    }
    v.join(" ; ")
}

fn write<T: ToSql>(c: &Connection, values: Vec<T>) -> String {
    let mut v = Vec::new();
    for x in values {
        let r = c.query_row("SELECT typeof(?1) || ' ' || quote(?1)", [x], |r| {
            r.get::<_, String>(0)
        });
        v.push(val(r));
    }
    v.join(" ; ")
}

fn run(case: &str, _: &Path) -> Result<Option<String>> {
    let c = memory()?;
    Ok(Some(match case {
        "read_time_offset_date_time" => read::<time::OffsetDateTime>(&c, TEXTS),
        // the same in three parts, so that each fits into a line of the log
        "read_time_offset_texts" => read::<time::OffsetDateTime>(&c, &TEXTS[..26]),
        "read_time_offset_not_utf8" => read::<time::OffsetDateTime>(&c, &TEXTS[26..28]),
        "read_time_offset_types" => read::<time::OffsetDateTime>(&c, &TEXTS[28..]),
        "read_time_primitive_date_time" => read::<time::PrimitiveDateTime>(&c, TEXTS),
        "read_time_utc_date_time" => read::<time::UtcDateTime>(&c, TEXTS),
        "read_time_date" => read::<time::Date>(&c, TEXTS),
        "read_time_time" => read::<time::Time>(&c, TEXTS),
        "read_chrono_utc" => read::<chrono::DateTime<chrono::Utc>>(&c, TEXTS),
        "read_chrono_fixed" => read::<chrono::DateTime<chrono::FixedOffset>>(&c, TEXTS),
        "read_chrono_naive" => read::<chrono::NaiveDateTime>(&c, TEXTS),
        "read_chrono_date" => read::<chrono::NaiveDate>(&c, TEXTS),
        "read_chrono_time" => read::<chrono::NaiveTime>(&c, TEXTS),
        "write_time" => {
            let at = |y, n| {
                let d = time::Date::from_calendar_date(y, time::Month::February, 28).unwrap();
                d.with_hms_nano(12, 34, 56, n).unwrap()
            };
            let off = |h, m, s| time::UtcOffset::from_hms(h, m, s).unwrap();
            let offsets = vec![
                at(2024, 0).assume_offset(off(3, 30, 0)),
                at(2024, 123_456_789).assume_offset(off(-11, 0, 0)),
                at(0, 0).assume_utc(),
                at(-1, 0).assume_utc(),
                at(2024, 0).assume_offset(off(3, 30, 15)),
                at(2024, 0).assume_offset(off(0, 0, -15)),
            ];
            let plain = vec![at(2024, 0), at(9999, 500_000_000), at(-9999, 1)];
            let dates = plain.iter().map(|d| d.date()).collect::<Vec<_>>();
            let times = plain.iter().map(|d| d.time()).collect::<Vec<_>>();
            [
                write(&c, offsets),
                write(&c, plain),
                write(&c, dates),
                write(&c, times),
                write(&c, vec![time::UtcDateTime::UNIX_EPOCH]),
            ]
            .join(" ; ")
        }
        "write_chrono" => {
            use chrono::{DateTime, FixedOffset, NaiveDate, NaiveTime, Utc};
            let fixed: Vec<DateTime<FixedOffset>> = [
                "2024-02-29T12:34:56+03:30",
                "2024-02-29T12:34:56.123456789-11:00",
                "2016-12-31T23:59:60Z",
                "0000-01-01T00:00:00Z",
            ]
            .iter()
            .map(|s| DateTime::parse_from_rfc3339(s).unwrap())
            .collect();
            let utc: Vec<DateTime<Utc>> = fixed.iter().map(|d| d.with_timezone(&Utc)).collect();
            let naive: Vec<chrono::NaiveDateTime> = fixed.iter().map(|d| d.naive_utc()).collect();
            [
                write(&c, fixed),
                write(&c, utc),
                write(&c, naive),
                write(&c, vec![NaiveDate::MIN, NaiveDate::MAX]),
                write(&c, vec![NaiveTime::MIN]),
            ]
            .join(" ; ")
        }
        "read_uuid" => read::<uuid::Uuid>(
            &c,
            &[
                "x'00112233445566778899aabbccddeeff'",
                "x'00112233445566778899aabbccddee'",
                "x''",
                "zeroblob(16)",
                "zeroblob(17)",
                "'00112233-4455-6677-8899-aabbccddeeff'",
                "'0123456789abcdef'",
                "5",
                "NULL",
            ],
        ),
        "read_url" => read::<url::Url>(
            &c,
            &[
                "'http://example.com/a?b#c'",
                "'HTTP://EXAMPLE.com'",
                "'no url'",
                "''",
                "'//x'",
                "x'687474703a2f2f61'",
                "CAST(x'ff' AS TEXT)",
                "5",
                "NULL",
            ],
        ),
        "read_json" => read::<serde_json::Value>(
            &c,
            &[
                "'{\"a\":[1,2.5,null]}'",
                "'text'",
                "'\"text\"'",
                "''",
                "'1e999'",
                "x'5b315d'",
                "x'ff'",
                "CAST(x'ff' AS TEXT)",
                "CAST(x'22ff22' AS TEXT)",
                "5",
                "2.5",
                "9e999",
                "-9e999",
                "NULL",
            ],
        ),
        "write_others" => {
            let u = uuid::Uuid::from_u128(0x0011_2233_4455_6677_8899_aabb_ccdd_eeff);
            let j = |s: &str| serde_json::from_str::<serde_json::Value>(s).unwrap();
            let docs = vec![
                j("null"),
                j("true"),
                j("5"),
                j("-5"),
                j("18446744073709551615"),
                j("2.5"),
                j("\"text\""),
                j("[1, 2]"),
                j("{\"b\": 1, \"a\": 2}"),
            ];
            [
                write(&c, vec![u, uuid::Uuid::nil()]),
                write(
                    &c,
                    vec![url::Url::parse("http://example.com/\u{e9}").unwrap()],
                ),
                write(&c, docs),
            ]
            .join(" ; ")
        }
        "wide_integers" => {
            let blobs = [
                "x'80000000000000000000000000000000'",
                "x'7fffffffffffffffffffffffffffffff'",
                "x'00'",
                "zeroblob(17)",
                "5",
                "'5'",
                "NULL",
            ];
            let nz = std::num::NonZeroI128::new(-1).unwrap();
            [
                write(&c, vec![0i128, 1, -1, i128::MIN, i128::MAX]),
                write(&c, vec![nz]),
                read::<i128>(&c, &blobs),
                read::<std::num::NonZeroI128>(&c, &["x'80000000000000000000000000000000'", "NULL"]),
                write(
                    &c,
                    vec![0u64, i64::MAX as u64, i64::MAX as u64 + 1, u64::MAX],
                ),
                write(&c, vec![usize::MAX]),
                read::<u64>(&c, &["0", "-1", "9223372036854775807", "1.0", "'1'"]),
                read::<u8>(&c, &["255", "256", "-1"]),
                read::<i8>(&c, &["-128", "-129", "127", "128"]),
                read::<std::num::NonZeroU8>(&c, &["0", "1", "256"]),
                read::<bool>(&c, &["0", "1", "2", "-1", "0.5", "'1'"]),
            ]
            .join(" ; ")
        }
        "floats_and_wrappers" => {
            let floats = ["0.1", "9e999", "-0.0", "1e-320", "16777217", "'1'", "NULL"];
            [
                write(&c, vec![0.1f32, f32::NAN, f32::INFINITY, f32::MIN_POSITIVE]),
                write(&c, vec![0.1f64, f64::NAN, f64::NEG_INFINITY, -0.0]),
                read::<f32>(&c, &floats),
                read::<f64>(&c, &floats),
                read::<Option<f64>>(&c, &floats),
                read::<Value>(&c, &["NULL", "1", "1.5", "'a'", "x'00'", "x''", "''"]),
                read::<Vec<u8>>(&c, &["x''", "x'01'", "'a'", "NULL"]),
                read::<Box<str>>(&c, &["'a'", "x'61'", "1"]),
                read::<std::rc::Rc<str>>(&c, &["'a'", "NULL"]),
                write(&c, vec![Some("a"), None, Some("")]),
                write(&c, vec!["a\0b".to_string(), "\u{1f600}".to_string()]),
                write(&c, vec![vec![0u8; 3], vec![]]),
            ]
            .join(" ; ")
        }
        _ => return Ok(None),
    }))
}

fn main() {
    main_with(run);
}
