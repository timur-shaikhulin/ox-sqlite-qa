#![allow(dead_code)]
use crate::util::*;
use libsqlite3_sys::*;
use std::ffi::{c_int, c_void};
use std::path::Path;
use std::ptr::null_mut;

extern "C" {
    fn sqlite3_db_status64(
        db: *mut sqlite3,
        op: c_int,
        pCurrent: *mut sqlite3_int64,
        pHighwater: *mut sqlite3_int64,
        resetFlg: c_int,
    ) -> c_int;
}

mod c_extra {
    use super::*;
    extern "C" {
        pub fn sqlite3_status64(
            op: c_int,
            pCurrent: *mut sqlite3_int64,
            pHighwater: *mut sqlite3_int64,
            resetFlag: c_int,
        ) -> c_int;
    }
}

pub const CASES: &[&str] = &[
    "control_math_basic",
    "math_trig_basic",
    "math_trig_domain_nulls",
    "math_hyperbolic_basic",
    "math_hyperbolic_thresholds",
    "math_hyperbolic_domain_nulls",
    "math_exp_log_basic",
    "math_log_two_arg",
    "math_pow_edges",
    "math_sqrt_edges",
    "math_ceil_floor_trunc",
    "math_mod_edges",
    "math_degrees_radians",
    "math_types_strings_blobs",
    "math_subnormals_and_neg_zero",
    "math_printf_and_cast_floats",
    "math_strtod_long_decimal_strings",
    "math_all_functions_table_scan",
    "mem_malloc64_zero_and_sizes",
    "mem_malloc64_huge_oom",
    "mem_realloc64_null_and_zero",
    "mem_realloc64_grow_and_shrink",
    "mem_realloc64_oom_preserves_old",
    "mem_memory_used_and_highwater",
    "mem_soft_heap_limit64_api",
    "mem_soft_and_hard_heap_limit_clamp",
    "mem_soft_heap_limit_advisory_cache",
    "mem_release_memory_and_db_release",
    "mem_randomness_edges",
    "mem_sleep_edges",
    "mem_alarm_register_and_clear",
    "mem_pragma_soft_and_hard_heap_limit",
    "mem_db_status64_all_ops",
    "mem_global_status64",
    "mem_memory_alarm_triggers",
    "math_printf_float_rounding_and_nan",
    "math_strtod_exotic_formats",
    "mem_randomness_zero_and_lengths",
];

unsafe fn run_sql(sql: &str) -> String {
    let db = open_mem();
    // Execute multi-statement if needed, returning last query or combined pragma rows
    let mut all_rows: Vec<Vec<String>> = Vec::new();
    let mut rem = sql.as_bytes();
    while !rem.is_empty() {
        let mut st = null_mut();
        let mut tail: *const std::ffi::c_char = null_mut();
        let rc = sqlite3_prepare_v2(db, rem.as_ptr().cast(), rem.len() as c_int, &mut st, &mut tail);
        if rc != SQLITE_OK {
            let e = db_err(db, rc);
            sqlite3_close(db);
            return e;
        }
        if !st.is_null() {
            let cols = sqlite3_column_count(st);
            loop {
                let s = sqlite3_step(st);
                if s == SQLITE_ROW {
                    let mut row = Vec::with_capacity(cols as usize);
                    for i in 0..cols {
                        if sqlite3_column_type(st, i) == SQLITE_NULL {
                            row.push("NULL".to_string());
                        } else {
                            let p = sqlite3_column_text(st, i);
                            let n = sqlite3_column_bytes(st, i) as usize;
                            if p.is_null() {
                                row.push("NULL".to_string());
                            } else {
                                row.push(String::from_utf8_lossy(std::slice::from_raw_parts(p, n)).into_owned());
                            }
                        }
                    }
                    all_rows.push(row);
                } else if s == SQLITE_DONE {
                    break;
                } else {
                    let e = db_err(db, s);
                    sqlite3_finalize(st);
                    sqlite3_close(db);
                    return e;
                }
            }
            let frc = sqlite3_finalize(st);
            if frc != SQLITE_OK {
                let e = db_err(db, frc);
                sqlite3_close(db);
                return e;
            }
        }
        if tail.is_null() {
            break;
        }
        let consumed = (tail as usize) - (rem.as_ptr() as usize);
        if consumed == 0 || consumed >= rem.len() {
            break;
        }
        rem = &rem[consumed..];
    }
    assert_eq!(sqlite3_close(db), SQLITE_OK);
    fmt_rows(Ok(all_rows))
}

pub fn run(case: &str, dir: &Path) -> Option<String> {
    unsafe { run_inner(case, dir) }
}

unsafe fn run_inner(case: &str, dir: &Path) -> Option<String> {
    let out = match case {
        "control_math_basic" => run_sql("SELECT pi(), abs(-5), round(3.14159, 2), sqrt(16)"),
        "math_trig_basic" => run_sql(
            "WITH a(x) AS (VALUES (0.0), (0.5), (-0.5), (1.0), (-1.0), (pi()/6.0), (pi()/4.0), (pi()/3.0))
             SELECT round(sin(x),12), round(cos(x),12), round(tan(x),12), round(atan(x),12),
                    round(asin(clamp),12), round(acos(clamp),12), round(atan2(x, 0.5),12)
             FROM (SELECT x, CASE WHEN x > 1.0 THEN 1.0 WHEN x < -1.0 THEN -1.0 ELSE x END AS clamp FROM a)",
        ),
        "math_trig_domain_nulls" => run_sql(
            "SELECT typeof(asin(1.0001)), typeof(asin(-1.0001)), typeof(acos(1.0001)), typeof(acos(-1.0001)),
                    typeof(asin('abc')), typeof(acos(NULL)), atan2(0.0, 0.0), atan2(-0.0, -1.0), atan2(0.0, -1.0)",
        ),
        "math_hyperbolic_basic" => run_sql(
            "WITH a(x) AS (VALUES (-10.0), (-2.5), (-0.5), (0.0), (0.5), (2.5), (10.0))
             SELECT sinh(x), cosh(x), tanh(x), asinh(x),
                    CASE WHEN x >= 1.0 THEN acosh(x) ELSE NULL END,
                    CASE WHEN abs(x) < 1.0 THEN atanh(x) ELSE NULL END
             FROM a",
        ),
        "math_hyperbolic_thresholds" => run_sql(
            "WITH v(x) AS (VALUES
               (1e-9), (-1e-9), (1e-8), (3.725290298461914e-9),
               (0.499999999), (0.5), (0.500000001),
               (0.999999), (1.0), (1.000001),
               (1.999999), (2.0), (2.000001),
               (268435455.0), (268435456.0), (268435457.0),
               (1e100), (-1e100), (1e308), (-1e308))
             SELECT x, asinh(x), acosh(x), atanh(x) FROM v",
        ),
        "math_hyperbolic_domain_nulls" => run_sql(
            "SELECT typeof(acosh(0.9999)), typeof(acosh(0.0)), typeof(acosh(-1.0)), typeof(acosh(-1e10)),
                    typeof(atanh(1.0)), atanh(1.0), typeof(atanh(-1.0)), atanh(-1.0),
                    typeof(atanh(1.0001)), typeof(atanh(-1.0001)), typeof(atanh(1e308)), typeof(atanh(-1e308))",
        ),
        "math_exp_log_basic" => run_sql(
            "SELECT exp(0), exp(1), exp(-1), exp(709.78), exp(710.0), exp(-750.0),
                    ln(1), ln(exp(1)), log(100), log10(1000), log2(1024),
                    typeof(ln(0)), typeof(ln(-1)), typeof(log10(0)), typeof(log2(-4))",
        ),
        "math_log_two_arg" => run_sql(
            "SELECT log(2, 8), log(10, 1000), log(0.5, 0.25), log(16, 2),
                    typeof(log(1, 5)), typeof(log(0, 5)), typeof(log(-2, 5)),
                    typeof(log(2, 0)), typeof(log(2, -5)), typeof(log(NULL, 5)), typeof(log(2, NULL))",
        ),
        "math_pow_edges" => run_sql(
            "SELECT pow(2, 10), power(3, 4), pow(0, 0), pow(0, 2), pow(0, -1),
                    pow(-2, 3), typeof(pow(-2, 0.5)), pow(-2, -1),
                    pow(1e200, 2), pow(1e-200, 2), pow(-1e200, 2), pow(-1e200, 3),
                    pow(9e999, 0), pow(-9e999, 2), pow(-9e999, 3)",
        ),
        "math_sqrt_edges" => run_sql(
            "SELECT sqrt(0), sqrt(-0.0), sqrt(2), sqrt(1e-308), sqrt(5e-324), sqrt(1e308),
                    typeof(sqrt(-1)), typeof(sqrt(-1e-300)), sqrt(9e999)",
        ),
        "math_ceil_floor_trunc" => run_sql(
            "WITH v(x) AS (VALUES (0), (0.0), (-0.0), (0.5), (-0.5), (1.5), (-1.5), (1.9999999999999998), (-1.9999999999999998),
               (1e20), (-1e20), (5e-324), (-5e-324), (9223372036854775807), (-9223372036854775808))
             SELECT x, ceil(x), ceiling(x), floor(x), trunc(x) FROM v",
        ),
        "math_mod_edges" => run_sql(
            "SELECT mod(10, 3), mod(-10, 3), mod(10, -3), mod(-10, -3),
                    mod(5.5, 2.2), mod(-5.5, 2.2), mod(5.5, -2.2),
                    typeof(mod(5, 0)), typeof(mod(5.0, 0.0)), mod(5, 0.5),
                    mod(1e308, 3.0), mod(1.0, 1e-308)",
        ),
        "math_degrees_radians" => run_sql(
            "SELECT degrees(0), degrees(pi()), degrees(-pi()/2),
                    radians(0), radians(180), radians(-90),
                    degrees(1e308), radians(1e308), degrees(NULL), radians(NULL)",
        ),
        "math_types_strings_blobs" => run_sql(
            "SELECT sin('3.5'), sqrt('  16.0  '), ln('2.718281828'),
                    typeof(sin('abc')), typeof(sqrt('')), typeof(ln(x'31')),
                    typeof(ceil(NULL)), typeof(floor('xyz')), typeof(trunc('1.9')),
                    typeof(sin(9e999)), typeof(cos(-9e999)), exp(9e999), exp(-9e999)",
        ),
        "math_subnormals_and_neg_zero" => run_sql(
            "SELECT printf('%.17g', atan2(-0.0, -1.0)), printf('%.17g', atan2(0.0, -1.0)),
                    printf('%.17g', sin(-0.0)), printf('%.17g', tan(-0.0)),
                    printf('%.17g', asinh(-0.0)), printf('%.17g', atanh(-0.0)),
                    printf('%.17g', trunc(-0.5)), printf('%.17g', ceil(-0.5)),
                    sin(5e-324), asinh(5e-324), atanh(5e-324), exp(5e-324), sqrt(5e-324)",
        ),
        "math_printf_and_cast_floats" => run_sql(
            "WITH s(x) AS (VALUES
               ('.5'), ('-.5'), ('+.5'), ('1.'), ('1.e2'), ('1e+0'),
               ('1e-308'), ('1e-323'), ('5e-324'), ('1e308'), ('1e309'), ('-1e309'),
               ('0x10'), ('Inf'), ('Infinity'), ('NaN'), ('  +1.25e+02  '), ('\t-0.25\n'))
             SELECT x, typeof(CAST(x AS REAL)), CAST(x AS REAL), printf('%g|%e|%f', CAST(x AS REAL), CAST(x AS REAL), CAST(x AS REAL)) FROM s",
        ),
        "math_strtod_long_decimal_strings" => run_sql(
            "WITH d(s) AS (VALUES
               ('0.' || replace(hex(zeroblob(200)), '00', '0') || '125'),
               ('1' || replace(hex(zeroblob(200)), '00', '0') || 'e-400'),
               ('1' || replace(hex(zeroblob(150)), '00', '0') || '.5e-300'),
               ('9.' || replace(hex(zeroblob(100)), '00', '9') || 'e307'))
             SELECT length(s), typeof(CAST(s AS REAL)), CAST(s AS REAL), s + 0.0 FROM d",
        ),
        "math_all_functions_table_scan" => run_sql(
            "WITH RECURSIVE cnt(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM cnt WHERE i < 20)
             SELECT count(*), round(sum(sin(i) + cos(i) + sqrt(i) + ln(i) + log10(i) + log2(i) + tanh(i) + asinh(i) + acosh(i+1) + atanh(i/25.0) + ceil(i*0.3) + floor(i*0.3) + trunc(-i*0.3) + mod(i, 3.5) + degrees(i*0.1) + radians(i*10)), 8) FROM cnt",
        ),

        "mem_malloc64_zero_and_sizes" => {
            let z = sqlite3_malloc64(0);
            let mut res = vec![format!("zero={}", z.is_null())];
            for n in [1u64, 7, 8, 15, 64, 4096, 1 << 20] {
                let p = sqlite3_malloc64(n).cast::<u8>();
                assert!(!p.is_null());
                let ms = sqlite3_msize(p.cast());
                let slice = std::slice::from_raw_parts_mut(p, n as usize);
                slice[0] = 0x5a;
                slice[(n - 1) as usize] = 0xa5;
                let (b0, b1) = (slice[0], slice[(n - 1) as usize]);
                sqlite3_free(p.cast());
                res.push(format!("{n}:{}:{b0:#x}:{b1:#x}", ms >= n));
            }
            res.join(",")
        }

        "mem_malloc64_huge_oom" => {
            let a = sqlite3_malloc64(u64::MAX);
            let b = sqlite3_malloc64(1u64 << 40);
            format!("max={},tb={}", a.is_null(), b.is_null())
        }

        "mem_realloc64_null_and_zero" => {
            let r0 = sqlite3_realloc64(null_mut(), 0);
            let p = sqlite3_realloc64(null_mut(), 128).cast::<u8>();
            assert!(!p.is_null());
            let ms = sqlite3_msize(p.cast());
            std::slice::from_raw_parts_mut(p, 128).fill(0x3c);
            let r1 = sqlite3_realloc64(p.cast(), 0);
            format!("r0={},ms_ok={},r1={}", r0.is_null(), ms >= 128, r1.is_null())
        }

        "mem_realloc64_grow_and_shrink" => {
            let p = sqlite3_malloc64(64).cast::<u8>();
            for (i, b) in std::slice::from_raw_parts_mut(p, 64).iter_mut().enumerate() {
                *b = (i & 0xff) as u8;
            }
            let q = sqlite3_realloc64(p.cast(), 4096).cast::<u8>();
            let ms_q = sqlite3_msize(q.cast());
            let q_ok = std::slice::from_raw_parts(q, 64).iter().enumerate().all(|(i, &b)| b == (i & 0xff) as u8);
            for (i, b) in std::slice::from_raw_parts_mut(q, 4096).iter_mut().enumerate() {
                *b = ((i * 7) & 0xff) as u8;
            }
            let r = sqlite3_realloc64(q.cast(), 16).cast::<u8>();
            let ms_r = sqlite3_msize(r.cast());
            let r_ok = std::slice::from_raw_parts(r, 16).iter().enumerate().all(|(i, &b)| b == ((i * 7) & 0xff) as u8);
            sqlite3_free(r.cast());
            format!("q_ok={q_ok},ms_q={},r_ok={r_ok},ms_r={}", ms_q >= 4096, ms_r >= 16)
        }

        "mem_realloc64_oom_preserves_old" => {
            let p = sqlite3_malloc64(128).cast::<u8>();
            std::slice::from_raw_parts_mut(p, 128).fill(0xa5);
            let r = sqlite3_realloc64(p.cast(), u64::MAX);
            let ms = sqlite3_msize(p.cast());
            let intact = std::slice::from_raw_parts(p, 128).iter().all(|&b| b == 0xa5);
            sqlite3_free(p.cast());
            format!("oom={},ms_ok={},intact={intact}", r.is_null(), ms >= 128)
        }

        "mem_memory_used_and_highwater" => {
            let u0 = sqlite3_memory_used();
            let hw0 = sqlite3_memory_highwater(0);
            let p = sqlite3_malloc64(200_000);
            let u1 = sqlite3_memory_used();
            let hw1 = sqlite3_memory_highwater(0);
            sqlite3_free(p);
            let u2 = sqlite3_memory_used();
            let hw2 = sqlite3_memory_highwater(0);
            let prev = sqlite3_memory_highwater(1);
            let hw3 = sqlite3_memory_highwater(0);
            format!(
                "hw0_ge_u0={},u1_inc={},hw1_ge_u1={},u2_dec={},hw2_ge_hw1={},prev_eq_hw2={},hw3_eq_u2={}",
                hw0 >= u0,
                u1 >= u0 + 200_000,
                hw1 >= u1,
                u2 < u1,
                hw2 >= hw1,
                prev == hw2,
                hw3 == u2
            )
        }

        "mem_soft_heap_limit64_api" => {
            let a = sqlite3_soft_heap_limit64(-1);
            let b = sqlite3_soft_heap_limit64(1 << 20);
            let c = sqlite3_soft_heap_limit64(-1);
            let d = sqlite3_soft_heap_limit64(-99);
            let e = sqlite3_soft_heap_limit64(-1);
            let f = sqlite3_soft_heap_limit64(0);
            let g = sqlite3_soft_heap_limit64(-1);
            format!("{a},{b},{c},{d},{e},{f},{g}")
        }

        "mem_soft_and_hard_heap_limit_clamp" => {
            let h0 = sqlite3_hard_heap_limit64(-1);
            let s0 = sqlite3_soft_heap_limit64(8 << 20);
            let h1 = sqlite3_hard_heap_limit64(2 << 20);
            let s_after_h = sqlite3_soft_heap_limit64(-1);
            let s_high = sqlite3_soft_heap_limit64(4 << 20);
            let s_clamped = sqlite3_soft_heap_limit64(-1);
            let s_zero = sqlite3_soft_heap_limit64(0);
            let s_after_zero = sqlite3_soft_heap_limit64(-1);
            sqlite3_hard_heap_limit64(0);
            sqlite3_soft_heap_limit64(0);
            format!("{h0},{s0},{h1},{s_after_h},{s_high},{s_clamped},{s_zero},{s_after_zero}")
        }

        "mem_soft_heap_limit_advisory_cache" => {
            sqlite3_soft_heap_limit64(100_000);
            let db = open_mem();
            exec_ok(db, "CREATE TABLE t(a INT, b TEXT)");
            exec_ok(db, "WITH RECURSIVE c(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM c WHERE i < 3000) INSERT INTO t SELECT i, printf('row_%06d', i) FROM c");
            let r = fmt_rows(query_strs(db, "SELECT count(*), sum(a) FROM t"));
            assert_eq!(sqlite3_close(db), SQLITE_OK);
            sqlite3_soft_heap_limit64(0);
            r
        }

        "mem_release_memory_and_db_release" => {
            let db = open_file(&dir.join("rel.db"));
            exec_ok(db, "CREATE TABLE t(a INT, b TEXT)");
            exec_ok(db, "WITH RECURSIVE c(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM c WHERE i < 2000) INSERT INTO t SELECT i, printf('val_%06d', i) FROM c");
            let r1 = fmt_rows(query_strs(db, "SELECT count(*), sum(a) FROM t"));
            let rc = sqlite3_db_release_memory(db);
            let rel_db: Result<(), i32> = if rc == SQLITE_OK { Ok(()) } else { Err(rc) };
            let rel_global = sqlite3_release_memory(1 << 20);
            let r2 = fmt_rows(query_strs(db, "SELECT count(*), sum(a) FROM t"));
            assert_eq!(sqlite3_close(db), SQLITE_OK);
            format!("r1={r1} db={rel_db:?} gl={rel_global} r2={r2}")
        }

        "mem_randomness_edges" => {
            sqlite3_randomness(0, null_mut());
            let mut empty: [u8; 0] = [];
            sqlite3_randomness(0, empty.as_mut_ptr().cast());
            let mut b1 = [0u8; 32];
            let mut b2 = [0u8; 32];
            sqlite3_randomness(32, b1.as_mut_ptr().cast());
            sqlite3_randomness(32, b2.as_mut_ptr().cast());
            let nz1 = b1.iter().any(|&x| x != 0);
            let nz2 = b2.iter().any(|&x| x != 0);
            let diff = b1 != b2;
            format!("nz1={nz1},nz2={nz2},diff={diff}")
        }

        "mem_sleep_edges" => {
            let s0 = sqlite3_sleep(0);
            let s_neg = sqlite3_sleep(-10);
            let s2 = sqlite3_sleep(2);
            format!("{s0},{s_neg},{s2}")
        }

        "mem_alarm_register_and_clear" => {
            unsafe extern "C" fn cb(_p: *mut c_void, _used: sqlite3_int64, _n: c_int) {}
            let r1 = sqlite3_memory_alarm(Some(cb), null_mut(), 1 << 30);
            let r2 = sqlite3_memory_alarm(None, null_mut(), 0);
            let e1: Result<(), i32> = if r1 == SQLITE_OK { Ok(()) } else { Err(r1) };
            let e2: Result<(), i32> = if r2 == SQLITE_OK { Ok(()) } else { Err(r2) };
            format!("{e1:?},{e2:?}")
        }

        "mem_pragma_soft_and_hard_heap_limit" => run_sql(
            "PRAGMA soft_heap_limit;
             PRAGMA soft_heap_limit = 1048576;
             PRAGMA soft_heap_limit;
             PRAGMA hard_heap_limit = 2097152;
             PRAGMA hard_heap_limit;
             PRAGMA soft_heap_limit = 4194304;
             PRAGMA soft_heap_limit;
             PRAGMA hard_heap_limit = 0;
             PRAGMA soft_heap_limit = 0;
             PRAGMA soft_heap_limit;
             PRAGMA hard_heap_limit;",
        ),

        "mem_db_status64_all_ops" => {
            let db = open_mem();
            exec_ok(db, "CREATE TABLE t(a INT, b TEXT); INSERT INTO t VALUES (1, 'x'), (2, 'y');");
            let mut st = null_mut();
            assert_eq!(sqlite3_prepare_v2(db, c"SELECT * FROM t".as_ptr(), -1, &mut st, null_mut()), SQLITE_OK);
            assert_eq!(sqlite3_step(st), SQLITE_ROW);
            let (mut cu, mut cu_hw) = (0i64, 0i64);
            assert_eq!(sqlite3_db_status64(db, SQLITE_DBSTATUS_CACHE_USED, &mut cu, &mut cu_hw, 0), SQLITE_OK);
            let (mut su, mut su_hw) = (0i64, 0i64);
            assert_eq!(sqlite3_db_status64(db, SQLITE_DBSTATUS_SCHEMA_USED, &mut su, &mut su_hw, 0), SQLITE_OK);
            let (mut stu, mut stu_hw) = (0i64, 0i64);
            assert_eq!(sqlite3_db_status64(db, SQLITE_DBSTATUS_STMT_USED, &mut stu, &mut stu_hw, 0), SQLITE_OK);
            let (mut ch, mut ch_hw) = (0i64, 0i64);
            assert_eq!(sqlite3_db_status64(db, SQLITE_DBSTATUS_CACHE_HIT, &mut ch, &mut ch_hw, 1), SQLITE_OK);
            let (mut ch_after, mut ch_hw2) = (0i64, 0i64);
            assert_eq!(sqlite3_db_status64(db, SQLITE_DBSTATUS_CACHE_HIT, &mut ch_after, &mut ch_hw2, 0), SQLITE_OK);
            assert_eq!(sqlite3_finalize(st), SQLITE_OK);
            assert_eq!(sqlite3_close(db), SQLITE_OK);
            format!(
                "cu_ok={},hw_ok={},su_pos={},stu_pos={},ch_ge0={},ch_reset={}",
                cu > 0,
                cu_hw >= 0,
                su > 0,
                stu > 0,
                ch >= 0,
                ch_after == 0
            )
        }

        "mem_global_status64" => {
            let db = open_mem();
            exec_ok(db, "CREATE TABLE t(a INT); WITH RECURSIVE c(x) AS (VALUES(1) UNION ALL SELECT x+1 FROM c WHERE x<200) INSERT INTO t SELECT x FROM c;");
            let mut results = Vec::new();
            for (name, op) in [
                ("mem", SQLITE_STATUS_MEMORY_USED),
                ("msz", SQLITE_STATUS_MALLOC_SIZE),
                ("mcnt", SQLITE_STATUS_MALLOC_COUNT),
                ("pc", SQLITE_STATUS_PAGECACHE_USED),
                ("ps", SQLITE_STATUS_PARSER_STACK),
            ] {
                let (mut cur, mut hw) = (0i64, 0i64);
                let rc = c_extra::sqlite3_status64(op, &mut cur, &mut hw, 1);
                let (mut cur2, mut hw2) = (0i64, 0i64);
                let rc2 = c_extra::sqlite3_status64(op, &mut cur2, &mut hw2, 0);
                let _ = cur2;
                results.push(format!("{name}:{rc}:{rc2}:{}:{}", cur >= 0 && hw >= cur, hw2 <= hw));
            }
            assert_eq!(sqlite3_close(db), SQLITE_OK);
            results.join(",")
        }

        "mem_memory_alarm_triggers" => {
            use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
            static FIRED: AtomicBool = AtomicBool::new(false);
            static MAX_N: AtomicI64 = AtomicI64::new(0);
            FIRED.store(false, Ordering::SeqCst);
            MAX_N.store(0, Ordering::SeqCst);
            unsafe extern "C" fn cb(_p: *mut c_void, used: sqlite3_int64, n: c_int) {
                FIRED.store(true, Ordering::SeqCst);
                let total = used + n as i64;
                if total > MAX_N.load(Ordering::SeqCst) {
                    MAX_N.store(total, Ordering::SeqCst);
                }
            }
            assert_eq!(sqlite3_memory_alarm(Some(cb), null_mut(), 1024), SQLITE_OK);
            let p = sqlite3_malloc64(65536);
            assert!(!p.is_null());
            sqlite3_free(p);
            assert_eq!(sqlite3_memory_alarm(None, null_mut(), 0), SQLITE_OK);
            format!("fired={},ge1k={}", FIRED.load(Ordering::SeqCst), MAX_N.load(Ordering::SeqCst) >= 1024)
        }

        "math_printf_float_rounding_and_nan" => run_sql(
            "WITH v(x) AS (VALUES (0.5),(1.5),(2.5),(-0.5),(-1.5),(-2.5),(-0.0),(1e309),(-1e309),(9e999/9e999),(4.9406564584124654e-324))
             SELECT group_concat(format('%.0f|%.1f|%g|%e|%.2f', x, x, x, x, x), ';') FROM v;",
        ),

        "math_strtod_exotic_formats" => run_sql(
            "WITH v(s) AS (VALUES
               ('1e-0'),('1e+0'),('0000123.4500'),('1e-324'),
               ('2.2250738585072014e-308'),('1.7976931348623157e+308'),
               ('  -0.0e+0  '),('.0e1'),('0.'),('+Inf'),('-Inf'),('inf'))
             SELECT group_concat(s || ':' || typeof(CAST(s AS REAL)) || ':' || CAST(s AS REAL) || ':' || format('%g', s), ';') FROM v;",
        ),

        "mem_randomness_zero_and_lengths" => {
            let mut b1 = [0u8; 1];
            let mut b17 = [0u8; 17];
            let mut b256 = [0u8; 256];
            sqlite3_randomness(0, b1.as_mut_ptr().cast());
            sqlite3_randomness(1, b1.as_mut_ptr().cast());
            sqlite3_randomness(17, b17.as_mut_ptr().cast());
            sqlite3_randomness(256, b256.as_mut_ptr().cast());
            format!(
                "l1={},l17={},l256={},nz={}",
                b1.len(),
                b17.len(),
                b256.len(),
                b256.iter().any(|&x| x != 0)
            )
        }

        _ => return None,
    };
    Some(out)
}
