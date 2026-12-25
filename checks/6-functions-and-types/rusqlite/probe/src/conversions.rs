use crate::util::*;
use rusqlite::types::{FromSql, ToSql};
use rusqlite::{Connection, Result};
use std::num::{NonZeroI128, NonZeroU64, NonZeroUsize};
use std::path::Path;

fn read_all<T: FromSql + std::fmt::Debug>(c: &Connection, exprs: &[&str]) -> String {
    exprs
        .iter()
        .map(|e| val(c.query_row(&format!("SELECT {e}"), [], |r| r.get::<_, T>(0))))
        .collect::<Vec<_>>()
        .join(" ; ")
}

fn roundtrip<T: ToSql + FromSql + PartialEq + std::fmt::Debug>(c: &Connection, vals: Vec<T>) -> String {
    vals.into_iter()
        .map(|x| {
            let stored = c.query_row("SELECT typeof(?1) || ':' || quote(?1)", [&x], |r| r.get::<_, String>(0));
            let back = c.query_row("SELECT ?1", [&x], |r| r.get::<_, T>(0));
            let eq = match &back {
                Ok(b) => format!("eq={}", *b == x),
                Err(e) => full(e),
            };
            format!("{}->{eq}", val(stored))
        })
        .collect::<Vec<_>>()
        .join(" ; ")
}

pub fn run(case: &str, _: &Path) -> Result<Option<String>> {
    let c = memory()?;
    Ok(Some(match case {
        "conv_jiff_date_roundtrip" => {
            use jiff::civil::Date;
            let vals = vec![
                Date::MIN,
                Date::new(-1, 2, 28).unwrap(),
                Date::new(0, 1, 1).unwrap(),
                Date::new(2024, 2, 29).unwrap(),
                Date::MAX,
            ];
            roundtrip(&c, vals)
        }
        "conv_jiff_time_roundtrip" => {
            use jiff::civil::Time;
            let vals = vec![
                Time::MIN,
                Time::new(12, 34, 56, 0).unwrap(),
                Time::new(12, 34, 56, 123_456_789).unwrap(),
                Time::MAX,
            ];
            roundtrip(&c, vals)
        }
        "conv_jiff_datetime_roundtrip" => {
            use jiff::civil::DateTime;
            let vals = vec![
                DateTime::new(-1, 2, 28, 1, 2, 3, 4).unwrap(),
                DateTime::new(0, 1, 1, 0, 0, 0, 0).unwrap(),
                DateTime::new(2024, 2, 29, 12, 34, 56, 123_456_789).unwrap(),
                DateTime::new(9999, 12, 31, 23, 59, 59, 999_999_999).unwrap(),
            ];
            roundtrip(&c, vals)
        }
        "conv_jiff_timestamp_roundtrip" => {
            use jiff::Timestamp;
            let vals = vec![
                Timestamp::MIN,
                Timestamp::new(-1, 999_999_999).unwrap(),
                Timestamp::UNIX_EPOCH,
                Timestamp::new(1_700_000_000, 123_456_789).unwrap(),
                Timestamp::MAX,
            ];
            roundtrip(&c, vals)
        }
        "conv_jiff_date_parse_edges" => {
            use jiff::civil::Date;
            read_all::<Date>(
                &c,
                &[
                    "'2024-02-29'",
                    "'2023-02-29'",
                    "'-0001-02-28'",
                    "'0000-01-01'",
                    "'2024-02-29T12:00:00'",
                    "''",
                    "'bad'",
                    "CAST(x'ff' AS TEXT)",
                    "x'323032342d30322d3239'",
                    "0",
                    "1.5",
                    "NULL",
                ],
            )
        }
        "conv_jiff_time_parse_edges" => {
            use jiff::civil::Time;
            read_all::<Time>(
                &c,
                &[
                    "'12:34'",
                    "'12:34:56'",
                    "'12:34:56.7'",
                    "'12:34:56.123456789'",
                    "'24:00:00'",
                    "'25:00'",
                    "''",
                    "CAST(x'ff' AS TEXT)",
                    "0",
                    "1.5",
                    "NULL",
                ],
            )
        }
        "conv_jiff_datetime_parse_edges" => {
            use jiff::civil::DateTime;
            read_all::<DateTime>(
                &c,
                &[
                    "'2024-02-29T12:34:56'",
                    "'2024-02-29 12:34:56'",
                    "'2024-02-29T12:34:56.123456789'",
                    "'2024-02-29T12:34:56Z'",
                    "'2024-02-29T12:34:56+05:30'",
                    "'-0001-02-28 00:00:00'",
                    "'2023-02-29 00:00:00'",
                    "''",
                    "0",
                    "NULL",
                ],
            )
        }
        "conv_jiff_timestamp_parse_edges" => {
            use jiff::Timestamp;
            read_all::<Timestamp>(
                &c,
                &[
                    "'2024-02-29T12:34:56Z'",
                    "'2024-02-29 12:34:56Z'",
                    "'2024-02-29T12:34:56.123456789+05:30'",
                    "'2024-02-29 12:34:56-08:00'",
                    "'2024-02-29T12:34:56'",
                    "'bad'",
                    "0",
                    "-1",
                    "1700000000",
                    "9223372036854775807",
                    "-9223372036854775808",
                    "1.5",
                    "x'00'",
                    "CAST(x'ff' AS TEXT)",
                    "NULL",
                ],
            )
        }
        "conv_chrono_local_roundtrip" => {
            use chrono::{DateTime, Local, Utc};
            let dt = DateTime::<Utc>::from_timestamp(1_700_000_000, 123_456_789).unwrap().with_timezone(&Local);
            let rt = roundtrip(&c, vec![dt]);
            let rd = read_all::<DateTime<Local>>(
                &c,
                &[
                    "'2024-02-29T12:34:56Z'",
                    "'2024-02-29 12:34:56+05:30'",
                    "'2024-02-29 12:34:56'",
                    "1700000000",
                    "9223372036854775807",
                    "1.5",
                    "NULL",
                ],
            );
            format!("{rt} ; {rd}")
        }
        "conv_chrono_fixed_edges" => {
            use chrono::{DateTime, FixedOffset};
            read_all::<DateTime<FixedOffset>>(
                &c,
                &[
                    "'2024-02-29 12:34:56Z'",
                    "'2024-02-29 12:34:56+0530'",
                    "'2024-02-29 12:34:56 +05:30'",
                    "'2024-02-29T12:34:56.123456789Z'",
                    "'-0001-02-28T12:34:56Z'",
                    "'+10000-01-01T00:00:00Z'",
                    "1700000000",
                ],
            )
        }
        "conv_chrono_naive_edges" => {
            use chrono::NaiveDateTime;
            read_all::<NaiveDateTime>(
                &c,
                &[
                    "'-0001-02-28T12:34:56'",
                    "'+10000-01-01T00:00:00'",
                    "'2024-02-29T12:34:56.1'",
                    "'2024-02-29 12:34:56.123456789'",
                    "'2023-02-29 00:00:00'",
                ],
            )
        }
        "conv_chrono_utc_and_time_edges" => {
            use chrono::{DateTime, NaiveTime, Utc};
            let d = read_all::<DateTime<Utc>>(&c, &["9223372036854775807", "-9223372036854775808", "'2024-02-29 12:34:56Z'"]);
            let e = read_all::<NaiveTime>(&c, &["'1:23:45'", "'12:34:56.1'", "'12:34:56.123456789'"]);
            format!("utc={d} ; time={e}")
        }
        "conv_time_roundtrip_bce" => {
            use time::{Date, Month, OffsetDateTime, PrimitiveDateTime, Time, UtcDateTime};
            let d_bce = Date::from_calendar_date(-1, Month::February, 28).unwrap();
            let t_sub = Time::from_hms_nano(12, 34, 56, 123_456_789).unwrap();
            let odt = OffsetDateTime::new_utc(d_bce, t_sub);
            let pdt = PrimitiveDateTime::new(d_bce, t_sub);
            let udt = UtcDateTime::new(d_bce, t_sub);
            let r1 = roundtrip(&c, vec![odt, OffsetDateTime::UNIX_EPOCH]);
            let r2 = roundtrip(&c, vec![pdt]);
            let r3 = roundtrip(&c, vec![udt]);
            format!("odt={r1} ; pdt={r2} ; udt={r3}")
        }
        "conv_time_parse_edges" => {
            use time::OffsetDateTime;
            read_all::<OffsetDateTime>(
                &c,
                &[
                    "'-0001-02-28 12:34:56Z'",
                    "'+12024-02-29 12:34:56'",
                    "'2024-02-29 12:34:56Z'",
                    "'2024-02-29 12:34:56.123456+05:30'",
                    "'2024-02-29 12:34:56:123456 +05:00'",
                    "9223372036854775807",
                    "-9223372036854775808",
                ],
            )
        }
        "conv_i128_sort_and_roundtrip" => {
            c.execute_batch("CREATE TABLE t(id INTEGER PRIMARY KEY, x BLOB);")?;
            let vals: Vec<i128> = vec![
                i128::MAX,
                i128::MAX - 1,
                1_000_000_000_000_000_000_000,
                2,
                1,
                0,
                -1,
                -2,
                -1_000_000_000_000_000_000_000,
                i128::MIN + 1,
                i128::MIN,
            ];
            for (i, v) in vals.iter().enumerate() {
                c.execute("INSERT INTO t VALUES (?1, ?2)", (i as i64, v))?;
            }
            let sorted: Vec<i128> = c
                .prepare("SELECT x FROM t ORDER BY x")?
                .query_map([], |r| r.get(0))?
                .collect::<Result<_>>()?;
            let cmp = c.query_row("SELECT ?1 < ?2, ?2 < ?3", (i128::MIN, 0i128, i128::MAX), |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))
            })?;
            let opt = roundtrip(&c, vec![Some(42i128), None]);
            format!("sorted={sorted:?} cmp={cmp:?} opt={opt}")
        }
        "conv_i128_errors_and_nonzero" => {
            let nz = roundtrip(&c, vec![NonZeroI128::new(1).unwrap(), NonZeroI128::new(-1).unwrap()]);
            let zero_blob_err = val(c.query_row("SELECT ?1", [0i128], |r| r.get::<_, NonZeroI128>(0)));
            let errs = read_all::<i128>(&c, &["x''", "x'01'", "zeroblob(15)", "zeroblob(16)", "zeroblob(17)", "5", "1.5", "'5'", "NULL"]);
            format!("nz={nz} ; zero_nz={zero_blob_err} ; errs={errs}")
        }
        "conv_uuid_table_and_edges" => {
            use uuid::Uuid;
            let vals = vec![
                Uuid::nil(),
                Uuid::max(),
                Uuid::from_u128(0x0123_4567_89ab_cdef_0123_4567_89ab_cdef),
            ];
            let rt = roundtrip(&c, vals);
            let opt = roundtrip(&c, vec![Some(Uuid::nil()), None]);
            let errs = read_all::<Uuid>(
                &c,
                &[
                    "zeroblob(15)",
                    "zeroblob(16)",
                    "zeroblob(17)",
                    "'01234567-89ab-cdef-0123-456789abcdef'",
                    "5",
                    "1.5",
                    "NULL",
                ],
            );
            format!("rt={rt} ; opt={opt} ; errs={errs}")
        }
        "conv_url_table_and_edges" => {
            use url::Url;
            let vals = vec![
                Url::parse("https://user:pass@example.com:8443/p/a?x=1&y=%20#frag").unwrap(),
                Url::parse("http://[::1]/\u{e9}").unwrap(),
            ];
            let rt = roundtrip(&c, vals);
            let opt = roundtrip(&c, vec![Some(Url::parse("https://example.org").unwrap()), None]);
            let errs = read_all::<Url>(&c, &["'/relative/path'", "''", "x'687474703a2f2f61'", "5", "1.5", "NULL"]);
            format!("rt={rt} ; opt={opt} ; errs={errs}")
        }
        "conv_serde_json_roundtrip" => {
            use serde_json::{json, Value as Json};
            let vals = vec![
                Json::Null,
                json!(true),
                json!(false),
                json!(i64::MIN),
                json!(i64::MAX),
                json!(u64::MAX),
                json!(0.0),
                json!(-1.5),
                json!("a\"b\nc"),
                json!([1, "two", null, {"k": [true, false]}]),
            ];
            c.execute_batch("CREATE TABLE j(id INTEGER PRIMARY KEY, v ANY);")?;
            let mut out = Vec::new();
            for (i, v) in vals.iter().enumerate() {
                c.execute("INSERT INTO j VALUES (?1, ?2)", (i as i64, v))?;
                let ty = text(&c, &format!("SELECT typeof(v) || ':' || quote(v) FROM j WHERE id = {i}"))?;
                let back: Json = c.query_row(&format!("SELECT v FROM j WHERE id = {i}"), [], |r| r.get(0))?;
                out.push(format!("{ty}->eq={}", back == *v));
            }
            let opt = roundtrip(&c, vec![Some(json!({"x": 1})), None]);
            format!("{} ; opt={opt}", out.join(" ; "))
        }
        "conv_serde_json_numbers_and_null" => {
            use serde_json::Value as Json;
            read_all::<Json>(&c, &["NULL", "0", "-1", "9223372036854775807", "1.5", "-0.0", "9e999", "-9e999"])
        }
        "conv_serde_json_text_and_blob" => {
            use serde_json::Value as Json;
            read_all::<Json>(&c, &["'true'", "'null'", "'\"abc\"'", "'[1,2]'", "'bad'", "''", "x'5b315d'", "x'ff'", "CAST(x'ff' AS TEXT)"])
        }
        "conv_fallible_uint_tosql" => {
            let w_u64 = [0u64, 1, i64::MAX as u64, (i64::MAX as u64) + 1, u64::MAX]
                .into_iter()
                .map(|x| val(c.query_row("SELECT ?1", [x], |r| r.get::<_, u64>(0))))
                .collect::<Vec<_>>();
            let w_usize = [0usize, i64::MAX as usize, usize::MAX]
                .into_iter()
                .map(|x| val(c.query_row("SELECT ?1", [x], |r| r.get::<_, usize>(0))))
                .collect::<Vec<_>>();
            let w_nz = [NonZeroU64::new(1).unwrap(), NonZeroU64::new(i64::MAX as u64).unwrap(), NonZeroU64::new(u64::MAX).unwrap()]
                .into_iter()
                .map(|x| val(c.query_row("SELECT ?1", [x], |r| r.get::<_, NonZeroU64>(0))))
                .collect::<Vec<_>>();
            format!("u64={w_u64:?} ; usize={w_usize:?} ; nz={w_nz:?}")
        }
        "conv_fallible_uint_fromsql" => {
            let r_u64 = read_all::<u64>(&c, &["0", "-1", "-9223372036854775808", "9223372036854775807", "1.0", "'1'", "NULL"]);
            let r_nzu = read_all::<NonZeroUsize>(&c, &["0", "1", "-1", "NULL"]);
            format!("read_u64={r_u64} ; read_nzu={r_nzu}")
        }
        _ => return Ok(None),
    }))
}
