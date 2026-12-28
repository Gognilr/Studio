import { afterEach, describe, expect, it } from 'vitest';
import { createPinia, disposePinia } from 'pinia';
import { mount } from '@vue/test-utils';
import CueEditor from '../components/CueEditor/CueEditor.vue';
import { useEditorStore } from '../stores/editor';

describe('inspector host lifetime', () => {
  const handles: Array<() => void> = [];
  afterEach(() => handles.splice(0).reverse().forEach(dispose => dispose()));

  function desk() {
    const pinia = createPinia();
    useEditorStore(pinia).loadDefaultDemo();
    const host = document.createElement('div');
    const wrapper = mount(CueEditor, {
      global: { plugins: [pinia] },
      props: { mode: 'script', slide: null, canSynthesizeVoice: false, compactProperties: true, propertyHost: null },
    });
    let mounted = true;
    function unmount() { if (mounted) { wrapper.unmount(); disposePinia(pinia); mounted = false; } }
    handles.push(unmount);
    return { wrapper, host, unmount };
  }

  it('keeps inspectors instance-local in detached mounts, including a late ref and moving inline', async () => {
    const a = desk(), b = desk();
    const ai = a.wrapper.get('.inspector').element, bi = b.wrapper.get('.inspector').element;
    expect(ai).not.toBe(bi);
    expect(ai.isConnected).toBe(false);
    expect(bi.isConnected).toBe(false);
    await a.wrapper.setProps({ propertyHost: a.host });
    await b.wrapper.setProps({ propertyHost: b.host });
    expect(a.host.querySelector('.inspector')).toBe(ai);
    expect(b.host.querySelector('.inspector')).toBe(bi);
    await a.wrapper.setProps({ compactProperties: false });
    expect(a.wrapper.get('.inspector').element).toBe(ai);
    expect(a.host.querySelector('.inspector')).toBeNull();
    await a.wrapper.setProps({ compactProperties: true });
    expect(a.host.querySelector('.inspector')).toBe(ai);
    a.unmount();
    expect(a.host.querySelector('.inspector')).toBeNull();
    expect(b.host.querySelector('.inspector')).toBe(bi);
    const c = desk();
    await c.wrapper.setProps({ propertyHost: c.host });
    expect(c.host.querySelector('.inspector')).not.toBe(ai);
    expect(b.host.querySelector('.inspector')).toBe(bi);
  });
});