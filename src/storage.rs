#[cfg(feature = "rusqlite")]
pub fn roundtrip() -> rusqlite::Result<()> {
    // Empty filename creates a private temporary database, deleted on close.
    let db = rusqlite::Connection::open("")?;
    db.execute_batch("CREATE TABLE sample(name TEXT PRIMARY KEY);")?;
    db.execute("INSERT INTO sample VALUES (?1)", ["中文"])?;
    db.query_row("SELECT 1 FROM sample WHERE name=?1", ["中文"], |_| Ok(()))
}
#[cfg(all(test, feature = "rusqlite"))]
#[test]
fn temporary_database() {
    roundtrip().unwrap()
}
