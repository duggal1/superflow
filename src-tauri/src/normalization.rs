use regex::{Regex,RegexBuilder};
use std::{collections::{HashMap,BTreeMap},sync::OnceLock};
use crate::storage::R;
pub fn basic(raw:&str,dictionary:&[(String,String)])->R<String>{
 let mut text=raw.trim().to_owned();
 // Each deterministic rule owns only one literal, with word boundaries.
 for (from,to) in [("next js sixteen point five","Next.js 16.5"),("g p t six point two","GPT-6.2"),("one hundred twenty fps","120 FPS"),("eight gigabytes of ram","8 GB of RAM"),("onnx runtime","ONNX Runtime"),("s one mini","S1 Mini"),("fifteen dollars","$15"),("december fifth twenty twenty six","December 5, 2026"),("twenty to thirty milliseconds","20–30 milliseconds")]{
  let re=Regex::new(&format!(r"(?i)\b{}\b",regex::escape(from))).map_err(crate::storage::err)?;
  text=re.replace_all(&text,|_:&regex::Captures|to.to_owned()).into_owned();
 }
 for (from,to) in dictionary {let re=Regex::new(&format!(r"(?i)\b{}\b",regex::escape(from))).map_err(crate::storage::err)?;text=re.replace_all(&text,|_:&regex::Captures|to.clone()).into_owned();}
 Ok(apply_catalog(&text)?)
}
fn apply_catalog(text:&str)->R<String>{
 static LEX:OnceLock<Result<(Regex,HashMap<String,String>),String>>=OnceLock::new();
 let (re,map)=LEX.get_or_init(||{
 let pairs:Vec<(String,String)>=serde_json::from_str(include_str!("vocab.json")).map_err(crate::storage::err)?;
 let map:HashMap<String,String>=pairs.into_iter().collect();
 let mut keys=map.keys().collect::<Vec<_>>();keys.sort_by_key(|s|std::cmp::Reverse(s.len()));
 let alternatives=keys.iter().map(|s|regex::escape(s)).collect::<Vec<_>>().join("|");
 let re=RegexBuilder::new(&format!(r"\b(?:{})\b",alternatives)).case_insensitive(true).size_limit(32*1024*1024).build().map_err(crate::storage::err)?;
 Ok((re,map))
 }).as_ref().map_err(Clone::clone)?;
 let protected=Regex::new(r"(?s)\x60{3}.*?\x60{3}|\x60[^\x60\n]*\x60|https?://[^\s]+|(?:~/|/)[^\s]+").map_err(crate::storage::err)?;
 let replace=|s:&str|re.replace_all(s,|c:&regex::Captures|map.get(&c[0].to_lowercase()).cloned().unwrap_or_else(||c[0].to_owned())).into_owned();
 let mut out=String::new();let mut last=0;for m in protected.find_iter(text){out.push_str(&replace(&text[last..m.start()]));out.push_str(m.as_str());last=m.end()}out.push_str(&replace(&text[last..]));Ok(out)
}
pub fn format(text:&str)->String{ text.replace("\r\n","\n").replace('\r',"\n").trim().to_owned() }
pub fn inspect(input:&str,output:&str)->R<String>{
 let output=format(output);
 if output.is_empty(){return Err("S1 returned no text".into())}
 if output.contains("<|im_")||output.contains("<think>"){return Err("S1 returned template markers".into())}
 let literal=Regex::new(r"https?://[^\s]+|\b[A-Za-z_][A-Za-z0-9_]*\.[A-Za-z0-9_.]+\b|\d+(?:\.\d+)*").map_err(crate::storage::err)?;
 let list=Regex::new(r"(?m)^\s*\d{1,3}[.)]\s+").map_err(crate::storage::err)?;
 let count=|s:&str|{let s=list.replace_all(s,"");let mut counts=BTreeMap::new();for m in literal.find_iter(&s){*counts.entry(m.as_str().to_owned()).or_insert(0usize)+=1}counts};
 if count(input)!=count(&output){return Err("Cleanup changed or duplicated protected quantities or identifiers".into())}
 let word_count=input.split_whitespace().count();
 if word_count>12&&output.split_whitespace().count()*2<word_count{return Err("Cleanup unexpectedly truncated the dictation".into())}
 let mut previous="";for line in output.lines().map(str::trim).filter(|l|!l.is_empty()){if line==previous&&line.len()>16{return Err("Cleanup repeated a line".into())}previous=line;}
 Ok(output)
}
#[cfg(test)]mod tests{use super::*;#[test]fn idempotent_lists(){let x="1. Next.js 16.5\n2. 120 FPS";assert_eq!(format(&format(x)),x);assert_eq!(inspect(x,x).unwrap(),x);assert!(inspect(x,"1. Next.js 16.4").is_err());}#[test]fn literals(){let x=basic("Use next js sixteen point five and one hundred twenty fps",&[]).unwrap();assert_eq!(x,"Use Next.js 16.5 and 120 FPS");assert_eq!(basic(&x,&[]).unwrap(),x);}}
