"""Verify standalone packaging excludes speaker media, weights and topic-specific runners."""
from pathlib import Path
import ast,json
R=Path(__file__).resolve().parents[1]
required=['SKILL.md','agents/openai.yaml','scripts/course.py','scripts/pen.py','scripts/export_slides.ps1','references/teaching.md','references/runtime.md','references/course-schema.md','assets/handwriting/ARPHICPL.TXT']
required+=['scripts/receipt_guard.py','scripts/make_profile.py','references/recovery.md']
assert all((R/p).is_file() for p in required)
for p in R.rglob('*.py'):ast.parse(p.read_text(encoding='utf-8-sig'))
for p in R.rglob('*'):
    if p.is_file():
        assert p.suffix.lower() not in ['.wav','.mp3','.mp4','.pth','.ckpt','.safetensors','.pptx'],str(p)
        assert p.name!='training-video-speaker.json',str(p)
for p in (R/'assets/handwriting').glob('*.json'):
    data=json.loads(p.read_text(encoding='utf-8'))
    if p.name!='SOURCES.json':assert data.get('medians'),str(p)
print('PACKAGE_INSPECTION_PASSED',len(list(R.rglob('*'))))
