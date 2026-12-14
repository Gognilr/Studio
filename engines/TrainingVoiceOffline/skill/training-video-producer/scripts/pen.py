"""Ordered pen animation. Font-derived line graphics are available under ARPHICPL.TXT.
Modifications: scaled, smoothed character medians; custom pen pressure and symbol strokes.
"""
from pathlib import Path
import json,math
import numpy as np

ROOT=Path(__file__).resolve().parents[1]
def stamp(t):
    cs=round(t*100);h,cs=divmod(cs,360000);m,cs=divmod(cs,6000);s,cs=divmod(cs,100);return f'{h}:{m:02}:{s:02}.{cs:02}'
def color(rgb):return rgb[4:6]+rgb[2:4]+rgb[:2]
def path(points,width=4):
    out=[]
    for i,(a,b) in enumerate(zip(points[:-1],points[1:])):
        dx=b[0]-a[0];dy=b[1]-a[1];length=max(.01,math.hypot(dx,dy));w=width*(.91+.12*math.sin(i*.24));nx=-dy/length*w/2;ny=dx/length*w/2
        pts=[(a[0]+nx,a[1]+ny),(b[0]+nx,b[1]+ny),(b[0]-nx,b[1]-ny),(a[0]-nx,a[1]-ny)]
        out.append('m '+f'{pts[0][0]:.1f} {pts[0][1]:.1f} l '+' '.join(f'{x:.1f} {y:.1f}' for x,y in pts[1:]))
    return ' '.join(out)
def dialog(a,b,p,layer=3,rgb='df5139',fade=0):
    if b<=a:return ''
    style='{\\an7\\pos(0,0)\\p1\\bord0\\shad0\\1c&H'+color(rgb)+'&'+(f'\\fad(0,{fade})' if fade else '')+'}'
    return f'Dialogue: {layer},{stamp(a)},{stamp(b)},Caption,,0,0,0,,{style}{p}{{\\p0}}\n'
def pen_tip(point,a,b):
    x,y=point
    outer=path([(x+2,y-2),(x+19,y-28)],8)
    inner=path([(x+4,y-5),(x+17,y-25)],4.8)
    return dialog(a,b,outer,8,'40536b')+dialog(a,b,inner,9,'fffefa')
def smooth(points):
    pts=np.array(points,dtype=float)
    if len(pts)==2:return np.linspace(pts[0],pts[1],max(3,int(np.linalg.norm(pts[1]-pts[0])/15))).tolist()
    # Quadratic corner smoothing follows each median; does not infer missing glyph strokes.
    out=[pts[0].tolist()]
    for i in range(1,len(pts)-1):
        a=(pts[i-1]+pts[i])/2;b=pts[i];c=(pts[i]+pts[i+1])/2
        for t in np.linspace(0,1,6):out.append(((1-t)**2*a+2*(1-t)*t*b+t*t*c).tolist())
    out.append(pts[-1].tolist());return out
def partial(points,fraction):
    pp=np.array(points);ll=np.linalg.norm(np.diff(pp,axis=0),axis=1);distance=fraction*sum(ll);out=[pp[0].tolist()]
    for a,b,length in zip(pp[:-1],pp[1:],ll):
        if distance>=length:out.append(b.tolist());distance-=length
        else:
            out.append((a+(b-a)*distance/max(.001,length)).tolist());break
    return out
def mark_ass(e,board_layout=False):
    x,y,w,h=e['box'];s=.7 if board_layout else .9;ox=32 if board_layout else 96;oy=130 if board_layout else 0
    x,y,w,h=ox+x*s,oy+y*s,w*s,h*s
    kind=e['kind'];rgb=e.get('color','df5139')
    if kind=='circle':
        cx=x+w/2;cy=y+h/2;rx=w/2+5;ry=h/2+5
        # Broad hand-drawn oval: reserve the corners of character ink, especially large titles.
        pp=[(cx+(rx+1.4*math.sin(t*3))*math.copysign(abs(math.cos(t))**.68,math.cos(t)),cy+ry*math.copysign(abs(math.sin(t))**.68,math.sin(t))) for t in np.linspace(-.55,5.91,110)]
    elif kind=='bracket':
        pp=[(x-5,y),(x-15,y),(x-15,y+h),(x-5,y+h)]
    elif kind=='check':
        pp=[(x-28,y+h*.52),(x-19,y+h*.75),(x-4,y+h*.22)]
    else:
        pp=[(x+w*t,y+h+2+1.3*math.sin(t*6)) for t in np.linspace(0,1,65)]
    out='';start=e['start'];duration=e['draw_seconds'];end=e['end'];hover=max(0,start-.38)
    out+=pen_tip(pp[0],hover,start)
    n=max(14,round(duration*25))
    for i in range(n):
        a=start+duration*i/n;b=start+duration*(i+1)/n
        part=partial(pp,((i+1)/n)**.88)
        out+=dialog(a,b,path(part,3.7 if board_layout else 4.4),3,rgb)+pen_tip(part[-1],a,b)
    out+=dialog(start+duration,end,path(pp,3.7 if board_layout else 4.4),3,rgb,450)
    return out

SYMBOLS={
    '≠': [[(.16,.38),(.86,.38)],[(.16,.62),(.86,.62)],[(.72,.16),(.3,.83)]],
    '＋': [[(.15,.49),(.86,.49)],[(.5,.16),(.5,.84)]],
    '？': [[(.17,.26),(.31,.13),(.58,.12),(.8,.27),(.76,.43),(.5,.6),(.5,.7)],[(.5,.85),(.51,.86)]],
}
def word_strokes(text,x,y,size):
    out=[]
    for i,c in enumerate(text):
        xx=x+i*size*.98
        if c in SYMBOLS:
            st=[[(xx+a*size,y+b*size) for a,b in p] for p in SYMBOLS[c]]
        else:
            data=json.loads((ROOT/f'handwriting/{c}.json').read_text(encoding='utf-8'))
            st=[[(xx+px/1024*size,y+(900-py)/1024*size) for px,py in smooth(m)] for m in data['medians']]
        out.extend(st)
    return out
def word_ass(item,y,first=False):
    text=item['text'];size=min(61,398/(len(text)*.98));x=1444
    strokes=word_strokes(text,x,y,size)
    lengths=[sum(math.dist(a,b) for a,b in zip(p[:-1],p[1:])) for p in strokes]
    # One frame minimum per stroke. Unequal lengths produce changing writing speed.
    weights=[.7+math.sqrt(max(1,l))/10 for l in lengths];total=sum(weights)
    duration=item['draw_seconds'];start=item['start'];out='';acc=[];cursor=start
    rgb='154d75' if first else '138668'
    out+=pen_tip(strokes[0][0],max(0,start-(.32 if first else .10)),start)
    for st,weight in zip(strokes,weights):
        dt=duration*weight/total;steps=max(1,round(dt*25))
        old=' '.join(path(p,3.1) for p in acc)
        for j in range(steps):
            a=cursor+dt*j/steps;b=cursor+dt*(j+1)/steps;pp=partial(st,(j+1)/steps)
            out+=dialog(a,b,old+' '+path(pp,3.1),4,rgb)+pen_tip(pp[-1],a,b)
        acc.append(st);cursor+=dt
    out+=dialog(cursor,item['end'],' '.join(path(p,3.1) for p in acc),4,rgb,250)
    return out
def board_ass(board):
    out=''
    for i,item in enumerate(board['items']):
        y=296+i*185
        out+=word_ass(item,y,i==0)
        if i and '≠' not in item['text'] and '？' not in item['text']:
            a=item['start']-.30;b=item['start']-.12;x=1635;yy=y-75
            pp=[(x,yy),(x,yy+37),(x-8,yy+25),(x,yy+37),(x+8,yy+25)]
            for frame in range(6):
                aa=max(0,a)+(b-max(0,a))*frame/6;bb=max(0,a)+(b-max(0,a))*(frame+1)/6
                partial_arrow=partial(pp,(frame+1)/6)
                out+=dialog(aa,bb,path(partial_arrow,2.8),3,'a9b5b8')+pen_tip(partial_arrow[-1],aa,bb)
            out+=dialog(b,item['end'],path(pp,2.8),3,'a9b5b8',250)
    return out
