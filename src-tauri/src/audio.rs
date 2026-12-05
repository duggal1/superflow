//! One deterministic, non-gating speech front end for capture and raw replay.
//! Activity is an estimate for gain and diagnostics, never an admission test.
//! A detector miss must not delete a syllable. No denoiser is assumed to improve WER.
const FRAME_HZ:f64=100.;
const HISTORY:usize=200;
const MIN_FLOOR:f32=0.00001;
const TARGET_RMS:f32=0.10;
const MAX_GAIN:f32=31.62;
const MIN_GAIN:f32=0.063;
const NOISE_CEILING:f32=0.008;
const PEAK_CEILING:f32=0.89;

#[derive(Clone,Copy,Debug)]
pub struct Reading{pub active:bool,pub gain:f32,pub rms:f32,pub noise_rms:f32,pub clipped:u32}

#[derive(Clone,Copy)]
struct Biquad{b:[f32;3],a:[f32;2],z:[f32;2]}
impl Biquad{
 fn new(rate:f64,hz:f64,q:f64,high:bool)->Self{
  let w=2.*std::f64::consts::PI*hz/rate;let c=w.cos();let alpha=w.sin()/(2.*q);let a0=1.+alpha;
  let b=if high{[(1.+c)/2.,-(1.+c),(1.+c)/2.]}else{[(1.-c)/2.,1.-c,(1.-c)/2.]};
  Self{b:b.map(|v|(v/a0)as f32),a:[(-2.*c/a0)as f32,((1.-alpha)/a0)as f32],z:[0.;2]}
 }
 fn tick(&mut self,x:f32)->f32{let y=self.b[0]*x+self.z[0];self.z[0]=self.b[1]*x-self.a[0]*y+self.z[1];self.z[1]=self.b[2]*x-self.a[1]*y;y}
}
#[derive(Clone,Copy)]
struct Noise{history:[f32;HISTORY],len:usize,next:usize,floor:f32}
impl Default for Noise{fn default()->Self{Self{history:[0.;HISTORY],len:0,next:0,floor:0.0001}}}
impl Noise{
 fn observe(&mut self,x:f32,update:bool,stationary:bool){
  self.history[self.next]=x.max(MIN_FLOOR);self.next=(self.next+1)%HISTORY;self.len=(self.len+1).min(HISTORY);
  if self.len<20||self.next%10!=0{return}
  let mut sorted=self.history;
  let pos=self.len/10;
  let (_,q,_)=sorted[..self.len].select_nth_unstable_by(pos,|a,b|a.total_cmp(b));
  // Lower quantile includes all frames. The old speech-only freeze could
  // classify a new fan as speech forever and never learn its noise floor.
  let estimate=(*q).max(MIN_FLOOR);
  let alpha=if estimate<self.floor{0.35}else if stationary{0.38}else if update{0.12}else{0.012};
  self.floor=(self.floor+alpha*(estimate-self.floor)).clamp(MIN_FLOOR,0.5);
 }
}
pub struct Conditioner{
 rate:f64,hp:Biquad,low:f32,band_alpha:f32,frame_len:usize,n:usize,
 energy:f32,high_energy:f32,previous:f32,previous_balance:f32,stationary:usize,
 wide:Noise,high:Noise,onset:usize,hang:usize,gain:f32,target:f32,
 attack:f32,release:f32,fast_release:f32,neutral_release:f32,coefficient:f32,
}
impl Default for Conditioner{fn default()->Self{Self::at_rate(48000.)}}
impl Conditioner{
 fn at_rate(rate:f64)->Self{
  let tau=|seconds:f64|(1.-(-1./(rate*seconds)).exp())as f32;
  Self{rate,hp:Biquad::new(rate,70.,std::f64::consts::FRAC_1_SQRT_2,true),low:0.,band_alpha:(1.-(-2.*std::f64::consts::PI*1100./rate).exp())as f32,frame_len:(rate/FRAME_HZ).round()as usize,n:0,energy:0.,high_energy:0.,previous:0.,previous_balance:0.,stationary:0,wide:Noise::default(),high:Noise::default(),onset:0,hang:0,gain:1.,target:1.,attack:tau(0.009),release:tau(0.18),fast_release:tau(0.045),neutral_release:tau(2.0),coefficient:tau(0.18)}
 }
 fn finish_frame(&mut self){
  let rms=(self.energy/self.n as f32).sqrt();let high=(self.high_energy/self.n as f32).sqrt();
  let balance=high/rms.max(MIN_FLOOR);
  let stable=self.previous>MIN_FLOOR&&(rms-self.previous).abs()<=self.previous*0.10&&(balance-self.previous_balance).abs()<0.08;
  self.stationary=if stable{self.stationary.saturating_add(1)}else{0};
  let stationary=self.stationary>=35;
  let margin=if self.hang>0{1.28}else{1.65};
  // A high-frequency excess can be unvoiced/whispered speech even without pitch.
  // It is deliberately not required to also pass a normal-voice threshold.
  let candidate=(rms>self.wide.floor*margin||high>self.high.floor*(margin+0.18))&&rms>0.000035&&!stationary;
  if candidate{self.onset=(self.onset+1).min(3);if self.onset>=2{self.hang=40;}}
  else{self.onset=0;self.hang=self.hang.saturating_sub(1);}
  self.wide.observe(rms,self.hang==0,stationary);self.high.observe(high,self.hang==0,stationary);
  // A noisy room can prevent amplification, but must never attenuate a quiet
  // voice solely because the noise estimate is high. Attenuation is for loud input.
  let noise_cap=(NOISE_CEILING/self.wide.floor.max(MIN_FLOOR)).clamp(1.,MAX_GAIN);
  let desired=if rms>TARGET_RMS{(TARGET_RMS/rms).clamp(MIN_GAIN,1.)}
   else if candidate||self.hang>0&&!stationary{(TARGET_RMS/rms.max(MIN_FLOOR)).clamp(1.,MAX_GAIN).min(noise_cap)}
   else{1.};
  self.coefficient=if desired<self.gain&&(rms>TARGET_RMS||self.gain>noise_cap){self.attack}
   else if candidate&&desired>self.gain&&rms<0.012{self.fast_release}
   else if !candidate&&self.hang==0{self.neutral_release}else{self.release};
  self.target=desired;self.previous=rms;self.previous_balance=balance;self.n=0;self.energy=0.;self.high_energy=0.;
 }
 pub fn process(&mut self,block:&mut[f32],rate:f64)->Reading{
  if block.is_empty()||!rate.is_finite()||!(16000. ..=192000.).contains(&rate){return Reading{active:false,gain:self.gain,rms:0.,noise_rms:self.wide.floor,clipped:0}}
  if (self.rate-rate).abs()>0.1{*self=Self::at_rate(rate);}
  let mut power=0.;let mut clipped=0u32;let mut active=self.hang>0;
  for x in block.iter_mut(){
   let raw=if x.is_finite(){x.clamp(-1.,1.)}else{0.};if raw.abs()>=0.999{clipped=clipped.saturating_add(1);}
   let v=self.hp.tick(raw);self.low+=self.band_alpha*(v-self.low);let hi=v-self.low;
   power+=v*v;self.energy+=v*v;self.high_energy+=hi*hi;self.n+=1;
   // Causal, per-sample peak protection: an abrupt shout cannot clip while
   // the next 10 ms activity frame is still being accumulated.
   self.gain+=(self.target-self.gain)*self.coefficient;
   self.gain=self.gain.min(PEAK_CEILING/v.abs().max(0.000001));
   *x=(v*self.gain).clamp(-PEAK_CEILING,PEAK_CEILING);
   if self.n==self.frame_len{self.finish_frame();active|=self.hang>0;}
  }
  Reading{active,gain:self.gain,rms:(power/block.len()as f32).sqrt(),noise_rms:self.wide.floor,clipped}
 }
}
// Continuous antialias filtering before one 16 kHz conversion. Keep phase
// across packet boundaries. Exactly the same operation is used on replay.
pub struct Resampler{rate:f64,phase:f64,sum:f32,count:u32,low1:Biquad,low2:Biquad}
impl Resampler{
 pub fn new(rate:f64)->Self{Self{rate,phase:0.,sum:0.,count:0,low1:Biquad::new(rate,6800.,0.5411961,false),low2:Biquad::new(rate,6800.,1.306563,false)}}
 pub fn append(&mut self,source:&[f32],out:&mut Vec<f32>){
  for &x in source{
   let x=if x.is_finite(){x}else{0.};
   if self.rate==16000.{out.push(x);continue}
   let v=self.low2.tick(self.low1.tick(x));self.sum+=v;self.count+=1;self.phase+=16000.;
   if self.phase>=self.rate{self.phase-=self.rate;out.push(self.sum/self.count as f32);self.sum=0.;self.count=0;}
  }
 }
}
pub struct Pipeline{rate:f64,conditioner:Conditioner,resampler:Resampler}
impl Default for Pipeline{fn default()->Self{Self::new(48000.)}}
impl Pipeline{
 pub fn new(rate:f64)->Self{Self{rate,conditioner:Conditioner::at_rate(rate),resampler:Resampler::new(rate)}}
 pub fn process(&mut self,source:&mut[f32],rate:f64,out:&mut Vec<f32>)->Reading{
  if (self.rate-rate).abs()>0.1{*self=Self::new(rate);}
  let result=self.conditioner.process(source,rate);self.resampler.append(source,out);result
 }
}
#[cfg(test)]
mod tests{
 use super::*;
 fn signal(amp:f32,n:usize)->Vec<f32>{(0..n).map(|i|amp*(i as f32*0.23).sin()*(0.75+0.25*(i as f32*0.0017).sin())).collect()}
 #[test]fn quiet_and_subthreshold_are_never_gated(){let mut c=Conditioner::default();let mut data=signal(0.000025,480);c.process(&mut data,48000.);assert!(data.iter().any(|x|x.abs()>0.000001));let mut data=signal(0.004,48000);let r=c.process(&mut data,48000.);assert!(r.gain>2.);assert_eq!(data.len(),48000);}
 #[test]fn silence_stays_silent(){let mut c=Conditioner::default();let mut data=vec![0.;48000];let r=c.process(&mut data,48000.);assert!(!r.active);assert!(data.iter().all(|x|*x==0.));}
 #[test]fn abrupt_loud_input_is_finite_and_bounded(){let mut c=Conditioner::default();c.process(&mut signal(0.001,48000),48000.);let mut data=signal(1.,480);data[0]=f32::NAN;data[1]=1.;let r=c.process(&mut data,48000.);assert!(r.clipped>0);assert!(data.iter().all(|x|x.is_finite()&&x.abs()<=PEAK_CEILING));}
 #[test]fn packet_boundaries_do_not_change_pcm(){let input=signal(0.004,48000);let mut a=input.clone();let mut b=input;let(mut p,mut q)=(Pipeline::default(),Pipeline::default());let(mut x,mut y)=(vec![],vec![]);p.process(&mut a,48000.,&mut x);for part in b.chunks_mut(137){q.process(part,48000.,&mut y);}assert_eq!(a,b);assert_eq!(x,y);assert_eq!(x.len(),16000);}
 #[test]fn common_source_rates_keep_exact_sample_count(){for rate in [16000,44100,48000,96000,192000]{let mut p=Pipeline::new(rate as f64);let mut out=vec![];for part in vec![0.;rate].chunks_mut(113){p.process(part,rate as f64,&mut out);}assert_eq!(out.len(),16000);}}
 #[test]fn stationary_background_updates_floor_instead_of_permanent_activity(){let mut c=Conditioner::default();let mut r=Reading{active:false,gain:1.,rms:0.,noise_rms:0.,clipped:0};for _ in 0..400{let mut data=(0..480).map(|i|0.02*(2.*std::f32::consts::PI*1000.*i as f32/48000.).sin()).collect::<Vec<_>>();r=c.process(&mut data,48000.);}assert!(r.noise_rms>0.004);assert!(!r.active);}
 #[test]fn loud_room_noise_cap_does_not_force_quiet_input_below_unity(){let mut c=Conditioner::default();c.wide.floor=0.03;c.high.floor=0.01;c.gain=1.;c.target=1.;let mut data=signal(0.005,480);let r=c.process(&mut data,48000.);assert!(r.gain>=0.99);}
 #[test]fn anti_alias_filter_attenuates_out_of_band_tone(){let mut r=Resampler::new(48000.);let mut out=vec![];let data=(0..48000).map(|i|(2.*std::f32::consts::PI*14000.*i as f32/48000.).sin()).collect::<Vec<_>>();r.append(&data,&mut out);let power=out[100..].iter().map(|v|v*v).sum::<f32>()/(out.len()-100)as f32;assert!(power<0.01);}
}
