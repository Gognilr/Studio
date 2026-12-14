"""Design-only local Chromium verification. Usage: python ui_test.py [--capture]."""
from pathlib import Path
import sys
from playwright.sync_api import sync_playwright
D=Path(__file__).resolve().parents[1]/'design'
with sync_playwright() as pw:
    browser=pw.chromium.launch(headless=True)
    page=browser.new_page(viewport={'width':1440,'height':900},reduced_motion='reduce')
    page.set_default_timeout(3800)
    errors=[]
    net=[]
    page.on("pageerror",lambda e:errors.append(str(e)))
    page.on("request",lambda req:net.append(req.url) if req.url.startswith(('http:','https:')) else None)
    page.goto((D/'Studio.html').as_uri())
    def click(name):
        scope='dialog[open]' if page.locator('dialog').is_visible() else '#app'
        page.locator(scope+' [data-a="'+name+'"]').first.click()
    def snap(name):
        if '--capture' in sys.argv:
            page.mouse.move(1,1)
            page.evaluate("document.activeElement.blur()")
            page.wait_for_timeout(80)
            page.screenshot(path=D/(name+'.png'))
    def modal():
        assert page.locator('dialog').is_visible()
        page.keyboard.press('Escape')
    assert not errors,errors
    snap('01-Start')
    click('go')
    snap('01-Setup')
    page.select_option('#mode',index=1);click('go');assert page.locator('dialog').is_visible()
    click('s2');snap('02-Script')
    click('go');click('sample');click('cue1');page.keyboard.press('ArrowRight');page.keyboard.press('ArrowRight')
    assert page.locator('.wave').get_attribute('aria-valuenow')=='10'
    snap('03-Preview')
    click('play');page.wait_for_timeout(260);click('play')
    click('cc');assert not page.locator('#caption').is_visible()
    click('cc');click('zoom');modal()
    click('clip');page.fill('#line','这是虚构测试句。');click('save')
    assert '虚构测试句' in page.locator('.cue.sel').inner_text()
    click('p3');click('tab1');click('tab0');click('speaker');modal()
    click('settings');modal()
    page.reload();click('s3');click('go')
    page.wait_for_timeout(760);click('go');assert '继续制作' in page.locator('footer').inner_text()
    click('fault');snap('04-Recovery');click('go')
    page.wait_for_function('job===100',timeout=32000)
    click('go');snap('05-Review')
    for i in range(5):
        click('go');click('check'+str(i))
    click('go');click('export');assert '没有写入' in page.locator('main').inner_text()
    print('5 stages: setup / cloud preview / edit / playback simulation / pause / retry / review / simulated export PASS')
    for w,h in [(1920,1080),(1440,900),(1366,768),(1280,720),(1024,640),(820,650),(390,844)]:
        page.set_viewport_size(dict(width=w,height=h))
        for stage in range(1,6):
            click('s'+str(stage))
            if stage==1:click('go')
            state=page.evaluate("""()=>{const first=s=>document.querySelector(s);const r=first('footer .primary').getBoundingClientRect();return [document.body.scrollWidth,first('main').scrollWidth,first('main').clientWidth,r.bottom,r.right,first('.desk')?.scrollWidth||0]}""")
            assert state[0]<=w+1 and state[1]<=state[2]+1 and state[3]<=h+1 and state[4]<=w+1 and state[5]<=w+1,(stage,w,h,state)
            if stage==3 and w==1280:snap('03-Compact')
        print('PASS',w,h)
    assert not errors and not net,(errors,net)
    print('Runtime errors: 0. HTTP(S) requests: 0. Chromium',browser.version)
    browser.close()
