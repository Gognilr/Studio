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
