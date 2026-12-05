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
 await page.getByRole('heading',{name:'Make it yours.'}).waitFor();
 assert.equal(await page.getByRole('button',{name:'Continue'}).isDisabled(),true);
 assert.match(await page.locator('#status').innerText(),/Native permissions require/);
 await page.getByRole('button',{name:'Back'}).click();
 await page.getByRole('heading',{name:'Speak. It types.'}).waitFor();
 await page.screenshot({path:'onboarding.png'});
 assert.deepEqual(errors,[]);
 console.log('Browser smoke: shader, dark onboarding, blocked native permissions, back navigation passed');
}finally{await browser?.close();server.close()}
