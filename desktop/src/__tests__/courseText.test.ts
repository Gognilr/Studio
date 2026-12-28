import { describe, expect, it } from 'vitest';
import { courseTextProblem, slideScriptSource, splitNotes } from '../stores/editor';
describe('original paragraphs and explicit alternate readings', () => {
  it('preserves editors and native planning boundaries', () => {
    const exact = '𠮷MCP。\r\n\n第二段。\r尾段';
    expect(splitNotes(exact).join('')).toBe(exact);
    expect(courseTextProblem(exact)).toBeNull();
    for (const n of [120, 121, 600, 601, 1800, 1801]) {
      const s = '甲'.repeat(n);
      expect(splitNotes(s).join('')).toBe(s);
      expect(splitNotes(s).every(x => Array.from(x).length <= 600)).toBe(true);
      expect(courseTextProblem(s) === null).toBe(n <= 1800);
      expect(courseTextProblem(s, '甲。') === null).toBe(n <= 120);
    }
    const original = '甲'.repeat(120) + '\r\n乙';
    expect(courseTextProblem(original, '甲。\n乙。')).toBeNull();
    expect(courseTextProblem(original, '甲。')).not.toBeNull();
  });
});

import textCases from '../../../crates/media/tests/fixtures/course-text.json';
describe('shared editor/native fixture', () => {
  for (const row of textCases) it(row.id, () => {
    const source = row.source.repeat(row.repeat ?? 1);
    expect(courseTextProblem(source, row.reading ?? source) === null).toBe(row.ok);
    expect(splitNotes(source).join('')).toBe(source);
    if (row.title !== undefined) expect(slideScriptSource(row.title, row.body ?? '', '')).toBe(source);
  });
});

import { createPinia, setActivePinia } from 'pinia';
import { useEditorStore } from '../stores/editor';
describe('editor edit, invalidate and review again', () => {
  for (const row of textCases.filter(r => r.id.startsWith('FIX06-'))) it(row.id, () => {
    setActivePinia(createPinia());
    const e=useEditorStore();
    e.loadDefaultDemo();
    const u=e.units[0]!;
    e.updateUnitNarration(u.id,row.source);
    e.markUnitReviewed(u.id,true);
    expect(u.reviewed).toBe(true);
    e.updateUnitTtsInput(u.id,row.reading!);
    expect(u.reviewed).toBe(false);
    e.markUnitReviewed(u.id,true);
    expect(u.reviewed).toBe(row.ok);
  });
});

import boundaries from '../../../crates/media/tests/fixtures/reading-boundaries.json';
describe('R2-03: re-review edited text with scoped evidence', () => {
  for (const [source, reading, allowed] of boundaries as [string,string,boolean][]) {
    it(source+' ⇒ '+reading, () => {
      setActivePinia(createPinia());
      const editor=useEditorStore();
      editor.loadStressFixture(1);
      const unit=editor.units[0]!;
      editor.updateUnitNarration(unit.id,source);
      editor.updateUnitTtsInput(unit.id,reading);
      editor.markUnitReviewed(unit.id,true);
      expect([unit.narration,unit.tts_input,unit.reviewed]).toEqual([source,reading,allowed]);
    });
  }
});
