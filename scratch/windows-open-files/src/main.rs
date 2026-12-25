//! What an open database costs the next one (ox-sqlite issue 181).
//! args: the version's name, a folder, how many databases, the round
use rusqlite::Connection;
use std::time::Instant;

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1e3
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (who, n, round) = (&a[1], a[3].parse::<usize>().unwrap(), &a[4]);
    for mode in ["wal", "delete"] {
        let d = std::path::Path::new(&a[2]).join(format!("{who}-{n}-{round}-{mode}"));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let (mut open, mut times) = (Vec::new(), Vec::new());
        for i in 0..n {
            let t = Instant::now();
            let c = Connection::open(d.join(format!("m{i}.db"))).unwrap();
            c.execute_batch(&format!("PRAGMA journal_mode={mode}; CREATE TABLE t(a); INSERT INTO t VALUES(1)")).unwrap();
            times.push(ms(t));
            open.push(c);
        }
        let fifth = (n / 5).max(1);
        let sum = |t: &[f64]| t.iter().sum::<f64>();
        let c = Connection::open(d.join("z.db")).unwrap();
        c.execute_batch("CREATE TABLE z(a); INSERT INTO z VALUES(0)").unwrap();
        let mut inserts: Vec<f64> = (0..50)
            .map(|i| {
                let t = Instant::now();
                c.execute("INSERT INTO z VALUES(?1)", [i]).unwrap();
                ms(t)
            })
            .collect();
        inserts.sort_by(f64::total_cmp);
        // (opened again, as a server does with what is there)
        drop(open);
        let t = Instant::now();
        let again: Vec<Connection> = (0..n)
            .map(|i| {
                let c = Connection::open(d.join(format!("m{i}.db"))).unwrap();
                c.query_row("SELECT a FROM t", [], |r| r.get::<_, i64>(0)).unwrap();
                c
            })
            .collect();
        println!(
            "RESULT {who:<8} n={n:<4} {mode:<6} round {round}: all {:9.1} ms, first fifth {:8.1}, last fifth {:8.1}, insert (median) {:7.3}, opened again {:9.1}",
            sum(&times), sum(&times[..fifth]), sum(&times[n - fifth..]), inserts[25], ms(t)
        );
        drop((again, c));
        let _ = std::fs::remove_dir_all(&d);
    }
}
