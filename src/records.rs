use rusqlite::{Connection, Result, params};
use std::{
    collections::HashMap,
    sync::mpsc::{self, Sender},
    thread,
};
#[derive(Default)]
pub struct Records {
    pub launches: Vec<(String, String)>,
    choices: Vec<(String, String)>,
    pub recent: Vec<String>,
    pub last_used: HashMap<String, u64>,
    pub counts: HashMap<String, i32>,
    pub favorites: std::collections::BTreeMap<String, String>,
    pub hidden: std::collections::BTreeMap<String, String>,
    pub pins: HashMap<String, String>,
    pub disabled: bool,
    writer: Option<(Sender<Change>, thread::JoinHandle<()>)>,
}
enum Change {
    Use(String, String, String),
    Favorite(String, Option<String>),
    Pin(String, Option<String>),
    Hidden(String, Option<String>),
    Disable(bool),
    ClearHistory,
    ClearRanking,
}
#[test]
fn upgrade_records() {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch("CREATE TABLE history(n INTEGER PRIMARY KEY,q TEXT UNIQUE);INSERT INTO history VALUES(1,'旧记录');PRAGMA user_version=1;").unwrap();
    migrate(&db).unwrap();
    // A fully migrated database must not require a write transaction on startup.
    db.execute_batch("PRAGMA query_only=ON").unwrap();
    migrate(&db).unwrap();
    db.execute_batch("PRAGMA query_only=OFF").unwrap();
    assert_eq!(
        db.query_row("SELECT q FROM history", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "旧记录"
    );
    db.execute_batch("PRAGMA user_version=99").unwrap();
    assert!(migrate(&db).is_err());
    assert_eq!(
        db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        99
    );
}
fn migrate(db: &Connection) -> Result<()> {
    let version = db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))?;
    if version > 1 {
        return Err(rusqlite::Error::InvalidQuery);
    }
    db.execute_batch(
        "PRAGMA busy_timeout=2000; BEGIN;
CREATE TABLE IF NOT EXISTS launches(n INTEGER PRIMARY KEY,id TEXT UNIQUE,name TEXT);
CREATE TABLE IF NOT EXISTS history(n INTEGER PRIMARY KEY,q TEXT UNIQUE);
CREATE TABLE IF NOT EXISTS choices(q TEXT PRIMARY KEY,id TEXT);
CREATE TABLE IF NOT EXISTS usage_days(id TEXT PRIMARY KEY,day INTEGER);
CREATE TABLE IF NOT EXISTS counts(id TEXT PRIMARY KEY,n INTEGER);
CREATE TABLE IF NOT EXISTS favorites(id TEXT PRIMARY KEY,name TEXT);
CREATE TABLE IF NOT EXISTS hidden(id TEXT PRIMARY KEY,name TEXT);
CREATE TABLE IF NOT EXISTS pins(q TEXT PRIMARY KEY,id TEXT);
CREATE TABLE IF NOT EXISTS preferences(k TEXT PRIMARY KEY,v INTEGER);",
    )?;
    // Rewriting the same schema version forces a journal write on every launch.
    if version != 1 {
        db.pragma_update(None, "user_version", 1)?;
    }
    db.execute_batch("COMMIT;")
}
fn apply(db: &mut Connection, c: Change) -> Result<()> {
    let t = db.transaction()?;
    match c {
        Change::Use(q, id, name) => {
            t.execute(
                "INSERT OR REPLACE INTO launches(id,name) VALUES(?,?)",
                params![id, name],
            )?;
            t.execute("DELETE FROM launches WHERE n NOT IN (SELECT n FROM launches ORDER BY n DESC LIMIT 20)",[])?;
            if !q.is_empty() {
                t.execute("INSERT OR REPLACE INTO history(q) VALUES(?)", [&q])?;
                t.execute(
                    "INSERT OR REPLACE INTO choices VALUES(?,?)",
                    params![keyword(&q), id],
                )?;
                t.execute("DELETE FROM history WHERE n NOT IN (SELECT n FROM history ORDER BY n DESC LIMIT 200)",[])?;
                t.execute(
                    "DELETE FROM choices WHERE rowid NOT IN (SELECT rowid FROM choices ORDER BY rowid DESC LIMIT 200)",
                    [],
                )?;
            }
            t.execute(
                "INSERT OR REPLACE INTO usage_days VALUES(?,?)",
                params![id, today()],
            )?;
            t.execute(
                "INSERT INTO counts VALUES(?,1) ON CONFLICT(id) DO UPDATE SET n=min(2147483647,n+1)",
                [id],
            )?;
        }
        Change::Favorite(id, Some(name)) => {
            t.execute(
                "INSERT OR REPLACE INTO favorites VALUES(?,?)",
                params![id, name],
            )?;
        }
        Change::Favorite(id, None) => {
            t.execute("DELETE FROM favorites WHERE id=?", [id])?;
        }
        Change::Hidden(id, Some(name)) => {
            t.execute(
                "INSERT OR REPLACE INTO hidden VALUES(?,?)",
                params![id, name],
            )?;
        }
        Change::Hidden(id, None) => {
            t.execute("DELETE FROM hidden WHERE id=?", [id])?;
        }
        Change::Pin(q, Some(id)) => {
            t.execute("INSERT OR REPLACE INTO pins VALUES(?,?)", params![q, id])?;
        }
        Change::Pin(q, None) => {
            t.execute("DELETE FROM pins WHERE q=?", [q])?;
        }
        Change::Disable(v) => {
            t.execute(
                "INSERT OR REPLACE INTO preferences VALUES('disabled',?)",
                [v],
            )?;
        }
        Change::ClearHistory => t.execute_batch("DELETE FROM history;DELETE FROM launches;")?,
        Change::ClearRanking => {
            t.execute_batch("DELETE FROM choices;DELETE FROM counts;DELETE FROM usage_days;")?
        }
    }
    t.commit()
}
pub fn today() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        / 86400
}
pub fn decay(signal: i32, age: u64) -> i32 {
    signal * 30 / (30 + age.min(3650) as i32)
}
#[test]
fn age_weight() {
    assert_eq!(decay(140, 0), 140);
    assert_eq!(decay(140, 30), 70);
    assert_eq!(decay(140, 90), 35);
    assert_eq!(decay(140, u64::MAX), 1);
}
pub fn keyword(q: &str) -> String {
    q.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}
fn private(q: &str) -> bool {
    let lower = q.trim().to_lowercase();
    lower.is_empty()
        || lower.starts_with('>')
        || lower.contains("://")
        || lower.contains('?')
        || matches!(lower.split_whitespace().next(), Some("g" | "wiki"))
}
impl Records {
    pub fn load(db: Connection) -> Result<Self> {
        migrate(&db)?;
        let launches = db
            .prepare("SELECT id,name FROM launches ORDER BY n DESC LIMIT 20")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_>>()?;
        let recent = db
            .prepare("SELECT q FROM history ORDER BY n DESC LIMIT 200")?
            .query_map([], |r| r.get(0))?
            .collect::<Result<_>>()?;
        let choices = db
            .prepare("SELECT q,id FROM choices ORDER BY rowid DESC LIMIT 200")?
            .query_map([], |r| Ok((keyword(&r.get::<_, String>(0)?), r.get(1)?)))?
            .collect::<Result<_>>()?;
        let last_used = db
            .prepare("SELECT id,day FROM usage_days WHERE day>=0")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_>>()?;
        let counts = db
            .prepare("SELECT id,n FROM counts")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_>>()?;
        let favorites = db
            .prepare("SELECT id,name FROM favorites")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_>>()?;
        let hidden = db
            .prepare("SELECT id,name FROM hidden")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_>>()?;
        let pins = db
            .prepare("SELECT q,id FROM pins")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_>>()?;
        let disabled = db.query_row(
            "SELECT coalesce((SELECT v FROM preferences WHERE k='disabled'),0)",
            [],
            |r| r.get(0),
        )?;
        let (tx, rx) = mpsc::channel();
        let join = thread::spawn(move || {
            let mut db = db;
            for c in rx {
                if apply(&mut db, c).is_err() {
                    break;
                }
            }
        });
        Ok(Self {
            launches,
            recent,
            choices,
            counts,
            last_used,
            favorites,
            hidden,
            pins,
            disabled,
            writer: Some((tx, join)),
        })
    }
    fn send(&self, c: Change) {
        if let Some((tx, _)) = &self.writer {
            let _ = tx.send(c);
        }
    }
    #[cfg(test)]
    pub fn record(&mut self, q: &str, id: &str) {
        self.launched(q, id, id)
    }
    pub fn launched(&mut self, q: &str, id: &str, name: &str) {
        if self.disabled || (!q.trim().is_empty() && private(q)) {
            return;
        }
        let q = q.trim().to_owned();
        self.launches
            .retain(|(path, _)| !path.eq_ignore_ascii_case(id));
        self.launches.insert(0, (id.into(), name.into()));
        self.launches.truncate(20);
        if !q.is_empty() {
            self.recent.retain(|x| *x != q);
            self.recent.insert(0, q.clone());
            self.recent.truncate(200);
            let normalized = keyword(&q);
            self.choices.retain(|(key, _)| key != &normalized);
            self.choices.insert(0, (normalized, id.into()));
            self.choices.truncate(200);
        }
        self.last_used.insert(id.into(), today());
        let count = self.counts.entry(id.into()).or_default();
        *count = count.saturating_add(1);
        self.send(Change::Use(q, id.into(), name.into()))
    }
    pub fn preferred(&self, q: &str) -> Option<&String> {
        if self.disabled {
            None
        } else {
            let normalized = keyword(q);
            self.choices
                .iter()
                .find(|(key, _)| key == &normalized)
                .map(|(_, id)| id)
        }
    }
    pub fn toggle(&mut self) {
        self.disabled = !self.disabled;
        self.send(Change::Disable(self.disabled))
    }
    pub fn clear(&mut self) {
        self.clear_history();
        self.clear_ranking();
    }
    pub fn clear_history(&mut self) {
        self.launches.clear();
        self.recent.clear();
        self.send(Change::ClearHistory);
    }
    pub fn clear_ranking(&mut self) {
        self.choices.clear();
        self.counts.clear();
        self.last_used.clear();
        self.send(Change::ClearRanking)
    }
    pub fn favorite(&mut self, id: String, name: String) {
        let next = if self.favorites.remove(&id).is_some() {
            None
        } else {
            self.favorites.insert(id.clone(), name.clone());
            Some(name)
        };
        self.send(Change::Favorite(id, next))
    }
    pub fn is_hidden(&self, id: &str) -> bool {
        !self.hidden.is_empty() && self.hidden.contains_key(&id.to_lowercase())
    }
    pub fn hide(&mut self, id: &str, name: Option<String>) {
        let key = id.to_lowercase();
        if let Some(n) = &name {
            self.hidden.insert(key.clone(), n.clone());
        } else {
            self.hidden.remove(&key);
        }
        self.send(Change::Hidden(key, name))
    }
    pub fn pin(&mut self, q: &str, id: &str) {
        let q = keyword(q);
        let next = if self.pins.get(&q).is_some_and(|x| x == id) {
            self.pins.remove(&q);
            None
        } else {
            self.pins.insert(q.clone(), id.into());
            Some(id.into())
        };
        self.send(Change::Pin(q, next))
    }
}
impl Drop for Records {
    fn drop(&mut self) {
        if let Some((tx, j)) = self.writer.take() {
            drop(tx);
            let _ = j.join();
        }
    }
}
#[test]
fn restart() {
    let path = std::env::temp_dir().join(format!("wox-test-{}.sqlite", std::process::id()));
    let load = || Records::load(Connection::open(&path).unwrap()).unwrap();
    {
        let mut r = load();
        for q in ["g hello", "wiki word", "> cmd", "https://a?a", "ok"] {
            r.record(q, "id")
        }
        r.pin("ok", "id");
        r.favorite("id".into(), "测试".into());
        r.toggle();
        r.record("ignored", "id");
    }
    {
        let mut r = load();
        assert_eq!(r.favorites["id"], "测试");
        assert_eq!(r.launches[0].0, "id");
        assert!(r.disabled);
        assert_eq!(r.recent, ["ok"]);
        assert!(r.preferred("ok").is_none());
        r.toggle();
        assert_eq!(r.preferred("ok").unwrap(), "id");
        r.record("ok", "second");
        assert_eq!(r.preferred(" ok ").unwrap(), "second");
        assert_eq!(r.counts["id"], 1);
        assert!(r.last_used.contains_key("id"));
        assert_eq!(r.pins["ok"], "id");
        r.hide("APP", Some("Test".into()));
        r.record("Test  QUERY", "test");
        r.clear_history();
        r.record("next", "new");
    }
    {
        let mut r = load();
        assert_eq!(r.recent, ["next"]);
        assert!(r.is_hidden("app"));
        assert_eq!(r.preferred(" test query ").unwrap(), "test");
        r.hide("app", None);
        assert_eq!(r.preferred("ok").unwrap(), "second");
        r.clear_ranking();
    }
    {
        let mut r = load();
        assert!(r.hidden.is_empty());
        assert!(r.preferred("ok").is_none() && r.counts.is_empty());
        assert_eq!(r.recent, ["next"]);
        assert_eq!(r.launches[0].0, "new");
        r.clear();
        r.pin("ok", "id");
    }
    {
        let r = load();
        assert_eq!(r.favorites["id"], "测试");
        assert!(r.launches.is_empty() && r.choices.is_empty());
        assert!(r.recent.is_empty() && r.counts.is_empty() && r.pins.is_empty())
    }
    std::fs::remove_file(path).unwrap()
}

#[test]
fn upgrade_110_data() {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(
        "CREATE TABLE launches(n INTEGER PRIMARY KEY,id TEXT UNIQUE,name TEXT);
CREATE TABLE history(n INTEGER PRIMARY KEY,q TEXT UNIQUE);
CREATE TABLE choices(q TEXT PRIMARY KEY,id TEXT);
CREATE TABLE counts(id TEXT PRIMARY KEY,n INTEGER);
CREATE TABLE favorites(id TEXT PRIMARY KEY,name TEXT);
CREATE TABLE pins(q TEXT PRIMARY KEY,id TEXT);
CREATE TABLE preferences(k TEXT PRIMARY KEY,v INTEGER);
INSERT INTO launches VALUES(1,'app','编辑器');
INSERT INTO history VALUES(1,'VS Code');
INSERT INTO choices VALUES('VS Code','app');
INSERT INTO counts VALUES('app',17);
INSERT INTO favorites VALUES('app','编辑器');
INSERT INTO pins VALUES('vs code','app');
INSERT INTO preferences VALUES('disabled',0);
PRAGMA user_version=1;",
    )
    .unwrap();
    let records = Records::load(db).unwrap();
    assert_eq!(records.launches[0].0, "app");
    assert_eq!(records.recent, ["VS Code"]);
    assert_eq!(records.preferred("vs  code").unwrap(), "app");
    assert_eq!(records.counts["app"], 17);
    assert_eq!(records.favorites["app"], "编辑器");
    assert_eq!(records.pins["vs code"], "app");
    assert!(records.hidden.is_empty());
}
