import { afterEach, describe, expect, it, vi } from 'vitest';
import { createPinia } from 'pinia';
import { enableAutoUnmount, mount } from '@vue/test-utils';
import { nextTick } from 'vue';
import CueEditor from '../components/CueEditor/CueEditor.vue';
import { useEditorStore } from '../stores/editor';

enableAutoUnmount(afterEach);
afterEach(() => { vi.restoreAllMocks(); });

function setup() {
  const pinia = createPinia();
  const editor = useEditorStore(pinia);
  editor.loadDefaultDemo();
  const wrapper = mount(CueEditor, {
    global: { plugins: [pinia] },
    attachTo: document.body,
    props: { mode: 'script', slide: null, canSynthesizeVoice: false },
  });
  const scroller = wrapper.get('.cue-list-scroll');
  const list = scroller.element as HTMLElement;
  return { editor, wrapper, scroller, list };
}

describe('cue list follows current page without taking focus', () => {
  it('uses measured card geometry, preserves pause and can reselect the same page', async () => {
    const { editor, wrapper, scroller, list } = setup();
    const second = wrapper.get('.cue-card:nth-of-type(2)').element;
    vi.spyOn(second, 'getBoundingClientRect').mockImplementation(
      () => new DOMRect(0, 263 - list.scrollTop, 280, 250)
    );
    const page = editor.units[1]!.page;
    editor.selectPage(page);
    await nextTick();
    expect(list.scrollTop).toBe(263);
    await scroller.trigger('scroll');
    expect(editor.autoFollow).toBe(true);
    list.scrollTop = 12;
    await scroller.trigger('scroll');
    expect(editor.autoFollow).toBe(false);
    editor.selectPage(page);
    await nextTick();
    expect(list.scrollTop).toBe(263);
    expect(editor.autoFollow).toBe(false);
    expect(document.activeElement).not.toBe(second.querySelector('textarea'));
  });

  it('renders the target in a windowed long lesson and ignores stale selections', async () => {
    const { editor, wrapper } = setup();
    editor.loadStressFixture(155);
    await nextTick();
    editor.selectPage(39);
    await nextTick();
    await nextTick();
    expect(wrapper.get('.cue-card.active .cue-id').text()).toContain('P39 ');
    expect(wrapper.findAll('.cue-card').length).toBeLessThanOrEqual(20);
    editor.selectPage(12);
    await nextTick();
    editor.selectPage(1);
    await nextTick();
    await nextTick();
    expect(wrapper.get('.cue-card.active .cue-id').text()).toContain('P1 ');
  });

  it('expands clicked collapsed cue without breaking IME input', async () => {
    const { wrapper, editor } = setup();
    // Each active card has one original and one multiline alternate. Collapsed cards have neither.
    expect(wrapper.findAll('.cue-card.active textarea.cue-textarea')).toHaveLength(1);
    expect(wrapper.findAll('.cue-card.active textarea.tts-input')).toHaveLength(1);
    expect(wrapper.findAll('.cue-card.collapsed textarea')).toHaveLength(0);
    const secondCard = wrapper.findAll('.cue-card')[1]!;
    expect(secondCard.classes()).toContain('collapsed');
    await secondCard.trigger('click');
    await nextTick();
    expect(editor.selectedUnitId).toBe(editor.units[1]!.id);
    expect(editor.selectedPage).toBe(editor.units[1]!.page);

    const field = wrapper.get('.cue-card.active .cue-textarea');
    const original = editor.units[0]!.narration;
    const before = editor.units[1]!.narration;
    (field.element as HTMLTextAreaElement).focus();
    await field.trigger('compositionstart');
    (field.element as HTMLTextAreaElement).value = '输入';
    await field.trigger('input');
    expect(editor.units[1]!.narration).toBe(before);
    await field.trigger('compositionend');
    expect(editor.units[1]!.narration).toBe('输入');
    expect(editor.units[0]!.narration).toBe(original);
    expect(document.activeElement).toBe(field.element);
  });

  it('collapses reviewed cue, auto-advances to next unreviewed cue and syncs page', async () => {
    const { wrapper, editor } = setup();
    const first = editor.units[0]!;
    const second = editor.units[1]!;
    first.reviewed = false;
    second.reviewed = false;
    editor.selectUnit(first.id);
    await nextTick();

    const reviewBtn = wrapper.get('.cue-card.active .review-btn');
    await reviewBtn.trigger('click');
    await nextTick();

    expect(first.reviewed).toBe(true);
    expect(editor.selectedUnitId).toBe(second.id);
    expect(editor.selectedPage).toBe(second.page);
    expect(wrapper.findAll('.cue-card')[0]!.classes()).toContain('collapsed');
    expect(wrapper.findAll('.cue-card')[0]!.classes()).toContain('reviewed');
    expect(wrapper.findAll('.cue-card')[1]!.classes()).toContain('active');

    // Selecting a page with mixed review states focuses its first unreviewed unit
    const samePageUnit = editor.units.find((u) => u.page === first.page && u.id !== first.id);
    if (samePageUnit) {
      samePageUnit.reviewed = false;
      editor.selectPage(first.page);
      await nextTick();
      expect(editor.selectedUnitId).toBe(samePageUnit.id);
    }
  });
});
