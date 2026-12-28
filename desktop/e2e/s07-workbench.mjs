import assert from 'node:assert/strict';
import {spawn} from 'node:child_process';
import {existsSync} from 'node:fs';
import {mkdtemp, mkdir, writeFile, rm} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join,resolve} from 'node:path';
import {randomUUID} from 'node:crypto';
import {once} from 'node:events';
import {createServer} from 'vite';

const exe=[process.env.STUDIO_TEST_BROWSER,
  process.env['ProgramFiles(x86)'] && join(process.env['ProgramFiles(x86)'],'Microsoft/Edge/Application/msedge.exe'),
  process.env.ProgramFiles && join(process.env.ProgramFiles,'Google/Chrome/Application/chrome.exe'),
  '/usr/bin/chromium','/usr/bin/google-chrome'].find(p=>p&&existsSync(p));
assert(exe,'No Chromium/Edge executable; set STUDIO_TEST_BROWSER');
const profile=await mkdtemp(join(tmpdir(),'studio-browser-'));
const dest=resolve('../.local/evidence/S07/browser',randomUUID());await mkdir(dest,{recursive:true});
const server=await createServer({server:{host:'127.0.0.1',port:0,strictPort:true},logLevel:'error'});
let browser,session,seq=0,buffer='';
const pending=new Map();
function call(method,params={},sessionId){
  const id=++seq;
  return new Promise((ok,no)=>{
    const timer=setTimeout(()=>{pending.delete(id);no(Error('Timeout: '+method));},15000);
    pending.set(id,msg=>{clearTimeout(timer);msg.error?no(Error(JSON.stringify(msg.error))):ok(msg.result);});
    browser.stdio[3].write(JSON.stringify({id,method,params,sessionId})+'\0');
  });
}
const page=(m,p)=>call(m,p,session);
const evaluate=async expression=>{const r=await page('Runtime.evaluate',{expression,returnByValue:true});
  assert(!r.exceptionDetails,JSON.stringify(r.exceptionDetails));return r.result.value;};
const screenshot=async name=>writeFile(join(dest,name+'.png'),Buffer.from((await page('Page.captureScreenshot',{format:'png'})).data,'base64'));
async function waitFor(expression){for(let i=0;i<100;i++){if(await evaluate(expression))return;await new Promise(r=>setTimeout(r,100));}throw Error('Not found: '+expression);}
try{
  await server.listen();const port=server.httpServer.address().port;
  browser=spawn(exe,['--headless=new','--remote-debugging-pipe','--no-first-run','--disable-background-networking','--disable-sync','--disable-extensions','--user-data-dir='+profile,'about:blank'],
      {stdio:['ignore','ignore','ignore','pipe','pipe'],windowsHide:true});
  browser.stdio[4].setEncoding('utf8').on('data',v=>{buffer+=v;let pos;
    while((pos=buffer.indexOf('\0'))>=0){const item=JSON.parse(buffer.slice(0,pos));buffer=buffer.slice(pos+1);
      if(pending.has(item.id)){pending.get(item.id)(item);pending.delete(item.id);}}});
  const target=(await call('Target.createTarget',{url:'about:blank'})).targetId;
  session=(await call('Target.attachToTarget',{targetId:target,flatten:true})).sessionId;
  await page('Page.enable');const url='http://127.0.0.1:'+port;
  await page('Page.navigate',{url});
  await waitFor("document.querySelector('#start-hero-title')");
  const clickText=async (selector,text)=>{const el="Array.from(document.querySelectorAll("+JSON.stringify(selector)+")).find(x=>x.textContent.trim()==="+JSON.stringify(text)+")";await waitFor(el);await evaluate("("+el+").click()");};
  await clickText('button','载入示例课件');
  await clickText('button','进入编排讲稿');
  await waitFor("document.querySelector('.cue-card.active .cue-textarea')");
  for (const [width,height] of [[1024,640],[1280,720],[1440,900]]){
    await page('Emulation.setDeviceMetricsOverride',{width,height,deviceScaleFactor:1,mobile:false});
    const inspector=width<1200?'dialog .inspector':'.cue-card.active .inspector';
    await waitFor("document.querySelector("+JSON.stringify(inspector)+")");
    if(width>=1200) await evaluate("document.querySelector("+JSON.stringify(inspector)+").open=false");
    await screenshot('script-'+width);
    if(width<1200)await clickText('.compact-tools button','语段属性');
    await evaluate("document.querySelector("+JSON.stringify(inspector)+").open=true");
    await clickText(inspector+' nav button','分章');
    await evaluate("document.querySelector("+JSON.stringify(inspector)+").scrollIntoView({block:'center'})");
    await screenshot('chapter-'+width);
    if(width<1200)await clickText('dialog header button','关闭');
    assert(await evaluate("document.documentElement.scrollWidth<=window.innerWidth+1"),'horizontal overflow at '+width);
  }
  await clickText('.cue-card.active .inspector nav button','问答');
  await clickText('.cue-card.active .inspector button','保存问题与讲评');
  assert(await evaluate("!!document.querySelector('.inspector [role=alert]')"),'empty pair not rejected');
  await screenshot('empty-pair-refusal');console.log('S07 browser UI: three sizes, six views, invalid pair; '+dest);

}catch(e){if(session)await screenshot('failure').catch(()=>{});console.error('E2E failed; evidence '+dest,e);process.exitCode=1;}
finally{
  if(browser && browser.exitCode===null){const done=once(browser,'exit');await call('Browser.close').catch(()=>browser.kill());await done;}
  await server.close();await rm(profile,{recursive:true,force:true,maxRetries:5,retryDelay:150});
}
