use cpal::traits::{DeviceTrait,HostTrait,StreamTrait};
use crossbeam_queue::ArrayQueue;
use std::{sync::{Arc,atomic::{AtomicBool,Ordering}},path::Path,time::{Duration,Instant},thread};
use crate::{audio::Pipeline,audio_spool::Spool,storage::{R,err}};
const RING_SECONDS:usize=8;
const BLOCK:usize=1024;
const FIRST_PUBLICATION_SAMPLES:u64=1280;
const CHECKPOINT_INTERVAL:Duration=Duration::from_millis(150);
const MAX_RECORDING:Duration=Duration::from_secs(30*60);
pub fn capture(dir:&Path,stop:Arc<AtomicBool>,started:impl FnOnce(),mut level:impl FnMut(f32,u64),publication:&crate::audio_publication::Writer,external:bool)->R<u64>{
 let device=cpal::default_host().default_input_device().ok_or("No microphone connected")?;
 let cfg=device.default_input_config().map_err(err)?;
 let rate=cfg.sample_rate().0;
 if !(16000..=192000).contains(&rate){return Err("Unsupported microphone sample rate".into())}
 let channels=cfg.channels() as usize;if channels==0||channels>64{return Err("Unsupported microphone channel count".into())}
 let ring=Arc::new(ArrayQueue::new(rate as usize*RING_SECONDS));
 let overrun=Arc::new(AtomicBool::new(false));
 let source_error=Arc::new(AtomicBool::new(false));
 let queue=ring.clone();let lost=overrun.clone();let bad=source_error.clone();
 let config=cfg.config();
 fn push<T:Copy>(data:&[T],channels:usize,queue:&ArrayQueue<f32>,lost:&AtomicBool,convert:impl Fn(T)->f32){
  for frame in data.chunks_exact(channels){let x=frame.iter().copied().map(&convert).sum::<f32>()/channels as f32;if queue.push(x).is_err(){lost.store(true,Ordering::Relaxed);}}
 }
 let stream=match cfg.sample_format(){
  cpal::SampleFormat::F32=>device.build_input_stream(&config,move |data:&[f32],_|push(data,channels,&queue,&lost,|x|x),move |_|bad.store(true,Ordering::Release),None),
  cpal::SampleFormat::I16=>device.build_input_stream(&config,move |data:&[i16],_|push(data,channels,&queue,&lost,|x|x as f32/32768.),move |_|bad.store(true,Ordering::Release),None),
  cpal::SampleFormat::U16=>device.build_input_stream(&config,move |data:&[u16],_|push(data,channels,&queue,&lost,|x|(x as f32-32768.)/32768.),move |_|bad.store(true,Ordering::Release),None),
  _=>return Err("Unsupported microphone sample format".into())
 }.map_err(err)?;
 let mut spool=Spool::create(dir)?;let mut pipeline=Pipeline::new(rate as f64);
 let mut block=Vec::with_capacity(BLOCK);let mut conditioned=Vec::with_capacity(BLOCK);let mut position=0u64;
 stream.play().map_err(err)?;let mut started=Some(started);let mut published=0u64;
 let mut stream=Some(stream);let mut last=Instant::now();let began=last;let mut expired=false;let mut revoked=false;let mut permission_check=Instant::now();
 loop{
  if began.elapsed()>=MAX_RECORDING{expired=true;}
  if permission_check.elapsed()>=Duration::from_secs(1){permission_check=Instant::now();revoked=crate::state(0)!="granted"||(external&&(crate::state(1)!="granted"||crate::state(2)!="granted"));}
  if revoked||expired||stop.load(Ordering::Acquire)||overrun.load(Ordering::Acquire)||source_error.load(Ordering::Acquire){drop(stream.take())}
  block.clear();while block.len()<BLOCK{match ring.pop(){Some(x)=>block.push(x),None=>break}}
  if !block.is_empty(){spool.append_source(&block,rate as f64,position as f64/rate as f64)?;if let Some(started)=started.take(){started()}position+=block.len() as u64;conditioned.clear();let reading=pipeline.process(&mut block,rate as f64,&mut conditioned);spool.append_conditioned(&conditioned)?;level(reading.rms,spool.samples);}
  if spool.samples>published&&((published==0&&spool.samples>=FIRST_PUBLICATION_SAMPLES)||last.elapsed()>=CHECKPOINT_INTERVAL){published=spool.sync(dir)?;publication.publish(published);last=Instant::now()}
  if stream.is_none()&&ring.is_empty(){break}
  if block.is_empty(){thread::sleep(Duration::from_millis(4))}
 }
 publication.publish(spool.sync(dir)?);
 if revoked{return Err("Recording permission changed; audio retained".into())}
 if expired{return Err("Recording reached the 30-minute limit; audio retained".into())}
 if overrun.load(Ordering::Acquire){return Err("Audio buffer overflow; captured prefix retained".into())}
 if source_error.load(Ordering::Acquire){return Err("Microphone disconnected; captured prefix retained".into())}
 Ok(spool.samples)
}
