use std::{sync::{Arc,Mutex,mpsc::{self,SyncSender},atomic::{AtomicBool,Ordering}},path::PathBuf,thread};
use serde::Serialize;
use tauri::{AppHandle,Emitter};
use crate::{storage::{Store,R,Entry,err},capture,inference::Engine,normalization,models};
#[derive(Clone,Serialize)]
pub struct Snapshot{pub phase:String,pub engine:String,pub error:String,pub id:Option<String>,pub partial:String,pub final_text:String,pub level:f32,pub speech:bool,pub insertion:String,pub bytes:u64,pub total:u64,pub model:String}
impl Default for Snapshot{fn default()->Self{Self{phase:"idle".into(),engine:"missing".into(),error:String::new(),id:None,partial:String::new(),final_text:String::new(),level:0.,speech:false,insertion:String::new(),bytes:0,total:0,model:String::new()}}}
struct Active{stop:Arc<AtomicBool>}
struct Inner{snapshot:Snapshot,active:Option<Active>}
enum Job{Prepare{install:bool},Record{id:String,dir:PathBuf,done:Arc<AtomicBool>,capture_result:mpsc::Receiver<R<u64>>,practice:bool,target:i32}}
pub struct Runtime{inner:Mutex<Inner>,pub store:Store,root:PathBuf,tx:SyncSender<Job>,app:AppHandle}
impl Runtime{
 pub fn new(root:PathBuf,app:AppHandle)->R<Arc<Self>>{
  let store=Store::open(&root)?;let(tx,rx)=mpsc::sync_channel(2);let this=Arc::new(Self{inner:Mutex::new(Inner{snapshot:Snapshot::default(),active:None}),store,root,tx,app});
  let worker=this.clone();thread::Builder::new().name("superflow-inference".into()).spawn(move||worker.work(rx)).map_err(err)?;
  this.prepare(false)?;Ok(this)
 }
 pub fn report_error(&self,message:String){self.update(|i|i.snapshot.error=message)}
 pub fn snapshot(&self)->R<Snapshot>{Ok(self.inner.lock().map_err(err)?.snapshot.clone())}
 fn update(&self,f:impl FnOnce(&mut Inner)){if let Ok(mut i)=self.inner.lock(){f(&mut i);let v=i.snapshot.clone();drop(i);let phase=match v.phase.as_str(){"starting"|"recording"=>1,"processing"|"normalizing"|"inserting"=>2,_=>0};crate::native::notch(&self.app,phase,v.level);let _=self.app.emit("runtime",v);}}
 pub fn prepare(&self,install:bool)->R<()> {
  let mut i=self.inner.lock().map_err(err)?;
  if i.snapshot.engine=="ready"||i.snapshot.engine=="preparing"{return Ok(())}
  if i.active.is_some(){return Err("Stop the current recording first".into())}
  i.snapshot.engine="preparing".into();i.snapshot.error.clear();
  if self.tx.try_send(Job::Prepare{install}).is_err(){i.snapshot.engine="failed".into();return Err("Inference worker unavailable".into())}Ok(())
 }
 pub fn start(self:&Arc<Self>,practice:bool,target:i32)->R<()> {
  let mut i=self.inner.lock().map_err(err)?;
  if i.active.is_some(){return Err("A dictation is already active".into())}
  if !["ready","preparing"].contains(&i.snapshot.engine.as_str()){return Err("Install the local models first".into())}
  if crate::state(0)!="granted"{return Err("Grant microphone access first".into())}
  let id=uuid::Uuid::new_v4().to_string();let dir=self.root.join("sessions").join(&id);std::fs::create_dir_all(&dir).map_err(err)?;
  self.store.begin(&id)?;
  let stop=Arc::new(AtomicBool::new(false));let done=Arc::new(AtomicBool::new(false));let (result_tx,result_rx)=mpsc::sync_channel(1);
  i.active=Some(Active{stop:stop.clone()});i.snapshot.id=Some(id.clone());i.snapshot.phase="starting".into();i.snapshot.partial.clear();i.snapshot.final_text.clear();i.snapshot.error.clear();i.snapshot.insertion.clear();i.snapshot.level=0.;
  let worker=self.clone();let d=dir.clone();let finish=done.clone();
  let handle=thread::Builder::new().name("superflow-capture".into()).spawn(move||{
   let result=capture::capture(&d,stop,||worker.update(|i|{if i.snapshot.phase=="starting"{i.snapshot.phase="recording".into()}}),|level,_|worker.update(|i|i.snapshot.level=level));
   let _=result_tx.send(result);finish.store(true,Ordering::Release);
  });
  if let Err(e)=handle{i.active=None;i.snapshot.phase="failed".into();self.store.fail(&id,&e.to_string())?;return Err(e.to_string())}
  if self.tx.try_send(Job::Record{id:id.clone(),dir,done,capture_result:result_rx,practice,target}).is_err(){if let Some(a)=i.active.take(){a.stop.store(true,Ordering::Release)}i.snapshot.phase="failed".into();self.store.fail(&id,"Inference worker unavailable")?;return Err("Inference worker unavailable".into())}
  Ok(())
 }
 pub fn stop(&self)->R<()> {let mut i=self.inner.lock().map_err(err)?;let a=i.active.as_ref().ok_or("No active recording")?;a.stop.store(true,Ordering::Release);i.snapshot.phase="processing".into();i.snapshot.level=0.;drop(i);self.update(|_|{});Ok(())}
 fn work(&self,rx:mpsc::Receiver<Job>){
  let mut engine:Option<Engine>=None;let root=self.root.join("models");
  while let Ok(job)=rx.recv(){match job{
   Job::Prepare{install}=>{
    let result=(||{if install{models::install(&root,|bytes,total,label|self.update(|i|{i.snapshot.bytes=bytes;i.snapshot.total=total;i.snapshot.model=label.into()}))?}else if !models::installed(&root){return Ok(None)}
      Engine::load(&root).map(Some)})();
    match result{Ok(e)=>{engine=e;self.update(|i|{i.snapshot.engine=if engine.is_some(){"ready"}else{"missing"}.into();i.snapshot.error.clear()})},Err(e)=>self.update(|i|{i.snapshot.engine="failed".into();i.snapshot.error=e})}
   },
   Job::Record{id,dir,done,capture_result,practice,target}=>{
    let result=(||->R<String>{
      let e=engine.as_ref().ok_or("Models did not initialize")?;
      let recognition=e.recognize(&dir,&done,|partial,speech|self.update(|i|{i.snapshot.partial=partial;i.snapshot.speech=speech}));
      if recognition.is_err(){self.update(|i|if let Some(a)=i.active.as_ref(){a.stop.store(true,Ordering::Release)})}
      let capture_status=capture_result.recv().map_err(err)?;
      let (raw,samples)=recognition?;
      capture_status?;
      self.store.raw(&id,&raw,samples)?;
      self.update(|i|{i.snapshot.phase="normalizing".into();i.snapshot.partial=raw.clone()});
      let basic=normalization::basic(&raw,&self.store.dictionary()?)?;
      let clean=e.cleanup(&basic)?;let final_text=normalization::inspect(&basic,&clean)?;
      self.store.final_text(&id,&final_text)?;
      self.update(|i|{i.snapshot.phase="inserting".into();i.snapshot.final_text=final_text.clone()});
      if practice{self.store.finish(&id,"practice")?;self.update(|i|i.snapshot.insertion="practice".into());self.store.set("practice_passed","true")?;}else{
       self.store.posting(&id)?;let outcome=crate::native::insert(&self.app,target,&final_text)?;
       self.store.finish(&id,&outcome)?;self.update(|i|i.snapshot.insertion=outcome);
      }Ok(final_text)
    })();
    if let Err(ref msg)=result{self.update(|i|{if let Some(a)=i.active.as_ref(){a.stop.store(true,Ordering::Release)}});if let Err(e)=self.store.fail(&id,msg){eprintln!("Could not persist failed session {id}: {e}")}}
    self.update(|i|{i.active=None;i.snapshot.level=0.;i.snapshot.speech=false;match result{Ok(t)=>{i.snapshot.phase="complete".into();i.snapshot.final_text=t},Err(e)=>{i.snapshot.phase="failed".into();i.snapshot.error=e}}});
   }
  }}
 }
 pub fn play_audio(&self,id:&str,app:&AppHandle)->R<()>{
  let id=uuid::Uuid::parse_str(id).map_err(err)?.to_string();let dir=self.root.join("sessions").join(id);
  let samples=crate::audio_spool::checkpoint(&dir)?;let path=dir.join("playback.wav");
  crate::native::make_wave(&dir,samples,&path)?;crate::native::play(app,&path)
 }
 pub fn recover(self:&Arc<Self>,id:&str)->R<()>{
  let id=uuid::Uuid::parse_str(id).map_err(err)?.to_string();let mut i=self.inner.lock().map_err(err)?;
  if i.active.is_some()||i.snapshot.engine!="ready"{return Err("Wait for the engine and current recording".into())}
  if !self.store.recoverable(&id)?{return Err("This session cannot be recovered automatically".into())}
  let dir=self.root.join("sessions").join(&id);let samples=crate::audio_spool::checkpoint(&dir)?;
  if samples==0{return Err("No durable audio in this session".into())}
  self.store.state(&id,"processing")?;let stop=Arc::new(AtomicBool::new(true));let(tx,rx)=mpsc::sync_channel(1);tx.send(Ok(samples)).map_err(err)?;
  i.active=Some(Active{stop:stop.clone()});i.snapshot.id=Some(id.clone());i.snapshot.phase="processing".into();i.snapshot.error.clear();i.snapshot.partial.clear();i.snapshot.final_text.clear();i.snapshot.insertion.clear();
  if self.tx.try_send(Job::Record{id:id.clone(),dir,done:stop,capture_result:rx,practice:true,target:0}).is_err(){i.active=None;self.store.fail(&id,"Inference worker unavailable")?;return Err("Inference worker unavailable".into())}
  Ok(())
 }
 pub fn history(&self,offset:u32,q:&str)->R<Vec<Entry>>{if q.len()>256{return Err("Search is too long".into())}self.store.history(offset,q)}
}
