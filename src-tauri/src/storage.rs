use rusqlite::{Connection, params};
use serde::Serialize;
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::Path,
    sync::Mutex,
};
pub type R<T> = Result<T, String>;
pub fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
pub fn now() -> String {
    chrono::Utc::now().to_rfc3339()
}
pub fn atomic(path: &Path, data: &[u8]) -> R<()> {
    let tmp = path.with_extension("tmp");
    let mut f = OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(&tmp)
        .map_err(err)?;
    f.write_all(data).and_then(|_| f.sync_all()).map_err(err)?;
    fs::rename(&tmp, path).map_err(err)?;
    if let Some(parent) = path.parent() {
        fs::File::open(parent)
            .and_then(|f| f.sync_all())
            .map_err(err)?
    }
    Ok(())
}
#[derive(Default, Debug)]
pub struct Overview {
    pub dictations: i64,
    pub words: u64,
    pub samples: i64,
    pub recent: Vec<(String, u64, i64)>,
}
pub struct Store(Mutex<Connection>, #[allow(dead_code)] fs::File);
#[derive(Serialize)]
pub struct Entry {
    pub id: String,
    pub started_at: String,
    pub status: String,
    pub raw_text: String,
    pub final_text: String,
    pub insertion_status: String,
    pub error: String,
    pub samples: i64,
}
impl Store {
    pub fn open(root: &Path) -> R<Self> {
        fs::create_dir_all(root).map_err(err)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(root, fs::Permissions::from_mode(0o700)).map_err(err)?;
        }
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(root.join("instance.lock"))
            .map_err(err)?;
        #[cfg(unix)]
        {
            use std::os::fd::AsRawFd;
            if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
                return Err("Another Superflow process owns this library".into());
            }
        }
        let db = Connection::open(root.join("dictation.sqlite3")).map_err(err)?;
        db.busy_timeout(std::time::Duration::from_secs(3))
            .map_err(err)?;
        db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL; CREATE TABLE IF NOT EXISTS sessions(id TEXT PRIMARY KEY, started_at TEXT NOT NULL, ended_at TEXT, status TEXT NOT NULL, raw_text TEXT NOT NULL DEFAULT '', final_text TEXT NOT NULL DEFAULT '', insertion_status TEXT NOT NULL DEFAULT 'none', error TEXT NOT NULL DEFAULT '', samples INTEGER NOT NULL DEFAULT 0); CREATE INDEX IF NOT EXISTS history_time ON sessions(started_at DESC,id DESC); CREATE INDEX IF NOT EXISTS recovery_status ON sessions(status); CREATE TABLE IF NOT EXISTS settings(key TEXT PRIMARY KEY,value TEXT NOT NULL); CREATE TABLE IF NOT EXISTS dictionary(spoken TEXT PRIMARY KEY, canonical TEXT NOT NULL); UPDATE sessions SET status='interrupted', insertion_status=CASE WHEN insertion_status='posting' THEN 'uncertain' ELSE insertion_status END WHERE status IN ('recording','processing','inserting');").map_err(err)?;
        Ok(Self(Mutex::new(db), lock))
    }
    fn conn(&self) -> R<std::sync::MutexGuard<'_, Connection>> {
        self.0.lock().map_err(err)
    }
    pub fn begin(&self, id: &str) -> R<()> {
        self.conn()?
            .execute(
                "INSERT INTO sessions(id,started_at,status) VALUES(?1,?2,'recording')",
                params![id, now()],
            )
            .map_err(err)?;
        Ok(())
    }
    pub fn discard(&self, id: &str) -> R<()> {
        let deleted = self.conn()?.execute(
            "DELETE FROM sessions WHERE id=?1 AND status='recording' AND insertion_status='none' AND final_text=''",
            [id],
        ).map_err(err)?;
        if deleted != 1 {
            return Err("Recording can no longer be discarded".into());
        }
        Ok(())
    }
    pub fn state(&self, id: &str, status: &str) -> R<()> {
        self.conn()?
            .execute(
                "UPDATE sessions SET status=?2 WHERE id=?1",
                params![id, status],
            )
            .map_err(err)?;
        Ok(())
    }
    pub fn raw(&self, id: &str, text: &str, samples: u64) -> R<()> {
        self.conn()?
            .execute(
                "UPDATE sessions SET raw_text=?2,samples=?3,status='processing' WHERE id=?1",
                params![id, text, samples as i64],
            )
            .map_err(err)?;
        Ok(())
    }
    pub fn final_text(&self, id: &str, text: &str) -> R<()> {
        // Only a session still being processed may commit final text. This
        // refuses to resurrect failed/interrupted/complete rows into
        // 'inserting' (the degraded-cleanup failure path relies on it).
        let n=self.conn()?.execute("UPDATE sessions SET final_text=?2,status='inserting' WHERE id=?1 AND final_text='' AND status='processing'",params![id,text]).map_err(err)?;
        if n != 1 {
            return Err("Final text was already committed".into());
        }
        Ok(())
    }
    pub fn posting(&self, id: &str) -> R<()> {
        let n=self.conn()?.execute("UPDATE sessions SET insertion_status='posting' WHERE id=?1 AND status='inserting' AND insertion_status='none'",[id]).map_err(err)?;
        if n != 1 {
            return Err("Insertion already attempted".into());
        }
        Ok(())
    }
    pub fn finish_empty(&self, id: &str) -> R<()> {
        let n=self.conn()?.execute("UPDATE sessions SET status='complete',insertion_status='no_speech',ended_at=?2 WHERE id=?1 AND status='processing' AND insertion_status='none' AND final_text=''",params![id,now()]).map_err(err)?;
        if n != 1 {
            return Err("Empty dictation was already finalized".into());
        }
        Ok(())
    }
    pub fn finish(&self, id: &str, outcome: &str) -> R<Option<u64>> {
        use rusqlite::OptionalExtension;
        let mut conn = self.conn()?;
        let tx = conn.transaction().map_err(err)?;
        let text: String = tx
            .query_row(
                "SELECT final_text FROM sessions WHERE id=?1 AND status='inserting'",
                [id],
                |r| r.get(0),
            )
            .map_err(err)?;
        let previous: Option<String> = tx
            .query_row(
                "SELECT value FROM settings WHERE key='word_total_v1'",
                [],
                |r| r.get(0),
            )
            .optional()
            .map_err(err)?;
        // Initialize once from existing completed local dictations. Imported historical
        // sessions do not trigger retroactive achievements.
        let before = match previous {
            Some(v) => v.parse::<u64>().map_err(err)?,
            None => {
                let mut stmt=tx.prepare("SELECT final_text FROM sessions WHERE status='complete' AND insertion_status NOT IN ('practice','no_speech','legacy_import')").map_err(err)?;
                let rows = stmt.query_map([], |r| r.get::<_, String>(0)).map_err(err)?;
                let mut total = 0u64;
                for row in rows {
                    total = total.saturating_add(word_count(&row.map_err(err)?))
                }
                total
            }
        };
        let after = if outcome == "practice" {
            before
        } else {
            before.saturating_add(word_count(&text))
        };
        let milestone = [1000u64, 5000, 10000, 15000]
            .into_iter()
            .rev()
            .find(|n| before < *n && after >= *n);
        let changed=tx.execute("UPDATE sessions SET status='complete',insertion_status=?2,ended_at=?3 WHERE id=?1 AND status='inserting'",params![id,outcome,now()]).map_err(err)?;
        if changed != 1 {
            return Err("Session already finalized".into());
        }
        tx.execute("INSERT INTO settings(key,value) VALUES('word_total_v1',?1) ON CONFLICT(key) DO UPDATE SET value=excluded.value",[after.to_string()]).map_err(err)?;
        tx.commit().map_err(err)?;
        Ok(milestone)
    }
    pub fn fail(&self, id: &str, message: &str) -> R<()> {
        self.conn()?.execute("UPDATE sessions SET status='failed',error=?2,ended_at=?3,insertion_status=CASE WHEN insertion_status='posting' THEN 'uncertain' ELSE insertion_status END WHERE id=?1",params![id,message,now()]).map_err(err)?;
        Ok(())
    }
    pub fn history(&self, offset: u32, query: &str) -> R<Vec<Entry>> {
        let conn = self.conn()?;
        let mut s=conn.prepare("SELECT id,started_at,status,raw_text,final_text,insertion_status,error,samples FROM sessions WHERE insertion_status NOT IN ('practice','no_speech') AND (instr(lower(raw_text||' '||final_text),lower(?1))>0 OR ?1='') ORDER BY started_at DESC,id DESC LIMIT 40 OFFSET ?2").map_err(err)?;
        let rows = s
            .query_map(params![query, offset], |r| {
                Ok(Entry {
                    id: r.get(0)?,
                    started_at: r.get(1)?,
                    status: r.get(2)?,
                    raw_text: r.get(3)?,
                    final_text: r.get(4)?,
                    insertion_status: r.get(5)?,
                    error: r.get(6)?,
                    samples: r.get(7)?,
                })
            })
            .map_err(err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(err)
    }
    pub fn setting(&self, key: &str) -> R<Option<String>> {
        let conn = self.conn()?;
        use rusqlite::OptionalExtension;
        conn.query_row("SELECT value FROM settings WHERE key=?1", [key], |r| {
            r.get(0)
        })
        .optional()
        .map_err(err)
    }
    pub fn set(&self, key: &str, value: &str) -> R<()> {
        self.conn()?.execute("INSERT INTO settings VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",params![key,value]).map_err(err)?;
        Ok(())
    }
    pub fn dictionary(&self) -> R<Vec<(String, String)>> {
        let c = self.conn()?;
        let mut s=c.prepare("SELECT spoken,canonical FROM dictionary ORDER BY length(spoken) DESC,spoken LIMIT 1000").map_err(err)?;
        let r = s
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(err)?;
        r.collect::<Result<Vec<_>, _>>().map_err(err)
    }
    pub fn add_word(&self, spoken: &str, canonical: &str) -> R<()> {
        if spoken.trim().is_empty()
            || canonical.trim().is_empty()
            || spoken.len() > 128
            || canonical.len() > 128
        {
            return Err("Enter two terms of 1–128 bytes".into());
        }
        let key = spoken.trim().to_lowercase();
        let n=self.conn()?.execute("INSERT INTO dictionary(spoken,canonical) SELECT ?1,?2 WHERE (SELECT count(*) FROM dictionary)<1000 OR EXISTS(SELECT 1 FROM dictionary WHERE spoken=?1) ON CONFLICT(spoken) DO UPDATE SET canonical=excluded.canonical",params![key,canonical.trim()]).map_err(err)?;
        if n != 1 {
            return Err("Dictionary limit reached".into());
        }
        Ok(())
    }
    pub fn import_legacy(&self, path: &Path) -> R<(usize, usize)> {
        use rusqlite::OpenFlags;
        let source = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(err)?;
        source
            .busy_timeout(std::time::Duration::from_secs(3))
            .map_err(err)?;
        source
            .execute_batch("PRAGMA query_only=ON; BEGIN")
            .map_err(err)?;
        let version: i64 = source
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(err)?;
        if !(1..=6).contains(&version) {
            return Err(format!("Unsupported legacy schema version {version}"));
        }
        let mut dest = self.conn()?;
        let tx = dest.transaction().map_err(err)?;
        let mut sessions = 0usize;
        let mut words = 0usize;
        {
            let mut q=source.prepare("SELECT s.id,s.started_at,s.ended_at,s.status,g.idx,g.raw_text,g.cleaned_text FROM sessions s LEFT JOIN segments g ON g.session_id=s.id WHERE s.kind='dictation' ORDER BY s.id,g.idx").map_err(err)?;
            let mut rows = q.query([]).map_err(err)?;
            let mut current: Option<(String, String, Option<String>, String, String, String)> =
                None;
            let flush =
                |entry: (String, String, Option<String>, String, String, String)| -> R<usize> {
                    let (id, start, end, status, raw, clean) = entry;
                    if raw.is_empty() && clean.is_empty() {
                        return Ok(0);
                    }
                    let imported_status =
                        if ["recording", "finalizing", "interrupted"].contains(&status.as_str()) {
                            "interrupted"
                        } else {
                            "complete"
                        };
                    tx.execute("INSERT OR IGNORE INTO sessions(id,started_at,ended_at,status,raw_text,final_text,insertion_status,error,samples) VALUES(?1,?2,?3,?4,?5,?6,'legacy_import','',0)",params![id,start,end,imported_status,raw,clean]).map_err(err)
                };
            let time = |seconds: f64| -> R<String> {
                if !seconds.is_finite() {
                    return Err("Invalid legacy timestamp".into());
                }
                chrono::DateTime::from_timestamp_millis((seconds * 1000.) as i64)
                    .map(|t| t.to_rfc3339())
                    .ok_or("Invalid legacy timestamp".into())
            };
            while let Some(row) = rows.next().map_err(err)? {
                let id: String = row.get(0).map_err(err)?;
                // The donor uses UUID identifiers; retain a deterministic identity across imports.
                let id = uuid::Uuid::parse_str(&id).map_err(err)?.to_string();
                if current.as_ref().is_none_or(|entry| entry.0 != id) {
                    if let Some(entry) = current.take() {
                        sessions += flush(entry)?
                    }
                    let start = time(row.get(1).map_err(err)?)?;
                    let end: Option<f64> = row.get(2).map_err(err)?;
                    current = Some((
                        id,
                        start,
                        end.map(time).transpose()?,
                        row.get(3).map_err(err)?,
                        String::new(),
                        String::new(),
                    ));
                }
                let raw: Option<String> = row.get(5).map_err(err)?;
                let clean: Option<String> = row.get(6).map_err(err)?;
                if let Some(entry) = current.as_mut() {
                    if let Some(raw) = raw.filter(|text| !text.is_empty()) {
                        if !entry.4.is_empty() {
                            entry.4.push('\n')
                        }
                        entry.4.push_str(&raw)
                    }
                    if let Some(clean) = clean.filter(|text| !text.is_empty()) {
                        if !entry.5.is_empty() {
                            entry.5.push('\n')
                        }
                        entry.5.push_str(&clean)
                    }
                }
            }
            if let Some(entry) = current.take() {
                sessions += flush(entry)?
            }
        }
        {
            // Scoped and learned rules stay in the original. Never broaden their application.
            let sql = if version >= 5 {
                "SELECT triggers,canonical FROM lexicon_entries WHERE enabled=1 AND kind='term' AND source='user' AND app_scope IS NULL"
            } else {
                "SELECT triggers,canonical FROM lexicon_entries WHERE enabled=1 AND kind='term' AND source='user'"
            };
            let mut q = source.prepare(sql).map_err(err)?;
            let mut rows = q.query([]).map_err(err)?;
            while let Some(row) = rows.next().map_err(err)? {
                let triggers: String = row.get(0).map_err(err)?;
                let canonical: String = row.get(1).map_err(err)?;
                let triggers: Vec<String> = serde_json::from_str(&triggers).map_err(err)?;
                for spoken in triggers {
                    if !spoken.trim().is_empty()
                        && !canonical.trim().is_empty()
                        && spoken.len() <= 128
                        && canonical.len() <= 128
                    {
                        words+=tx.execute("INSERT OR IGNORE INTO dictionary(spoken,canonical) SELECT ?1,?2 WHERE (SELECT count(*) FROM dictionary)<1000",params![spoken.trim(),canonical.trim()]).map_err(err)?;
                    }
                }
            }
        }
        tx.execute("INSERT INTO settings(key,value) VALUES('legacy_import','complete') ON CONFLICT(key) DO UPDATE SET value=excluded.value",[]).map_err(err)?;
        tx.commit().map_err(err)?;
        Ok((sessions, words))
    }
    pub fn get_entry(&self, id: &str) -> R<Entry> {
        self.conn()?.query_row("SELECT id,started_at,status,raw_text,final_text,insertion_status,error,samples FROM sessions WHERE id=?1",[id],|r|Ok(Entry{id:r.get(0)?,started_at:r.get(1)?,status:r.get(2)?,raw_text:r.get(3)?,final_text:r.get(4)?,insertion_status:r.get(5)?,error:r.get(6)?,samples:r.get(7)?})).map_err(err)
    }
    pub fn remove_word(&self, spoken: &str) -> R<()> {
        if spoken.len() > 128 {
            return Err("Term exceeds limit".into());
        }
        self.conn()?
            .execute("DELETE FROM dictionary WHERE spoken=?1", [spoken])
            .map_err(err)?;
        Ok(())
    }
    pub fn recoverable(&self, id: &str) -> R<bool> {
        self.conn()?.query_row("SELECT count(*) FROM sessions WHERE id=?1 AND status IN ('interrupted','failed') AND final_text='' AND insertion_status='none'",[id],|r|r.get::<_,i64>(0)).map(|n|n==1).map_err(err)
    }
    /// Dashboard totals from real rows only: completed, non-practice, non-empty
    /// dictations (legacy imports included; they carry text but no audio).
    /// `recent` lists the last `days` days for the per-day chart; the caller
    /// buckets by its local calendar.
    pub fn overview(&self, days: u32) -> R<Overview> {
        let since = (chrono::Utc::now() - chrono::Duration::days(i64::from(days))).to_rfc3339();
        let conn = self.conn()?;
        let mut s = conn
            .prepare("SELECT started_at,final_text,raw_text,samples FROM sessions WHERE status='complete' AND insertion_status NOT IN ('practice','no_speech') ORDER BY started_at DESC,id DESC")
            .map_err(err)?;
        let rows = s
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)?,
                ))
            })
            .map_err(err)?;
        let mut out = Overview::default();
        for row in rows {
            let (started, final_text, raw, samples) = row.map_err(err)?;
            let words = word_count(if final_text.is_empty() { &raw } else { &final_text });
            out.dictations += 1;
            out.words = out.words.saturating_add(words);
            out.samples = out.samples.saturating_add(samples.max(0));
            if started >= since {
                out.recent.push((started, words, samples.max(0)));
            }
        }
        Ok(out)
    }
    pub fn stats(&self) -> R<(i64, i64)> {
        self.conn()?.query_row("SELECT count(*),coalesce(sum(samples),0) FROM sessions WHERE status='complete' AND insertion_status NOT IN ('practice','no_speech')",[],|r|Ok((r.get(0)?,r.get(1)?))).map_err(err)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn discard_only_removes_an_unfinished_recording() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let store = Store::open(&dir).unwrap();
        store.begin("cancel").unwrap();
        store.begin("keep").unwrap();
        store.raw("keep", "saved", 16000).unwrap();
        store.discard("cancel").unwrap();
        assert!(store.get_entry("cancel").is_err());
        assert!(!store.recoverable("cancel").unwrap());
        assert!(store.discard("keep").is_err());
        assert_eq!(store.get_entry("keep").unwrap().raw_text, "saved");
        drop(store);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn uncertain_delivery_never_reposts() {
        let p = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let s = Store::open(&p).unwrap();
        s.begin("x").unwrap();
        s.raw("x", "hello", 16000).unwrap();
        s.final_text("x", "Hello.").unwrap();
        s.posting("x").unwrap();
        assert!(s.posting("x").is_err());
        drop(s);
        let s = Store::open(&p).unwrap();
        let rows = s.history(0, "").unwrap();
        assert_eq!(rows[0].insertion_status, "uncertain");
        assert!(s.posting("x").is_err());
        drop(s);
        fs::remove_dir_all(p).unwrap();
    }
}

#[cfg(test)]
mod legacy_tests {
    use super::*;
    #[test]
    fn imports_once_without_changing_source() {
        let base = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        fs::create_dir_all(&base).unwrap();
        let legacy = base.join("old.sqlite");
        let db = Connection::open(&legacy).unwrap();
        db.execute_batch("PRAGMA user_version=6; CREATE TABLE sessions(id TEXT,kind TEXT,started_at REAL,ended_at REAL,status TEXT); CREATE TABLE segments(session_id TEXT,idx INTEGER,raw_text TEXT,cleaned_text TEXT); CREATE TABLE lexicon_entries(triggers TEXT,canonical TEXT,enabled INTEGER,kind TEXT,source TEXT,app_scope TEXT);").unwrap();
        let id = uuid::Uuid::new_v4().to_string();
        db.execute(
            "INSERT INTO sessions VALUES(?1,'dictation',1700000000,1700000001,'complete')",
            [&id],
        )
        .unwrap();
        db.execute(
            "INSERT INTO segments VALUES(?1,0,'raw words','Clean words.')",
            [&id],
        )
        .unwrap();
        db.execute(
            "INSERT INTO lexicon_entries VALUES(?1,'Superflow',1,'term','user',NULL)",
            [r#"["super flow"]"#],
        )
        .unwrap();
        drop(db);
        let before = fs::read(&legacy).unwrap();
        let dest = base.join("new");
        let store = Store::open(&dest).unwrap();
        assert_eq!(store.import_legacy(&legacy).unwrap(), (1, 1));
        assert_eq!(store.import_legacy(&legacy).unwrap(), (0, 0));
        assert_eq!(
            store.history(0, "").unwrap()[0].insertion_status,
            "legacy_import"
        );
        assert_eq!(
            store.dictionary().unwrap(),
            vec![("super flow".into(), "Superflow".into())]
        );
        assert_eq!(before, fs::read(&legacy).unwrap());
        drop(store);
        fs::remove_dir_all(base).unwrap();
    }
    #[cfg(unix)]
    #[test]
    fn rejects_second_instance() {
        let p = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let first = Store::open(&p).unwrap();
        assert!(Store::open(&p).is_err());
        drop(first);
        drop(Store::open(&p).unwrap());
        fs::remove_dir_all(p).unwrap();
    }
}

#[cfg(test)]
mod practice_history_tests {
    use super::*;
    #[test]
    fn practice_is_not_a_saved_dictation() {
        let p = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let s = Store::open(&p).unwrap();
        s.begin("practice").unwrap();
        s.raw("practice", "sample", 16000).unwrap();
        s.final_text("practice", "Sample.").unwrap();
        s.finish("practice", "practice").unwrap();
        assert!(s.history(0, "").unwrap().is_empty());
        assert!(s.history(0, "sample").unwrap().is_empty());
        assert_eq!(s.stats().unwrap().0, 0);
        drop(s);
        fs::remove_dir_all(p).unwrap();
    }
}

#[cfg(test)]
mod insertion_contract_tests {
    use super::*;
    fn inserting(s: &Store, id: &str) {
        s.begin(id).unwrap();
        s.raw(id, "hello world", 16000).unwrap();
        s.final_text(id, "Hello world.").unwrap();
    }
    #[test]
    fn posting_finish_and_final_text_are_each_write_once() {
        let p = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let s = Store::open(&p).unwrap();
        inserting(&s, "x");
        // Final text cannot be rewritten once committed.
        assert!(s.final_text("x", "Other.").is_err());
        assert_eq!(s.get_entry("x").unwrap().final_text, "Hello world.");
        // Exactly one posting transition; finish closes the session once.
        s.posting("x").unwrap();
        assert!(s.posting("x").is_err());
        s.finish("x", "confirmed").unwrap();
        assert!(s.posting("x").is_err());
        assert!(s.finish("x", "confirmed").is_err());
        assert!(s.final_text("x", "Again.").is_err());
        assert_eq!(s.get_entry("x").unwrap().insertion_status, "confirmed");
        drop(s);
        fs::remove_dir_all(p).unwrap();
    }
    #[test]
    fn concurrent_posting_attempts_win_exactly_once() {
        let p = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let s = std::sync::Arc::new(Store::open(&p).unwrap());
        inserting(&s, "race");
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(8));
        let handles: Vec<_> = (0..8)
            .map(|_| {
                let s = s.clone();
                let barrier = barrier.clone();
                std::thread::spawn(move || {
                    barrier.wait();
                    s.posting("race").is_ok()
                })
            })
            .collect();
        let wins = handles
            .into_iter()
            .map(|h| h.join().unwrap())
            .filter(|won| *won)
            .count();
        assert_eq!(wins, 1, "posting must be claimed exactly once");
        drop(s);
        fs::remove_dir_all(p).unwrap();
    }
    #[test]
    fn degraded_failure_stays_recoverable_and_cannot_post() {
        // The session shape the degraded-cleanup gate produces: raw retained,
        // no final text, insertion_status still 'none'. Explicit recovery may
        // re-run cleanup; automatic posting must be impossible.
        let p = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let s = Store::open(&p).unwrap();
        s.begin("d").unwrap();
        s.raw("d", "raw words", 16000).unwrap();
        s.fail(
            "d",
            "Cleanup did not complete; unverified text was not inserted",
        )
        .unwrap();
        assert!(s.recoverable("d").unwrap());
        assert!(s.final_text("d", "late text").is_err());
        assert!(s.posting("d").is_err());
        assert!(s.finish("d", "confirmed").is_err());
        assert!(s.finish_empty("d").is_err());
        let row = s.get_entry("d").unwrap();
        assert_eq!(row.status, "failed");
        assert_eq!(row.raw_text, "raw words");
        assert!(row.final_text.is_empty());
        assert_eq!(row.insertion_status, "none");
        drop(s);
        fs::remove_dir_all(p).unwrap();
    }
}

#[cfg(test)]
mod no_speech_tests {
    use super::*;
    #[test]
    fn empty_result_does_not_insert_or_count() {
        let p = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let s = Store::open(&p).unwrap();
        s.begin("empty").unwrap();
        s.raw("empty", "um", 1600).unwrap();
        s.finish_empty("empty").unwrap();
        assert!(s.posting("empty").is_err());
        assert!(s.finish_empty("empty").is_err());
        assert_eq!(s.stats().unwrap().0, 0);
        assert!(s.history(0, "").unwrap().is_empty());
        drop(s);
        fs::remove_dir_all(p).unwrap();
    }
}

fn word_count(text: &str) -> u64 {
    text.split_whitespace()
        .filter(|w| w.chars().any(char::is_alphanumeric))
        .count() as u64
}
#[cfg(test)]
mod milestone_tests {
    use super::*;
    #[test]
    fn crossing_is_transactional_and_not_repeated() {
        let p = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let s = Store::open(&p).unwrap();
        let finish = |id: &str, text: &str, outcome: &str| {
            s.begin(id).unwrap();
            s.raw(id, text, 16000).unwrap();
            s.final_text(id, text).unwrap();
            s.finish(id, outcome).unwrap()
        };
        assert_eq!(finish("a", &"word ".repeat(999), "saved"), None);
        assert_eq!(finish("practice", "a b c", "practice"), None);
        assert_eq!(finish("b", "one two", "saved"), Some(1000));
        assert!(s.finish("b", "saved").is_err());
        assert_eq!(finish("c", &"word ".repeat(4000), "saved"), Some(5000));
        drop(s);
        let s = Store::open(&p).unwrap();
        assert_eq!(s.setting("word_total_v1").unwrap().as_deref(), Some("5001"));
        drop(s);
        fs::remove_dir_all(p).unwrap();
    }
}

#[cfg(test)]
mod overview_tests {
    use super::*;
    #[test]
    fn counts_only_real_completed_dictations() {
        let p = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let s = Store::open(&p).unwrap();
        let finish = |id: &str, text: &str, samples: u64, outcome: &str| {
            s.begin(id).unwrap();
            s.raw(id, text, samples).unwrap();
            s.final_text(id, text).unwrap();
            s.finish(id, outcome).unwrap();
        };
        finish("a", "one two three", 16_000, "confirmed");
        finish("b", "four five", 8_000, "saved");
        finish("p", "practice words here", 4_000, "practice");
        s.begin("e").unwrap();
        s.raw("e", "um", 1_600).unwrap();
        s.finish_empty("e").unwrap();
        s.begin("f").unwrap();
        s.raw("f", "lost words", 3_200).unwrap();
        s.fail("f", "cleanup rejected").unwrap();
        let o = s.overview(7).unwrap();
        assert_eq!(o.dictations, 2);
        assert_eq!(o.words, 5);
        assert_eq!(o.samples, 24_000);
        assert_eq!(o.recent.len(), 2);
        assert_eq!(o.recent.iter().map(|r| r.1).sum::<u64>(), 5);
        // Newest first, so the dashboard can read "latest" from the head.
        assert!(o.recent[0].0 >= o.recent[1].0);
        drop(s);
        fs::remove_dir_all(p).unwrap();
    }
    #[test]
    fn old_rows_count_in_totals_but_not_the_window() {
        let p = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let s = Store::open(&p).unwrap();
        s.conn()
            .unwrap()
            .execute("INSERT INTO sessions(id,started_at,status,raw_text,final_text,insertion_status) VALUES('old','2020-01-01T00:00:00+00:00','complete','x','Imported words here.','legacy_import')", [])
            .unwrap();
        let o = s.overview(7).unwrap();
        assert_eq!((o.dictations, o.words, o.samples), (1, 3, 0));
        assert!(o.recent.is_empty());
        drop(s);
        fs::remove_dir_all(p).unwrap();
    }
}
