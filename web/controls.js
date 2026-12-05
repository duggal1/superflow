// Custom presentation, native keyboard/pointer semantics. No dependencies.
export function scrubber({label,value,onInput,onCommit,disabled=false}){
 const root=document.createElement('label');root.className='pixel-scrubber';
 const title=document.createElement('span');title.className='scrub-label';title.textContent=label;
 const control=document.createElement('span');control.className='pixel-scrub-control';
 const output=document.createElement('output');
 const track=document.createElement('span');track.className='pixel-track';
 const pixels=document.createElement('span');pixels.className='pixel-track-fill';pixels.setAttribute('aria-hidden','true');
 const input=document.createElement('input');input.type='range';input.min='0';input.max='100';input.step='1';input.disabled=disabled;input.setAttribute('aria-label',label);
 const thumb=document.createElement('span');thumb.className='pixel-thumb';thumb.setAttribute('aria-hidden','true');
 const paint=v=>{input.value=String(v);root.style.setProperty('--amount',String(Number(input.value)/100));output.value=input.value+'%';input.setAttribute('aria-valuetext',output.value)};
 input.addEventListener('input',()=>{paint(input.value);onInput(Number(input.value))});
 input.addEventListener('change',()=>onCommit(Number(input.value),paint));
 track.append(pixels,thumb,input);control.append(track,output);root.append(title,control);paint(value);
 return {root,paint,input};
}
export function picker({label,value,options,onChange,disabled=false}){
 const root=document.createElement('div');root.className='custom-picker';
 const trigger=document.createElement('button');trigger.type='button';trigger.disabled=disabled;trigger.className='picker-trigger';trigger.setAttribute('aria-haspopup','listbox');trigger.setAttribute('aria-expanded','false');trigger.setAttribute('aria-label',label);
 const text=document.createElement('span'),chevron=document.createElement('span');chevron.className='picker-chevron';chevron.setAttribute('aria-hidden','true');trigger.append(text,chevron);root.append(trigger);
 let current=value,menu=null,controller=null,observer=null;
 const sync=()=>{text.textContent=options.find(o=>o.id===current)?.label||'';trigger.setAttribute('aria-label',label+': '+text.textContent)};sync();
 const close=(restore=false)=>{observer?.disconnect();observer=null;controller?.abort();controller=null;menu?.remove();menu=null;trigger.setAttribute('aria-expanded','false');if(restore&&trigger.isConnected)trigger.focus()};
 const open=()=>{
  if(menu||trigger.disabled||!trigger.isConnected||!options.length)return;
  controller=new AbortController();const {signal}=controller;
  menu=document.createElement('div');menu.className='picker-menu';menu.setAttribute('role','listbox');menu.setAttribute('aria-label',label);
  const choices=options.map(o=>{const b=document.createElement('button');b.type='button';b.setAttribute('role','option');b.setAttribute('aria-selected',String(o.id===current));b.tabIndex=-1;b.textContent=o.label;
   b.addEventListener('click',()=>{current=o.id;sync();close(true);onChange(current)});menu.append(b);return b});
  document.body.append(menu);trigger.setAttribute('aria-expanded','true');
  const rect=trigger.getBoundingClientRect();
  menu.style.width=Math.min(innerWidth-16,Math.max(132,rect.width))+'px';const height=menu.offsetHeight;menu.style.left=Math.max(8,Math.min(rect.left,innerWidth-menu.offsetWidth-8))+'px';menu.style.top=(rect.bottom+height+8<=innerHeight?rect.bottom+6:Math.max(8,rect.top-height-6))+'px';
  const selected=Math.max(0,options.findIndex(o=>o.id===current));choices[selected].focus({preventScroll:true});
  observer=new MutationObserver(()=>{if(!trigger.isConnected||trigger.disabled)close()});observer.observe(document.body,{childList:true,subtree:true});observer.observe(trigger,{attributes:true,attributeFilter:['disabled']});
  document.addEventListener('pointerdown',e=>{if(!root.contains(e.target)&&!menu?.contains(e.target))close()},{signal});
  document.addEventListener('focusin',e=>{if(!root.contains(e.target)&&!menu?.contains(e.target))close()},{signal});
  document.addEventListener('scroll',e=>{if(!menu?.contains(e.target))close()},{capture:true,signal});window.addEventListener('resize',()=>close(),{signal});
  menu.addEventListener('keydown',e=>{let i=choices.indexOf(document.activeElement);if(e.key==='Escape'){e.preventDefault();close(true);return}if(e.key==='Tab'){close(true);return}if(e.key==='ArrowDown')i=(i+1)%choices.length;else if(e.key==='ArrowUp')i=(i+choices.length-1)%choices.length;else if(e.key==='Home')i=0;else if(e.key==='End')i=choices.length-1;else return;e.preventDefault();choices[i].focus()});
 };
 trigger.addEventListener('click',()=>menu?close(true):open());
 trigger.addEventListener('keydown',e=>{if(e.key==='ArrowDown'||e.key==='ArrowUp'){e.preventDefault();open()}else if(e.key==='Escape')close(true)});
 return root;
}
