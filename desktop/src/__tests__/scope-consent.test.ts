import { flushPromises, mount, type VueWrapper } from '@vue/test-utils';
import { createPinia, disposePinia, setActivePinia, type Pinia } from 'pinia';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import App from '../App.vue';
import ScopePreview from '../views/ScopePreview.vue';
import ModelSettings from '../views/ModelSettings.vue';
import { scopeSha, type OutboundScopeRequest } from '../ipc/scope';
import { useImportSessionStore } from '../stores/session';

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/api/core', () => ({ invoke }));
const runtime = window as unknown as Record<string, unknown>;
const ok = (data: unknown) => ({ ok: true, data, revision: null, draft_seq: null });
const refused = { ok: false, error: { message: 'SYNTHETIC_IPC_ERROR' } };
const grant = async (req: OutboundScopeRequest) => ({
  preview_only: true, provider: req.provider, model: req.model, revoked: false,
  scope_sha: await scopeSha(req),
});

describe('Local range confirmation, never a dispatch', () => {
  let pinia: Pinia;
  let wrapper: VueWrapper | undefined;
  let session: ReturnType<typeof useImportSessionStore>;
  let authorize: (req: OutboundScopeRequest) => Promise<unknown>;
  let requests: OutboundScopeRequest[];
  let resolvePending: (response: unknown) => void;
  beforeEach(() => {
    runtime.__TAURI_INTERNALS__ = {};
    vi.stubGlobal('fetch', vi.fn(() => { throw new Error('Network forbidden'); }));
    pinia = createPinia();
    setActivePinia(pinia);
    session = useImportSessionStore();
    requests = [];
    authorize = async (req) => ok(await grant(req));
    invoke.mockReset().mockImplementation((cmd, args) => {
      if (cmd === 'runtime_probe') return ok({ os: 'win', arch: 'test', read_only_store: false });
      if (cmd === 'project_list') return ok([]);
      if (cmd === 'model_authorize_scope') {
        requests.push(args.req.body);
        return authorize(args.req.body);
      }
      throw new Error('Unexpected IPC ' + cmd);
    });
  });
  afterEach(() => {
    wrapper?.unmount();
    wrapper = undefined;
    disposePinia(pinia);
    delete runtime.__TAURI_INTERNALS__;
    expect(fetch).not.toHaveBeenCalled();
    vi.unstubAllGlobals();
  });
  function demo() {
    session.loadDemoDeck();
    session.setScriptSource('deepseek');
  }
  function hold() {
    authorize = () => new Promise((resolve) => { resolvePending = resolve; });
  }
  it('opens the actual intake and settings, keeps a refused preview open, then confirms without sending', async () => {
    wrapper = mount(App, { attachTo: document.body, global: { plugins: [pinia] } });
    await flushPromises();
    await wrapper.get('.hero-actions .btn-secondary').trigger('click');
    await wrapper.get('#intake-source').setValue('deepseek');
    await wrapper.get('.primary-cta').trigger('click');
    expect(wrapper.find('#scope-preview-title').exists()).toBe(true);
    await wrapper.get('[aria-label="第 1 页文字及备注"]').setValue(false);
    expect(wrapper.get('[aria-label="第 1 页图片"]').attributes('disabled')).toBeDefined();
    const button = () => wrapper!.get('.modal-footer .btn-primary');
    hold();
    await button().trigger('click');
    await vi.waitFor(() => expect(requests).toHaveLength(1));
    expect(button().attributes('disabled')).toBeDefined();
    expect(requests[0]?.pages[0]?.text_sha256).toBeNull();
    expect(session.requiresCloudAuth).toBe(true);
    expect(session.authorizedProvider).toBeNull();
    expect(session.sendRecords).toHaveLength(0);
    resolvePending(refused);
    await flushPromises();
    expect(wrapper.get('.modal-body [role=alert]').text()).toContain('没有发送');
    expect(wrapper.text()).not.toContain('SYNTHETIC_IPC_ERROR');
    expect(session.lastScopeSha).toBeNull();
    expect(session.requiresCloudAuth).toBe(true);
    authorize = async (req) => ok(await grant(req));
    await button().trigger('click');
    await vi.waitFor(() => expect(wrapper!.find('#scope-preview-title').exists()).toBe(false));
    expect(wrapper.get('.cloud-gate').text()).toContain('已在本机确认范围');
    expect(wrapper.get('.cloud-gate').text()).not.toContain('已发送');
    expect(session.sendRecords).toHaveLength(0);
    await wrapper.get('.cloud-actions .btn-ghost').trigger('click');
    expect(wrapper.get('.settings-stack').text()).toContain('外发记录（0）');
    await wrapper.get('#ms-model').setValue('new-model');
    expect(session.requiresCloudAuth).toBe(true);
    expect(session.lastScopeSha).toBeNull();
    await wrapper.get('#ms-budget').setValue('');
    await wrapper.get('.modal-footer .btn-primary').trigger('click');
    await wrapper.get('.primary-cta').trigger('click');
    expect(button().attributes('disabled')).toBeDefined();
    expect(wrapper.get('.modal-body [role=alert]').text()).toContain('预算');
    expect(requests).toHaveLength(2);
  });

  it('rejects bad grant identities, wrong hashes, revocation, stale contracts, and thrown IPC errors', async () => {
    demo();
    for (const mismatch of [{ scope_sha: '0'.repeat(64) }, { revoked: true }, { provider: 'local_notes' },
      { model: 'other' }, { preview_only: undefined }]) {
      authorize = async (req) => ok({ ...await grant(req), ...mismatch });
      expect(await session.authorizeCurrentScope()).toBe(false);
      expect(session.requiresCloudAuth).toBe(true);
      expect(session.lastScopeSha).toBeNull();
    }
    authorize = async () => { throw new Error('SYNTHETIC_IPC_ERROR'); };
    expect(await session.authorizeCurrentScope()).toBe(false);
    expect(session.scopeError).not.toContain('SYNTHETIC_IPC_ERROR');
    expect(session.scopePending).toBe(false);
    expect(session.sendRecords).toHaveLength(0);
  });

  it('ignores old A-B-A successes, delayed failures, double clicks, cancelled and reset previews', async () => {
    demo();
    hold();
    const stale = session.authorizeCurrentScope();
    expect(await session.authorizeCurrentScope()).toBe(false);
    await vi.waitFor(() => expect(requests).toHaveLength(1));
    const model = session.modelName;
    session.modelName = 'B';
    session.modelName = model;
    resolvePending(ok(await grant(requests[0]!)));
    expect(await stale).toBe(false);
    expect(session.lastScopeSha).toBeNull();
    const delayedFailure = session.authorizeCurrentScope();
    await vi.waitFor(() => expect(requests).toHaveLength(2));
    session.modelBaseUrl = 'https://model.example/v2';
    authorize = async (req) => ok(await grant(req));
    expect(await session.authorizeCurrentScope()).toBe(true);
    resolvePending(refused);
    expect(await delayedFailure).toBe(false);
    expect(session.requiresCloudAuth).toBe(false);
    expect(session.scopeError).toBeNull();
    hold();
    wrapper = mount(ScopePreview, { props: { triggerEl: null } });
    await wrapper.get('.modal-footer .btn-primary').trigger('click');
    await vi.waitFor(() => expect(requests).toHaveLength(4));
    await wrapper.get('.modal-footer .btn-secondary').trigger('click');
    resolvePending(ok(await grant(requests[3]!)));
    await flushPromises();
    expect(wrapper.emitted('authorized')).toBeUndefined();
    expect(session.requiresCloudAuth).toBe(true);
    const priorProject = session.authorizeCurrentScope();
    await vi.waitFor(() => expect(requests).toHaveLength(5));
    demo();
    resolvePending(ok(await grant(requests[4]!)));
    expect(await priorProject).toBe(false);
    session.authorizedProvider = 'deepseek';
    session.lastScopeSha = (await grant(requests[4]!)).scope_sha;
    expect(session.requiresCloudAuth).toBe(true);
    expect(session.sendRecords).toHaveLength(0);
  });

  it('binds only selected bytes and context, invalidating on changes even at the same provider', async () => {
    demo();
    session.demoMode = false;
    session.deckSha256 = 'a'.repeat(64);
    session.slides[0]!.imageDataUrl = 'data:image/png;base64,YWJj';
    session.pageScopes[0]!.includeImage = true;
    session.pageScopes[1]!.includeText = false;
    session.slides[1]!.sourceNotes = 'EXCLUDED_CANARY';
    session.glossaryTerms = 'PRIVATE_GLOSSARY';
    session.slides[0]!.sourceNotes = 'SELECTED_CANARY';
    expect(await session.authorizeCurrentScope()).toBe(true);
    const first = requests[0]!;
    expect(first.source_sha256).toBe(session.deckSha256);
    expect(first.pages[0]?.image_sha256).toBe('ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad');
    expect(first.pages[1]).toMatchObject({ include_text: false, include_image: false, text_sha256: null, image_sha256: null });
    expect(JSON.stringify(first)).not.toMatch(/CANARY|PRIVATE_GLOSSARY|data:image/);
    session.slides[1]!.sourceNotes = 'STILL_EXCLUDED';
    expect(session.requiresCloudAuth).toBe(false);
    for (const mutate of [
      () => { session.modelBaseUrl = 'https://model.example/v1'; },
      () => { session.modelBaseUrl = 'https://model.example/v2'; },
      () => { session.modelName = 'model-2'; },
      () => { session.deckSha256 = 'b'.repeat(64); },
      () => { session.slides[0]!.sourceNotes = 'revised'; },
      () => { session.slides[0]!.imageDataUrl = 'data:image/png;base64,ZA=='; },
      () => { session.pageScopes[0]!.includeImage = false; },
      () => { session.pageScopes[0]!.includeText = false; },
      () => { session.glossaryTerms = 'revised'; },
      () => { session.extraRequirements = 'new context'; },
      () => { session.audience = 'other'; },
      () => { session.teachingStyle = 'concise'; },
      () => { session.maxCalls = 3; },
      () => { session.budgetUsd = 0.29; },
    ]) {
      const old = session.lastScopeSha;
      mutate();
      expect(session.lastScopeSha).toBeNull();
      expect(session.requiresCloudAuth).toBe(true);
      expect(await session.authorizeCurrentScope()).toBe(true);
      expect(session.lastScopeSha).not.toBe(old);
    }
    session.setOfflineMode(true);
    expect(session.lastScopeSha).toBeNull();
    const count = requests.length;
    expect(await session.authorizeCurrentScope()).toBe(false);
    expect(requests).toHaveLength(count);
    expect(session.sendRecords).toHaveLength(0);
  });

  it('never confirms missing sources, empty selections, malformed URLs or missing images', async () => {
    for (const mutate of [
      () => { session.sourceMissing = true; },
      () => { session.readOnly = true; },
      () => { session.deckSha256 = ''; },
      () => { session.modelBaseUrl = 'https://m:1@other.example'; },
      () => { session.modelBaseUrl = 'https://model.example/?token=CANARY'; },
      () => { session.maxCalls = 1.5; },
      () => { session.pageScopes.forEach((p) => { p.includeText = p.includeImage = false; }); },
      () => { session.pageScopes[0]!.includeImage = true; },
    ]) {
      demo();
      session.maxCalls = 20;
      mutate();
      expect(await session.authorizeCurrentScope()).toBe(false);
      expect(session.requiresCloudAuth).toBe(true);
    }
    expect(requests).toHaveLength(0);
  });

  it('does not claim a key, a connection, or scope approval on a stale endpoint response', async () => {
    demo();
    expect(await session.authorizeCurrentScope()).toBe(true);
    wrapper = mount(ModelSettings, { props: { triggerEl: null } });
    invoke.mockImplementationOnce(() => new Promise((resolve) => { resolvePending = resolve; }));
    const input = wrapper.get<HTMLInputElement>('#ms-key');
    await input.setValue('LOCAL_SYNTHETIC_ONLY');
    await wrapper.get('.key-row button').trigger('click');
    expect(input.element.value).toBe('');
    expect(session.hasApiKey).toBe(false);
    expect(session.requiresCloudAuth).toBe(true);
    await wrapper.get('#ms-url').setValue('https://new.example/v2');
    resolvePending(ok({ profile_id: 'deepseek', bound_host: 'api.deepseek.com' }));
    await flushPromises();
    expect(session.hasApiKey).toBe(false);
    expect(session.maskedKeyHint).toBe('未配置');
    invoke.mockRejectedValueOnce(new Error('LOCAL_SYNTHETIC_ONLY'));
    expect(await session.replaceApiKey('LOCAL_SYNTHETIC_ONLY')).toBe(false);
    expect(session.hasApiKey).toBe(false);
    expect(wrapper.text()).not.toContain('LOCAL_SYNTHETIC_ONLY');
    expect(JSON.stringify(session.$state)).not.toContain('LOCAL_SYNTHETIC_ONLY');
    expect(session.sendRecords).toHaveLength(0);
  });

  it('keeps the Rust/WebView digest stable for identical scope metadata', async () => {
    const request = {
      source_sha256: 'a'.repeat(64), provider: 'deepseek', base_url: 'https://model.example:444/v1',
      model: '模型-A', task: 'course_draft', context_sha256: 'b'.repeat(64),
      pages: [
        { page: 1, include_text: true, include_image: false, text_sha256: 'c'.repeat(64), image_sha256: null },
        { page: 2, include_text: false, include_image: false, text_sha256: null, image_sha256: null },
      ],
      max_calls: 2, max_retries: 1, budget_usd_cents: 200,
    };
    expect(await scopeSha(request)).toBe('2d9e6111830e5d43a0bbaf032cb85d742404872e1de5678079505c3ca66d0b62');
  });
});
