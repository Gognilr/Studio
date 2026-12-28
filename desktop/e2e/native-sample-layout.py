"""Controlled Edge, real Vue/App and real H.264 decoding; synthetic IPC bytes only.
From root: py -3.11 -X utf8 desktop/e2e/native-sample-layout.py after
Requires Playwright, ffmpeg, Edge and installed workspace dependencies."""
import base64, hashlib, json, os, subprocess, sys, time, urllib.request
from pathlib import Path
from playwright.sync_api import sync_playwright

root=Path.cwd()
out=Path(os.getenv('STUDIO_SAMPLE_LAYOUT_EVIDENCE',str(root/'.local/fix09'))).resolve()
out.mkdir(parents=True,exist_ok=True)
phase=sys.argv[1] if len(sys.argv)>1 else 'after'
mp4=out/'fixture.mp4'
if not mp4.exists():
    subprocess.run(['ffmpeg','-loglevel','error','-f','lavfi','-i','testsrc2=size=384x216:rate=10','-t','6','-an','-c:v','libx264','-pix_fmt','yuv420p','-movflags','+faststart',str(mp4)],check=True)
raw=mp4.read_bytes()
sha=lambda s:hashlib.sha256(s).hexdigest()
setup="""async data=>{
const {useEditorStore}=await import('/src/stores/editor.ts'),{useImportSessionStore}=await import('/src/stores/session.ts'),
{useNativeSampleStore}=await import('/src/stores/sample.ts'),{useStudioStore}=await import('/src/stores/studio.ts');
const ed=useEditorStore(),se=useImportSessionStore(),sm=useNativeSampleStore(),st=useStudioStore();
se.demoMode=false;se.scriptSource='local_notes';ed.loadStressFixture(3);ed.projectId='fixture';ed.activeRevision=3;ed.draftSeq=9;
se.speakers=[{id:'fiction',name:'虚构许可',role:'测试',authorized:true,referenceText:'虚构',noiseWarning:false,sampleDurationMs:4000,grant:{scope:'delivery',keep_playback:true,expires_unix:null},speakerRev:1}];se.selectedSpeakerId='fiction';
const titles=['按顺序检查课程材料。','第二段：检查画面和字幕。','第三段：核对引用范围。'];
for(const [i,u] of ed.units.entries()){u.reviewed=true;u.narration=titles[i];u.audioDataUrl=undefined;}
ed.saveState='saved';const ids=ed.units.map(u=>u.id);const lock={project_id:'fixture',base_revision:3,draft_seq:9};
const receipt={job_id:'fixture6',scene_ids:ids,duration_ms:6000,playback:{purpose:'sample_playback',speaker_id:'fiction',speaker_rev:1}};
if(data.variant==='long')se.slides[0].title='虚构培训项目超长页标题'.repeat(20);
window.f9calls=[];window.__TAURI_INTERNALS__={invoke:async(cmd)=>{window.f9calls.push(cmd);let result;
if(cmd==='media_sample_stream_info')result={job_id:'fixture6',bytes:data.bytes,sha256:data.sha,duration_ms:6000,peaks:[0,0,0],cues:data.variant==='empty'?[]:ids.map((scene_id,i)=>({scene_id,start_ms:i*2000+(data.variant==='gap'?500:0),end_ms:i*2000+1800,text:data.variant==='long'?titles[i].repeat(40):titles[i]}))};
else if(cmd==='media_sample_read_chunk')result={job_id:'fixture6',offset:0,bytes_base64:data.b64};else if(cmd==='speaker_revoke')result=2;else if(cmd==='media_open_sample')result=true;else throw Error('fixture: unsupported '+cmd);
return {ok:true,revision:3,draft_seq:9,data:result};}};
st.activeStep='sample';if(!sm.restore(lock,receipt))throw Error('restore failed');
window.f9={ed,se,sm,st};
}"""
sizes=[(1024,700),(1280,720),(1366,768),(1440,900),(1920,1080),(1024,640)]
hitjs="""el=>{const r=el.getBoundingClientRect(),x=r.x+r.width/2,y=r.y+r.height/2;return {x,y,top:r.top,bottom:r.bottom,hit:el.contains(document.elementFromPoint(x,y))}}"""
def run(b):
    def start(w,h,variant='normal'):
        p=b.new_page(viewport={'width':w,'height':h},device_scale_factor=1,**({'record_video_dir':out/'recordings','record_video_size':{'width':w,'height':h}} if phase!='before' and (w,h)==(1024,640) else {}))
        p.set_default_timeout(8000);p.on('pageerror',lambda err:print('pageerror',err,flush=True))
        p.goto(url);p.get_by_text('载入示例课件',exact=True).first.click()
        data=b'invalid video' if variant=='broken' else raw
        p.evaluate(setup,dict(bytes=len(data),sha=sha(data),b64=base64.b64encode(data).decode(),variant=variant))
        if variant in ('broken','empty'):p.locator('.stream-error').wait_for()
        else:
            try:p.wait_for_function("document.querySelector('.native-video video')?.readyState>=2")
            except Exception:
                print(p.locator('body').inner_text()[:1500],p.evaluate('[f9.sm.status,f9.sm.playable,f9.st.activeStep]'));raise
        return p
    def point(p,selector,index=0):
        return p.locator(selector).nth(index).evaluate(hitjs)
    def click(p,selector,index=0):
        a=point(p,selector,index);assert a['hit'],(selector,a)
        p.mouse.click(a['x'],a['y'])
    initial_failures=[]
    for w,h in sizes:
        p=start(w,h); stage=p.locator('.center-stage')
        checks={s:point(p,s) for s in ['.transport button','.caption','.cues .cue']}
        metrics=stage.evaluate('e=>[e.clientHeight,e.scrollHeight,e.getBoundingClientRect().bottom,e.scrollTop]')
        focus=p.evaluate('document.activeElement.tagName')
        print(w,h,'initial',focus,metrics,checks,flush=True)
        p.screenshot(path=out/f'{phase}-{w}x{h}.png')
        if not all(x['hit'] and x['bottom']<=metrics[2] for x in checks.values()):initial_failures.append((w,h))
        assert focus=='BODY' and p.locator('video').evaluate('v=>v.duration===6 && v.videoWidth===384')
        region=stage.bounding_box();
        if phase=='before':p.mouse.move(region['x']+12,region['y']+80);p.mouse.wheel(0,680);p.wait_for_timeout(180)
        print('stage wheel:',stage.evaluate('e=>e.scrollTop'),flush=True)
        if phase!='before':
            assert all(x['hit'] and x['bottom']<=metrics[2] for x in checks.values())
            click(p,'.transport button');p.wait_for_function("document.querySelector('video').currentTime>.1")
            click(p,'.transport button');assert p.locator('video').evaluate('v=>v.paused')
            cues=p.locator('.cues');cb=cues.bounding_box();p.mouse.move(cb['x']+45,cb['y']+cb['height']/2);p.mouse.wheel(0,630);p.wait_for_timeout(200)
            print('cue wheel',cues.evaluate('e=>[e.scrollTop,e.scrollHeight,e.clientHeight]'),flush=True)
            click(p,'.cues .cue',2);p.wait_for_function("document.querySelector('video').currentTime>=4")
            assert p.locator('.caption').inner_text()=='第三段：核对引用范围。'
            p.keyboard.press('Shift+Tab');assert p.locator('.cue').nth(1).evaluate('e=>document.activeElement===e')
            p.keyboard.press('Enter');p.wait_for_function("Math.abs(document.querySelector('video').currentTime-2)<.1")
            assert '已确认' not in p.locator('.center-stage').inner_text()
            print('third click, previous Tab + Enter, pause: OK')
        p.close()
    if phase=='before':assert not initial_failures,('initial reachability failures',initial_failures)
    else:extra(start,click)
def extra(start,click):
    p=start(1024,640,'long')
    caption=p.locator('.caption')
    assert caption.evaluate('e=>e.clientHeight<=52 && e.scrollHeight>e.clientHeight')
    cb=caption.bounding_box();p.mouse.move(cb['x']+12,cb['y']+12);p.mouse.wheel(0,350);p.wait_for_timeout(180)
    assert caption.evaluate('e=>e.scrollTop>0')
    assert len(p.locator('.thumb-caption').first.get_attribute('title'))>100
    p.screenshot(path=out/'after-long.png')
    click(p,'.sample-edit-script-btn')
    p.screenshot(path=out/'after-narrow-script.png')
    p.locator('.compact-tools').wait_for()
    assert p.locator('.cue-editor').is_visible() and not p.locator('.center-stage').is_visible()
    click(p,'.compact-tools button',0)
    assert p.locator('.center-stage').is_visible() and not p.locator('.cue-editor').is_visible()
    click(p,'.compact-tools button',2)
    assert p.locator('.cue-editor').is_visible() and p.locator('.center-stage').is_visible()
    assert p.locator('.stage-controls').evaluate('e=>e.scrollWidth<=e.clientWidth+1')
    assert p.locator('.slide-fallback-text').evaluate('e=>e.scrollHeight>e.clientHeight')
    p.screenshot(path=out/'after-fixed-compare.png')
    click(p,'.compact-tools button',3)
    assert p.locator('dialog').evaluate('e=>e.matches(":modal") && e.contains(document.activeElement)')
    click(p,'dialog .inspector nav button',2)
    p.screenshot(path=out/'after-properties.png')
    p.keyboard.press('Escape')
    assert p.locator('.compact-tools button').nth(3).evaluate('e=>e===document.activeElement')
    # A real resize moves the same inspector instance, not a duplicate global target.
    p.evaluate("window.previousInspector=document.querySelector('dialog .inspector')")
    p.set_viewport_size({'width':1280,'height':720})
    p.wait_for_function("document.querySelector('.cue-card.active .inspector')===window.previousInspector")
    p.set_viewport_size({'width':1024,'height':640})
    p.wait_for_function("document.querySelector('dialog .inspector')===window.previousInspector")
    click(p,'.compact-tools button',3)
    assert p.locator('dialog .inspector nav button').nth(2).get_attribute('aria-pressed')=='true'
    p.keyboard.press('Escape')
    assert p.locator('.compact-tools button').nth(3).evaluate('e=>e===document.activeElement')
    # Real header navigation unmounts the lesson desk, then mounts a fresh one.
    click(p,'.step-btn',0)
    p.wait_for_function("!window.previousInspector.isConnected && !document.querySelector('.property-drawer')")
    click(p,'.step-btn',1)
    p.wait_for_function("document.querySelector('dialog .inspector') && document.querySelector('dialog .inspector')!==window.previousInspector")
    click(p,'.compact-tools button',3)
    assert p.locator('dialog').evaluate('e=>e.matches(":modal") && e.contains(document.activeElement)')
    p.keyboard.press('Escape')
    assert p.locator('.compact-tools button').nth(3).evaluate('e=>e===document.activeElement')
    print('real viewport resize retains inspector identity and tab; unmount/remount creates independent host; focus restored',flush=True)
    click(p,'.compact-tools button',1)
    p.locator('.cue-card.active textarea.cue-textarea').fill('修改后的虚构原句')
    assert not p.evaluate('f9.sm.playable')
    p.close();print('long caption wheel, edit, picture/original/pin, properties/section/Esc focus, revision invalidation OK')
    p=start(1024,700,'gap');assert '没有字幕' in p.locator('.caption').inner_text();p.screenshot(path=out/'after-gap.png');p.close()
    for variant,reason in [('empty','缺少有效字幕'),('broken','不能解码')]:
        p=start(1280,720,variant);assert reason in p.locator('.stream-error').inner_text()
        click(p,'.stream-error button');p.wait_for_timeout(250);assert reason in p.locator('.stream-error').inner_text()
        click(p,'.sample-options summary');click(p,'.sample-actions button',2)
        assert p.evaluate("f9calls.includes('media_open_sample')")
        assert '已确认' not in p.locator('.center-stage').inner_text()
        p.screenshot(path=out/f'after-{variant}.png');p.close()
    p=start(1280,720);click(p,'.sample-options summary');click(p,'.sample-actions button',0)
    assert not p.evaluate('f9.sm.playable') and p.evaluate('f9.sm.extras.length')==1
    click(p,'.sample-actions button',3);assert p.evaluate('f9.sm.status')=='skipped'
    assert '已跳过' in p.locator('.sample-head').inner_text()
    p.close()
    p=start(1280,720);assert p.evaluate("f9.se.revokeSpeakerInBackend('fiction',1)");assert not p.evaluate('f9.sm.playable')
    assert p.locator('.native-video').count()==0;p.close()
    print('no current cue / absent track / decode error + retry + fallback request / add extra + skip / withdrawal OK')
port=18509;url=f'http://127.0.0.1:{port}'
with (out/(phase+'-vite.log')).open('w') as log:
    v=subprocess.Popen(['node',str(root/'desktop/node_modules/vite/bin/vite.js'),'--host','127.0.0.1','--port',str(port),'--strictPort'],cwd=root/'desktop',stdout=log,stderr=log)
    try:
        for _ in range(100):
            try:urllib.request.urlopen(url,timeout=.4);break
            except OSError:time.sleep(.2)
        with sync_playwright() as pw:
            b=pw.chromium.launch(executable_path=os.getenv('STUDIO_TEST_BROWSER',r'C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe'),headless=True)
            print('Edge',b.version,'100% DPR1; fixture SHA256',sha(raw),flush=True)
            run(b);b.close()
    finally:v.terminate();v.wait(12)
