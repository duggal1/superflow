use rusqlite::{Connection,params};
use serde::Serialize;
use std::{path::Path,fs::{self,OpenOptions},io::Write,sync::Mutex};
pub type R<T> = Result<T,String>;
pub fn err(e:impl std::fmt::Display)->String { e.to_string() }
pub fn now()->String {chrono::Utc::now().to_rfc3339()}
pub fn atomic(path:&Path, data:&[u8])->R<()> {
 let tmp=path.with_extension("tmp");
 let mut f=OpenOptions::new().create(true).truncate(true).write(true).open(&tmp).map_err(err)?;
 f.write_all(data).and_then(|_|f.sync_all()).map_err(err)?;
 fs::rename(&tmp,path).map_err(err)?;
 if let Some(parent)=path.parent(){fs::File::open(parent).and_then(|f|f.sync_all()).map_err(err)?}
 Ok(())
}
pub struct Store(Mutex<Connection>);
#[derive(Serialize)]
pub struct Entry {pub id:String,pub started_at:String,pub status:String,pub raw_text:String,pub final_text:String,pub insertion_status:String,pub error:String,pub samples:i64}
impl Store {
 pub fn open(root:&Path)->R<Self>{
  fs::create_dir_all(root).map_err(err)?;
  #[cfg(unix)] {use std::os::unix::fs::PermissionsExt;fs::set_permissions(root,fs::Permissions::from_mode(0o700)).map_err(err)?;}
  let db=Connection::open(root.join("dictation.sqlite3")).map_err(err)?;
  db.busy_timeout(std::time::Duration::from_secs(3)).map_err(err)?;
  db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL; CREATE TABLE IF NOT EXISTS sessions(id TEXT PRIMARY KEY, started_at TEXT NOT NULL, ended_at TEXT, status TEXT NOT NULL, raw_text TEXT NOT NULL DEFAULT '', final_text TEXT NOT NULL DEFAULT '', insertion_status TEXT NOT NULL DEFAULT 'none', error TEXT NOT NULL DEFAULT '', samples INTEGER NOT NULL DEFAULT 0); CREATE INDEX IF NOT EXISTS history_time ON sessions(started_at DESC,id DESC); CREATE INDEX IF NOT EXISTS recovery_status ON sessions(status); CREATE TABLE IF NOT EXISTS settings(key TEXT PRIMARY KEY,value TEXT NOT NULL); CREATE TABLE IF NOT EXISTS dictionary(spoken TEXT PRIMARY KEY, canonical TEXT NOT NULL); UPDATE sessions SET status='interrupted', insertion_status=CASE WHEN insertion_status='posting' THEN 'uncertain' ELSE insertion_status END WHERE status IN ('recording','processing','inserting');").map_err(err)?;
  Ok(Self(Mutex::new(db)))
 }
 fn conn(&self)->R<std::sync::MutexGuard<'_,Connection>>{self.0.lock().map_err(err)}
 pub fn begin(&self,id:&str)->R<()> {self.conn()?.execute("INSERT INTO sessions(id,started_at,status) VALUES(?1,?2,'recording')",params![id,now()]).map_err(err)?;Ok(())}
 pub fn state(&self,id:&str,status:&str)->R<()> {self.conn()?.execute("UPDATE sessions SET status=?2 WHERE id=?1",params![id,status]).map_err(err)?;Ok(())}
 pub fn raw(&self,id:&str,text:&str,samples:u64)->R<()> {self.conn()?.execute("UPDATE sessions SET raw_text=?2,samples=?3,status='processing' WHERE id=?1",params![id,text,samples as i64]).map_err(err)?;Ok(())}
 pub fn final_text(&self,id:&str,text:&str)->R<()> {let n=self.conn()?.execute("UPDATE sessions SET final_text=?2,status='inserting' WHERE id=?1 AND final_text=''",params![id,text]).map_err(err)?;if n!=1{return Err("Final text was already committed".into())}Ok(())}
 pub fn posting(&self,id:&str)->R<()> {let n=self.conn()?.execute("UPDATE sessions SET insertion_status='posting' WHERE id=?1 AND status='inserting' AND insertion_status='none'",[id]).map_err(err)?;if n!=1{return Err("Insertion already attempted".into())}Ok(())}
 pub fn finish(&self,id:&str,outcome:&str)->R<()> {self.conn()?.execute("UPDATE sessions SET status='complete', insertion_status=?2,ended_at=?3 WHERE id=?1",params![id,outcome,now()]).map_err(err)?;Ok(())}
 pub fn fail(&self,id:&str,message:&str)->R<()> {self.conn()?.execute("UPDATE sessions SET status='failed',error=?2,ended_at=?3,insertion_status=CASE WHEN insertion_status='posting' THEN 'uncertain' ELSE insertion_status END WHERE id=?1",params![id,message,now()]).map_err(err)?;Ok(())}
 pub fn history(&self,offset:u32,query:&str)->R<Vec<Entry>> {
  let conn=self.conn()?;let mut s=conn.prepare("SELECT id,started_at,status,raw_text,final_text,insertion_status,error,samples FROM sessions WHERE instr(lower(raw_text||' '||final_text),lower(?1))>0 OR ?1='' ORDER BY started_at DESC,id DESC LIMIT 40 OFFSET ?2").map_err(err)?;
  let rows=s.query_map(params![query,offset],|r|Ok(Entry{id:r.get(0)?,started_at:r.get(1)?,status:r.get(2)?,raw_text:r.get(3)?,final_text:r.get(4)?,insertion_status:r.get(5)?,error:r.get(6)?,samples:r.get(7)?})).map_err(err)?;
  rows.collect::<Result<Vec<_>,_>>().map_err(err)
 }
 pub fn setting(&self,key:&str)->R<Option<String>>{let conn=self.conn()?;use rusqlite::OptionalExtension;conn.query_row("SELECT value FROM settings WHERE key=?1",[key],|r|r.get(0)).optional().map_err(err)}
 pub fn set(&self,key:&str,value:&str)->R<()> {self.conn()?.execute("INSERT INTO settings VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",params![key,value]).map_err(err)?;Ok(())}
 pub fn dictionary(&self)->R<Vec<(String,String)>>{let c=self.conn()?;let mut s=c.prepare("SELECT spoken,canonical FROM dictionary ORDER BY length(spoken) DESC,spoken LIMIT 1000").map_err(err)?;let r=s.query_map([],|r|Ok((r.get(0)?,r.get(1)?))).map_err(err)?;r.collect::<Result<Vec<_>,_>>().map_err(err)}
 pub fn add_word(&self,spoken:&str,canonical:&str)->R<()> {if spoken.trim().is_empty()||canonical.trim().is_empty()||spoken.len()>128||canonical.len()>128{return Err("Enter two terms of 1–128 bytes".into())}self.conn()?.execute("INSERT INTO dictionary VALUES(?1,?2) ON CONFLICT(spoken) DO UPDATE SET canonical=excluded.canonical",params![spoken.trim(),canonical.trim()]).map_err(err)?;Ok(())}
 pub fn get_entry(&self,id:&str)->R<Entry>{
  self.conn()?.query_row("SELECT id,started_at,status,raw_text,final_text,insertion_status,error,samples FROM sessions WHERE id=?1",[id],|r|Ok(Entry{id:r.get(0)?,started_at:r.get(1)?,status:r.get(2)?,raw_text:r.get(3)?,final_text:r.get(4)?,insertion_status:r.get(5)?,error:r.get(6)?,samples:r.get(7)?})).map_err(err)
 }
 pub fn remove_word(&self,spoken:&str)->R<()> {self.conn()?.execute("DELETE FROM dictionary WHERE spoken=?1",[spoken]).map_err(err)?;Ok(())}
 pub fn recoverable(&self,id:&str)->R<bool>{self.conn()?.query_row("SELECT count(*) FROM sessions WHERE id=?1 AND status IN ('interrupted','failed') AND final_text='' AND insertion_status='none'",[id],|r|r.get::<_,i64>(0)).map(|n|n==1).map_err(err)}
 pub fn stats(&self)->R<(i64,i64)>{self.conn()?.query_row("SELECT count(*),coalesce(sum(samples),0) FROM sessions WHERE status='complete' AND insertion_status!='practice'",[],|r|Ok((r.get(0)?,r.get(1)?))).map_err(err)}
}
#[cfg(test)]mod tests{use super::*;#[test]fn uncertain_delivery_never_reposts(){let p=std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());let s=Store::open(&p).unwrap();s.begin("x").unwrap();s.raw("x","hello",16000).unwrap();s.final_text("x","Hello.").unwrap();s.posting("x").unwrap();assert!(s.posting("x").is_err());drop(s);let s=Store::open(&p).unwrap();let rows=s.history(0,"").unwrap();assert_eq!(rows[0].insertion_status,"uncertain");assert!(s.posting("x").is_err());drop(s);fs::remove_dir_all(p).unwrap();}}
