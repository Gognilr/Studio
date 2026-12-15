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

  it('keyboard focus on a different cue selects it without stealing its caret or breaking IME', async () => {
    const { wrapper, editor } = setup();
    const field = wrapper.findAll('textarea')[1]!;
    const original = editor.units[0]!.narration;
    const before = editor.units[1]!.narration;
    field.element.focus();
    await nextTick();
    expect(editor.selectedUnitId).toBe(editor.units[1]!.id);
    await field.trigger('compositionstart');
    field.element.value = '输入';
    await field.trigger('input');
    expect(editor.units[1]!.narration).toBe(before);
    await field.trigger('compositionend');
    expect(editor.units[1]!.narration).toBe('输入');
    expect(editor.units[0]!.narration).toBe(original);
    expect(document.activeElement).toBe(field.element);
  });
});
