"""Build fictional inputs only. Python 3.11+, python-pptx 1.0.2, Pillow.
Run from anywhere: python scripts/tests/s01-fixtures.py <new-output-directory>.
Compare hashes for JSON/PNG/WAV, and canonical uncompressed ZIP members for PPTX.
"""
import hashlib
import json
import math
import shutil
import struct
import sys
import wave
import zipfile
from pathlib import Path
from PIL import Image, ImageDraw
from pptx import Presentation
from pptx.util import Inches
from pptx.enum.shapes import MSO_SHAPE
from pptx.dml.color import RGBColor

ROOT = Path(__file__).resolve().parents[2]
OUT = Path(sys.argv[1]).resolve()
OUT.mkdir(parents=True, exist_ok=False)
SEED = 20261226  # deterministic sequence, no randomness
BASELINE = "--baseline-v1" in sys.argv[2:]
def dump(path, obj):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(obj, ensure_ascii=False, sort_keys=True, indent=2) + "\n", encoding="utf-8")
def course(label, count, chapters, units, questions, wide=False, variant=False):
    root = OUT / label
    root.mkdir()
    ppt = Presentation()
    ppt.slide_width = Inches(13.333 if wide else 10)
    ppt.slide_height = Inches(7.5)
    notes = []
    for p in range(1, count+1):
        slide = ppt.slides.add_slide(ppt.slide_layouts[6])
        title = f"虚构培训 第{p}页"
        if not (variant and p == 2):
            slide.shapes.add_textbox(Inches(1), Inches(1), Inches(7), Inches(1)).text = title
        if not BASELINE and p == 1 and not variant:
            oval = slide.shapes.add_shape(MSO_SHAPE.OVAL, Inches(0.8), Inches(0.8), Inches(5.5), Inches(1.2))
            oval.fill.background()
            oval.line.color.rgb = RGBColor(190, 50, 40)
        if not BASELINE and variant and p == 1:
            group = slide.shapes.add_group_shape()
            group.shapes.add_textbox(Inches(1), Inches(2), Inches(5), Inches(1)).text = "虚构分组对象"
            group.shapes.add_shape(MSO_SHAPE.RECTANGLE, Inches(5), Inches(2), Inches(1), Inches(1))
        if p == 2 and not variant:
            table = slide.shapes.add_table(2, 2, Inches(1), Inches(3), Inches(6), Inches(2)).table
            table.cell(0,0).text = "虚构项目"
            table.cell(1,0).text = "复核"
            if not BASELINE:
                slide.shapes.add_textbox(Inches(1), Inches(5.5), Inches(4), Inches(0.6)).text = "板书：复核"
        text = [f"第{p}页第一句：核对虚构记录。", f"第{p}页第二句：等待6分钟。"]
        if not BASELINE and label == "F1" and p == 3:
            text = ["第3页：思考六秒，哪项应先核对？答案：虚构记录。"]
            slide.shapes.add_textbox(Inches(1), Inches(3), Inches(6), Inches(1)).text = "思考六秒：哪项应先核对？"
        if not BASELINE and variant and p == 1:
            text.append("长术语：虚构设备全过程状态一致性复核与异常处理流程。")
        if variant and p == 3:
            text = []
        if label == "F1b-changed" and p == 3:
            text[1] = "第3页第二句：等待8分钟。"
        tf = slide.notes_slide.notes_text_frame
        if text:
            tf.text = text[0]
            for line in text[1:]:
                tf.add_paragraph().text = line
        else:
            tf.clear()
        img = Image.new("RGB", (1280,720) if wide else (800,600), (241,244,247))
        draw = ImageDraw.Draw(img)
        draw.rectangle([60,80,450,160], fill=(28,72,118))
        draw.text((80,105), f"FICTIONAL SLIDE {p}", fill="white")
        img_path = root / f"page-{p:03}.png"
        img.save(img_path)
        if not BASELINE and variant and p == 2:
            slide.shapes.add_picture(str(img_path), 0, 0, width=ppt.slide_width, height=ppt.slide_height)
        notes.append({"page": p, "title":title, "paragraphs":text})
    ppt.save(root / "虚构 课件's.pptx")
    dump(root / "expected.json", {"seed":SEED,"pages":notes,"chapters":chapters,
        "units":[{"id":f"u{i+1:03}","page":1+i*count//units,"chapter":1+i*chapters//units,
          "text":f"虚构内容第{i+1}段。"} for i in range(units)],
        "questions":[{"id":f"q{i+1}","page":1+i*count//max(questions,1),
            "prompt":"哪项应先核对？","answer":"虚构记录","think_seconds":6} for i in range(questions)],
        "marks":[{"page":1,"kind":"circle","x":0.2,"y":0.2},{"page":2,"kind":"board","text":"复核"}]})
for name in ("source.json","lesson.json","proposal.schema.json"):
    p=ROOT/"RustStudio-Plan"/"examples"/name
    if p.exists():
        (OUT/"F0").mkdir(exist_ok=True)
        shutil.copyfile(p,OUT/"F0"/name)
course("F1",3,2,5,1)
course("F1-wide",3,2,5,1,True,True)
course("F1b",4,2,8,2)
course("F1b-changed",4,2,8,2)
course("F3a",19,5,155,0)
course("F3b",28,8,190,10,True)
(OUT/"F2").mkdir()
dump(OUT/"F2"/"expected.json", {"segments":["甲段整理文件。","乙段核对日期。","丙段保存结果。"],
    "mutation":{"segment":2,"tts_input":"乙段核对完成日期。"},"variations":["dictionary","role","reference","authorization"]})
with wave.open(str(OUT/"F2"/"synthetic.wav"),"wb") as w:
    w.setparams((1,2,32000,0,"NONE","not compressed"))
    w.writeframes(b"".join(struct.pack("<h",int(1500*math.sin(2*math.pi*220*i/32000))) for i in range(32000)))
dump(OUT/"F4"/"faults.json", {"isolated_only":True,"cases":["corrupt","expired","low_disk","missing_office","changed_domain","empty_response","revoked_voice","interrupted_concurrent_edit"]})
if not BASELINE:
    (OUT/"F4"/"corrupt.pptx").write_bytes(b"not a ZIP: fictional corrupt sample")
    (OUT/"F4"/"empty-response.json").write_text("", encoding="utf-8")
    dump(OUT/"F4"/"expired.json", {"test_only":True,"expires_utc":"2000-01-01T00:00:00Z","expected":"reject"})
    dump(OUT/"F4"/"domain-changed.json", {"test_only":True,"confirmed":"https://example.invalid","changed":"https://changed.invalid","expected":"reject"})
    dump(OUT/"F4"/"revoked-voice.json", {"test_only":True,"speaker_id":"fictional","authorized":False,"expected":"reject"})
    dump(OUT/"F4"/"fault-injection-plan.json", {"test_only":True,"low_disk":"quota volume only","missing_office":"doctor simulation only","interrupted_concurrent_edit":"isolated synthetic draft, no user processes"})
    dump(OUT/"F3-variant-plan.json", {"test_only":True,"cases":[{"pages":7,"chapters":2,"units":21,"questions":0},{"pages":9,"chapters":2,"units":29,"questions":2,"consecutive":True},{"pages":3,"chapters":1,"units":140,"questions":1}]})
manifest={}
for f in sorted(OUT.rglob("*")):
    if not f.is_file():continue
    row={"sha256":hashlib.sha256(f.read_bytes()).hexdigest()}
    if f.suffix==".pptx" and zipfile.is_zipfile(f):
        with zipfile.ZipFile(f) as z:
            row["content_sha256"]={n:hashlib.sha256(z.read(n)).hexdigest() for n in sorted(z.namelist())}
    manifest[f.relative_to(OUT).as_posix()]=row
dump(OUT/"manifest.json",manifest)
