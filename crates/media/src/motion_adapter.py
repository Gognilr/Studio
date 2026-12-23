"""Fixed private adapter. No command, executable, filename or Python path comes from the draft."""
from pathlib import Path
import importlib.util,sys,json,subprocess
from PIL import Image,ImageOps
root=Path(__file__).resolve().parents[1]
def load(n):
    spec=importlib.util.spec_from_file_location(n,root/'scripts'/f'{n}.py')
    mod=importlib.util.module_from_spec(spec);sys.modules[n]=mod;spec.loader.exec_module(mod);return mod
load('receipt_guard');pen=load('pen');course=load('course')
src,font,bold,ffmpeg=sys.argv[1:5]
data=json.loads((root/'motion.json').read_text(encoding='utf-8'))
# A libass vector, not draft text. Map source-normalized coordinates into the
# actual fitted picture before the legacy 90% stage/70% board transformation.
with Image.open(src) as original:
    if original.format!='PNG' or original.width*original.height>33554432: raise ValueError('source')
    scaled=ImageOps.contain(original.convert('RGB'),(1920,1080))
w,h=scaled.size; dx,dy=(1920-w)//2,(1080-h)//2
bg=Image.new('RGB',(1920,1080),'#101c32');bg.paste(scaled,(dx,dy));bg.save(root/'slides/slide_001.png')
def timed(a):
    t=a.get('start_ms')
    if t is None:
        k=a.get('anchor')
        if not k or data['narration'].count(k)!=1: raise ValueError('anchor')
        t=data['char_times_ms'][data['narration'].index(k)]
    d={'start':t/1000}
    for old,new in [('draw_ms','draw_seconds'),('end_ms','end')]:
        if a.get(old) is not None:d[new]=a[old]/1000
    return d
v={'marks':[]}
for m in data['marks']:
    x,y,bw,bh=m['box_norm'];v['marks'].append(dict(timed(m),target='mark',kind=m['kind'],color=m['color'],box=[dx+w*x,dy+h*y,w*bw,h*bh]))
if data.get('board'):
    b=data['board'];v['board']={'title':b['title'],'flow':b['flow'],'items':[dict(timed(i),text=i['text']) for i in b['items']]}
original=pen.mark_ass
def mark(e,board=False):
    if e['kind'] not in ('arrow','highlight'):return original(e,board)
    x,y,w,h=e['box']; sc=.7 if board else .9;x=(32 if board else 96)+sc*x;y=(130 if board else 0)+sc*y;w*=sc;h*=sc
    rgb=e['color'];start=e['start'];end=e['end'];draw=e['draw_seconds'];out=''
    count=max(2,round(25*draw))
    def graphic(f):
        if e['kind']=='highlight':
            return f'm {x:.1f} {y:.1f} l {x+w*f:.1f} {y:.1f} {x+w*f:.1f} {y+h:.1f} {x:.1f} {y+h:.1f}'
        a=(x,y+h);b=(x+w*f,y+h*(1-f)); segs=[a,b]
        if f>=.9:segs.extend([(b[0]-.23*w,b[1]+.08*h),b,(b[0]-.06*w,b[1]+.24*h)])
        return pen.path(segs,4)
    for k in range(count):
        a=start+draw*k/count;b=start+draw*(k+1)/count
        out+=pen.dialog(a,b,graphic((k+1)/count),3,rgb)
    out+=pen.dialog(start+draw,end,graphic(1),3,rgb)
    if e['kind']=='highlight':out=out.replace(chr(92)+'p1',chr(92)+'1a&HAA&'+chr(92)+'p1')
    return out
pen.mark_ass=mark
def run(args,cwd=None):
    if Path(args[0]).resolve()!=Path(ffmpeg).resolve():raise ValueError('tool')
    cmd=[ffmpeg,'-nostdin','-filter_threads','1','-filter_complex_threads','1',*map(str,args[1:])]
    p=subprocess.run(cmd,cwd=cwd,capture_output=True)
    if p.returncode:raise RuntimeError('ffmpeg failed')
    return '', ''
course.run=run
u={'id':'unit','page':1,'chapter':1,'narration':data['narration'],'pause_after':data['pause_ms']/1000,'thinking_seconds':data['thinking_ms']/1000,'visual':v}
a={'seconds':data['speech_ms']/1000,'char_times':[t/1000 for t in data['char_times_ms']],'cues':[],'audio_sha256':None}
course.scene(root,{},dict(ffmpeg=ffmpeg,font=font,bold_font=bold),u,a)
