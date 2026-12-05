import assert from 'node:assert/strict';
import { chromium } from 'playwright';
import { createServer } from 'node:http';
import { readFile } from 'node:fs/promises';
import { resolve, extname, sep } from 'node:path';
const root=resolve('web');
const server=createServer(async(req,res)=>{
 const path=resolve(root,'.'+new URL(req.url,'http://localhost').pathname.replace(/^\/$/,'/index.html'));
 if(!path.startsWith(root+sep)){res.writeHead(403).end();return}
 try{const content=await readFile(path);res.setHeader('Content-Type',({'.html':'text/html','.js':'text/javascript','.css':'text/css','.svg':'image/svg+xml','.wav':'audio/wav'})[extname(path)]||'application/octet-stream');res.end(content)}catch{res.writeHead(404).end()}
});
await new Promise(r=>server.listen(0,'127.0.0.1',r));
let browser;
try{
 browser=await chromium.launch({headless:true,args:['--enable-unsafe-swiftshader']});
 const page=await browser.newPage({viewport:{width:1100,height:720},reducedMotion:'reduce'});
 const errors=[];page.on('pageerror',e=>errors.push(e.message));page.on('console',m=>{if(m.type()==='error')errors.push(m.text())});
 await page.goto('http://127.0.0.1:'+server.address().port);
 await page.getByRole('heading',{name:'Speak. It types.'}).waitFor();
 const pixels=await page.locator('#art').evaluate(canvas=>{const gl=canvas.getContext('webgl2');if(!gl||canvas.hidden)return 0;const data=new Uint8Array(4*canvas.width*canvas.height);gl.readPixels(0,0,canvas.width,canvas.height,gl.RGBA,gl.UNSIGNED_BYTE,data);const colors=new Set();for(let i=0;i<data.length;i+=128)colors.add(data[i]+','+data[i+1]+','+data[i+2]);return colors.size});
 assert.ok(pixels>20,'Real artwork shader must render varied colors: '+pixels+'; '+errors.join('\n'));
 await page.getByRole('button',{name:'Get started'}).click();
 await page.getByRole('heading',{name:'Permissions'}).waitFor();
 assert.equal(await page.getByRole('button',{name:'Continue'}).isDisabled(),true);
 assert.match(await page.locator('#status').innerText(),/Native permissions require/);
 await page.getByRole('button',{name:'Back'}).click();
 await page.getByRole('heading',{name:'Speak. It types.'}).waitFor();
 await page.screenshot({path:'onboarding.png'});
 assert.deepEqual(errors,[]);

 // Separate frontend contract test. These IPC doubles are not native evidence;
 // the original test above runs the actual shader and browser without any bridge.
 const integrated=await browser.newPage({viewport:{width:1100,height:720},reducedMotion:'reduce'});
 const uiErrors=[];integrated.on('pageerror',e=>uiErrors.push(e.message));
 await integrated.addInitScript(()=>{
  let snapshot={seq:1,phase:'idle',engine:'missing',error:'',level:0,partial:'',final_text:'',insertion:'',bytes:0,total:0,model:''};
  const handlers=new Map();let ready=false,shortcut=false,practice=false,sound=true;
  const permissions={microphone:'denied',accessibility:'notGranted',inputMonitoring:'inconsistent'};
  const rows=[],dictionary=[];
  const send=(name,payload)=>handlers.get(name)?.({payload});
  const update=(values)=>{snapshot={...snapshot,...values,seq:snapshot.seq+1};send('runtime',snapshot)};
  window.__test={update,send,rows,permissions,shortcut(){shortcut=true;send('shortcut-verified',true)}};
  window.__TAURI__={event:{listen:async(name,handler)=>{handlers.set(name,handler);return ()=>handlers.delete(name)}},core:{invoke:async(name,args={})=>{
   switch(name){
    case 'permission_status':return {...permissions};
    case 'request_permission':return;
    case 'repair_shortcut':return;
    case 'snapshot':return snapshot;
    case 'setup_complete':return ready;
    case 'sound_enabled':return sound;
    case 'set_sound':sound=args.enabled;return;
    case 'shortcut_verified':return shortcut;
    case 'arm_shortcut':shortcut=false;return;
    case 'prepare_models':update({engine:'preparing',bytes:100,total:200,model:'Nemotron'});return;
    case 'begin_dictation':update({phase:'recording',level:.08,partial:'',final_text:'',insertion:''});return;
    case 'end_dictation':update({phase:'processing'});return;
    case 'finish_setup':if(!shortcut||!practice||snapshot.engine!=='ready')throw Error('Setup incomplete');ready=true;return;
    case 'history':return rows.filter(r=>!args.query||r.raw_text.includes(args.query));
    case 'stats':return [rows.length,16000];
    case 'dictionary':return dictionary;
    case 'add_word':dictionary.push([args.spoken,args.canonical]);return;
    case 'remove_word':{const i=dictionary.findIndex(x=>x[0]===args.spoken);if(i>=0)dictionary.splice(i,1);return;}
    case 'legacy_status':return 'not_found';
    default:throw Error('Unexpected IPC '+name);
   }
  }}};
  window.__test.finishPractice=()=>{practice=true;update({phase:'complete',final_text:'A real transcript contract.',insertion:'practice',level:0})};
 });
 await integrated.goto('http://127.0.0.1:'+server.address().port);
 await integrated.getByRole('button',{name:'Get started'}).click();
 await integrated.waitForFunction(()=>document.querySelector('[data-permission=microphone]')?.dataset.state==='denied');
 assert.equal(await integrated.getByRole('button',{name:'Continue'}).isDisabled(),true);
 assert.equal(await integrated.locator('[data-state=inconsistent]').count(),1);
 await integrated.getByRole('button',{name:'Settings Microphone'}).click();
 await integrated.evaluate(()=>{Object.assign(window.__test.permissions,{microphone:'granted',accessibility:'granted',inputMonitoring:'granted'});window.dispatchEvent(new Event('focus'))});
 await integrated.waitForFunction(()=>document.querySelectorAll('[data-state=granted]').length===3);
 await integrated.screenshot({path:'permissions.png'});
 await integrated.getByRole('button',{name:'Continue'}).click();
 await integrated.getByRole('button',{name:'Download models'}).click();
 await integrated.waitForFunction(()=>document.querySelector('#transfer-fill')?.style.getPropertyValue('--progress')==='0.5');
 await integrated.evaluate(()=>window.__test.update({engine:'ready',bytes:200,total:200}));
 await integrated.getByRole('button',{name:'Continue'}).click();
 await integrated.getByRole('button',{name:'Test shortcut'}).click();
 await integrated.evaluate(()=>window.__test.shortcut());
 await integrated.getByRole('button',{name:'Continue'}).click();
 await integrated.getByRole('button',{name:'Start recording'}).click();
 await integrated.getByRole('button',{name:'Stop recording'}).click();
 await integrated.evaluate(()=>window.__test.finishPractice());
 await integrated.getByRole('button',{name:'Continue'}).click();
 await integrated.getByRole('button',{name:'Open Superflow'}).click();
 await integrated.getByRole('heading',{name:'Dashboard'}).waitFor();
 await integrated.getByText('No dictations yet.').waitFor();
 assert.equal(await integrated.locator('#live-text').isHidden(),true);
 assert.equal(await integrated.locator('#live-status').innerText(),'Ready to dictate');
 await integrated.screenshot({path:'dashboard.png'});
 await integrated.getByRole('button',{name:'History',exact:true}).click();
 await integrated.getByRole('heading',{name:'History'}).waitFor();
 await integrated.getByRole('button',{name:'Settings',exact:true}).click();
 await integrated.getByRole('heading',{name:'Settings'}).waitFor();
 await integrated.getByRole('button',{name:'Dictionary',exact:true}).click();
 await integrated.getByRole('textbox',{name:'Spoken phrase'}).fill('super flow');
 await integrated.getByRole('textbox',{name:'Preferred spelling'}).fill('Superflow');
 await integrated.getByRole('button',{name:'Add',exact:true}).click();
 await integrated.locator('#dictionary').getByText('super flow',{exact:true}).waitFor();
 await integrated.getByRole('button',{name:'Remove',exact:true}).click();
 await integrated.getByText('No custom terms.').waitFor();
 await integrated.locator('#page').evaluate(e=>e.scrollTop=0);
 await integrated.screenshot({path:'settings.png'});
 assert.equal(await integrated.locator('.settings-group').count(),1);
 await integrated.getByRole('button',{name:'General',exact:true}).click();
 assert.equal(await integrated.getByRole('button',{name:/Preview .* sound/}).count(),5);
 await integrated.getByRole('button',{name:'Mechanical',exact:true}).click();
 assert.equal(await integrated.getByRole('button',{name:'Mechanical',exact:true}).getAttribute('aria-pressed'),'true');
 await integrated.getByRole('button',{name:'Preview click sound'}).click();
 await integrated.evaluate(()=>window.__test.update({phase:'recording',level:.1}));
 await integrated.evaluate(()=>window.__test.update({phase:'complete',milestone:1000,insertion:'saved',level:0}));
 await integrated.getByText('You reached 1,000 words',{exact:true}).waitFor();
 assert.equal(await integrated.locator('.settings-group').count(),3);
 assert.equal(await integrated.locator('.nav svg[shape-rendering=crispEdges]').count(),3);
 assert.equal(await integrated.locator('.permission small').count(),0);
 assert.equal(await integrated.locator('html').evaluate(e=>getComputedStyle(e).colorScheme),'dark');
 await integrated.setViewportSize({width:600,height:720});
 assert.ok(await integrated.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),'Narrow layout must not overflow horizontally');
 assert.deepEqual(uiErrors,[]);
 console.log('Frontend IPC contract: full onboarding, practice, dashboard, empty history and dictionary CRUD passed (native not simulated as proof)');
 console.log('Browser smoke: shader, dark onboarding, blocked native permissions, back navigation passed');
}finally{await browser?.close();server.close()}
