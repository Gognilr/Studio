import { mount, flushPromises, type VueWrapper } from '@vue/test-utils';
import { createPinia, disposePinia, type Pinia } from 'pinia';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import App from '../App.vue';

const { invoke, onCloseRequested } = vi.hoisted(() => ({ invoke: vi.fn(), onCloseRequested: vi.fn() }));
vi.mock('@tauri-apps/api/core', () => ({ invoke }));
vi.mock('@tauri-apps/api/window', () => ({ getCurrentWindow: () => ({ onCloseRequested }) }));

let pinia: Pinia;
let view: VueWrapper;
let failSave: boolean;
let disk: { script: string; glossary: string };
let seq: number;

async function start() {
  pinia = createPinia();
  view = mount(App, { global: { plugins: [pinia] } });
  await flushPromises();
}

async function enter() {
  const start = view.findAll('button').find(b => b.text().includes('仅配音'));
  expect(start).toBeTruthy();
  await start!.trigger('click');
  await flushPromises();
  await vi.waitFor(() => expect(onCloseRequested).toHaveBeenCalled());
}

async function home() {
  await view.get('footer .btn-secondary').trigger('click');
  await flushPromises();
}

beforeEach(async () => {
  vi.stubGlobal('__TAURI_INTERNALS__', {});
  failSave = false;
  disk = { script: '', glossary: '' };
  seq = 0;
  onCloseRequested.mockReset().mockResolvedValue(() => {});
  invoke.mockReset().mockImplementation((cmd, args) => {
    if (cmd === 'runtime_probe') return { ok: true, data: { os: 'win', arch: 'test', read_only_store: false } };
    if (cmd === 'project_list') return { ok: true, data: [] };
    if (cmd === 'voice_draft_load') return { ok: true, data: { ...disk }, draft_seq: seq };
    if (cmd === 'voice_draft_save') {
      if (failSave) return { ok: false, error: { message: '模拟磁盘写入失败' } };
      if (args.req.draft_seq !== seq) throw new Error('unexpected sequence');
      disk = { ...args.req.body };
      return { ok: true, data: null, draft_seq: ++seq };
    }
    throw new Error('Unexpected command ' + cmd);
  });
  await start();
});

afterEach(() => {
  view.unmount();
  disposePinia(pinia);
  vi.unstubAllGlobals();
});

it('uses the actual voice-only inputs, flushes on return, restores after full remount without speaker authority', async () => {
  await enter();
  const text = { script: '第一段。\n\n第二段。 ', glossary: 'PPT => P-P-T' };
  await view.get('#audio-script').setValue(text.script);
  await view.get('#audio-glossary').setValue(text.glossary);
  await home();
  expect(view.find('#audio-script').exists()).toBe(false);
  expect(disk).toEqual(text);
  await enter();
  expect(view.get<HTMLTextAreaElement>('#audio-script').element.value).toBe(text.script);
  expect(view.get<HTMLInputElement>('#audio-glossary').element.value).toBe(text.glossary);
  view.unmount();
  disposePinia(pinia);
  await start();
  await enter();
  expect(view.get<HTMLTextAreaElement>('#audio-script').element.value).toBe(text.script);
  expect(view.get<HTMLInputElement>('#audio-glossary').element.value).toBe(text.glossary);
  expect(view.get('.audio-only-view .btn-primary').attributes('disabled')).toBeDefined();
  expect(view.text()).not.toContain('已导出');
  expect(invoke.mock.calls.every(([cmd]) =>
    ['runtime_probe', 'project_list', 'speaker_list', 'voice_draft_save', 'voice_draft_load'].includes(cmd))).toBe(true);
});

it('keeps both fields editable and prevents home and native close when persistence fails', async () => {
  await enter();
  failSave = true;
  await view.get('#audio-script').setValue('尚未写入');
  await view.get('#audio-glossary').setValue('PPT => P-P-T');
  await home();
  expect(view.text()).toContain('模拟磁盘写入失败');
  expect(view.get<HTMLTextAreaElement>('#audio-script').element.value).toBe('尚未写入');
  expect(view.get<HTMLInputElement>('#audio-glossary').element.value).toBe('PPT => P-P-T');
  const preventDefault = vi.fn();
  const close = onCloseRequested.mock.calls[0]![0];
  await close({ preventDefault });
  expect(preventDefault).toHaveBeenCalledOnce();
  await view.get('#audio-script').setValue('继续编辑');
  failSave = false;
  const event = new KeyboardEvent('keydown', { key: 's', ctrlKey: true, cancelable: true });
  window.dispatchEvent(event);
  await flushPromises();
  expect(event.defaultPrevented).toBe(true);
  expect(disk).toEqual({ script: '继续编辑', glossary: 'PPT => P-P-T' });
  await view.get('#audio-script').setValue('退出前最后一笔');
  await close({ preventDefault });
  expect(disk.script).toBe('退出前最后一笔');
  expect(preventDefault).toHaveBeenCalledOnce();
  await home();
  expect(view.find('#audio-script').exists()).toBe(false);
});
