import { describe, it, expect, beforeEach } from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import { mount } from '@vue/test-utils';
import StartView from '../views/StartView.vue';
import ModelSettings from '../views/ModelSettings.vue';
import LessonDesk from '../views/LessonDesk.vue';
import ProductionView from '../views/ProductionView.vue';
import ReviewView from '../views/ReviewView.vue';
import { useImportSessionStore } from '../stores/session';
import { useEditorStore } from '../stores/editor';
import { useProductionStore } from '../stores/production';
import type { ProjectSummary } from '../ipc/types';

function makeProject(i: number): ProjectSummary {
  return {
    id: `proj-${i}`,
    title: `超长课程名称测试_第${i}期工业安全巡检与应急演练规范手册`,
    root_ref: `ref-${i}`,
    source_sha: `sha-${i}`,
    active_rev: 1,
    last_good_rev: null,
    last_step: 'script',
    last_unit: 'u-02',
    updated_at: '2026-12-14T10:00:00Z',
    archived_at: null,
  };
}

describe('M1 Interactive Flows (ZK-05 to ZK-08)', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
  });

  it('ZK-05: StartView hides ResumeList when empty, scales to 100 projects, and shows read-only banner', () => {
    const empty = mount(StartView, {
      props: { projects: [], readOnlyStore: true, lastError: null },
    });
    expect(empty.find('.resume-section').exists()).toBe(false);
    expect(empty.text()).toContain('只读工程保护已启用');

    const many = Array.from({ length: 100 }, (_, i) => makeProject(i + 1));
    const full = mount(StartView, {
      props: { projects: many, readOnlyStore: false, lastError: null },
    });
    expect(full.findAll('.resume-row')).toHaveLength(100);
    expect(full.find('.resume-search').exists()).toBe(true);
  });

  it('ZK-06: switching provider clears cloud authorization, offline hides cloud fields, Esc restores focus', async () => {
    const session = useImportSessionStore();
    session.loadDemoDeck();

    // New user without key can use local notes directly
    expect(session.scriptSource).toBe('local_notes');
    expect(session.requiresCloudAuth).toBe(false);
    expect(session.canSynthesizeVoice).toBe(false);

    // Switching to deepseek does not auto-send and requires scope authorization
    session.setScriptSource('deepseek');
    expect(session.requiresCloudAuth).toBe(true);
    expect(session.sendRecords).toHaveLength(0);

    expect(await session.authorizeCurrentScope()).toBe(true);
    expect(session.requiresCloudAuth).toBe(false);
    expect(session.sendRecords).toHaveLength(0); // Local confirmation is not a dispatch.
    expect(session.lastScopeSha).toMatch(/^[0-9a-f]{64}$/);

    // Switching provider again immediately revokes prior authorization
    session.setScriptSource('openai_compatible');
    expect(session.requiresCloudAuth).toBe(true);

    // Offline mode hides cloud URL/Key inputs and restores focus on Esc
    const trigger = document.createElement('button');
    document.body.appendChild(trigger);
    trigger.focus();

    const wrapper = mount(ModelSettings, {
      props: { triggerEl: trigger },
      attachTo: document.body,
    });

    expect(wrapper.find('#ms-url').exists()).toBe(true);
    session.setOfflineMode(true);
    await wrapper.vm.$nextTick();
    expect(wrapper.find('#ms-url').exists()).toBe(false);

    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));
    expect(wrapper.emitted('close')).toBeTruthy();
    expect(document.activeElement).toBe(trigger);

    wrapper.unmount();
    trigger.remove();
  });

  it('ZK-07: bidirectional timeline sync, Space/Arrow isolation during typing, and 155-unit windowing', async () => {
    const session = useImportSessionStore();
    session.loadDemoDeck();
    const editor = useEditorStore();
    editor.loadDefaultDemo();

    // Real unit durations (never fixed 8000ms)
    expect(editor.units[0]?.duration_ms).not.toBe(8000);

    // Clicking unit syncs page & timeMs; seeking reverse-syncs unit & page
    editor.selectUnit('u-05');
    expect(editor.selectedPage).toBe(4);
    const u5Start = editor.timeMs;
    expect(u5Start).toBeGreaterThan(0);

    editor.seekToMs(100);
    expect(editor.selectedUnitId).toBe('u-01');
    expect(editor.selectedPage).toBe(1);

    // Narration vs TTS separation, undo, and conflict preservation
    const origText = editor.units[0]!.narration;
    editor.updateUnitNarration('u-01', '修改后的开场白');
    editor.updateUnitTtsInput('u-01', '修改后的开场白读音');
    expect(editor.units[0]!.tts_input).toBe('修改后的开场白读音');
    editor.undoLastEdit();
    expect(editor.units[0]!.tts_input).toBeUndefined();
    editor.undoLastEdit();
    expect(editor.units[0]!.narration).toBe(origText);

    editor.simulateRevisionConflict('u-01');
    expect(editor.saveState).toBe('conflict');
    expect(editor.conflictLocalDraft?.unitId).toBe('u-01');
    editor.resolveConflictKeepLocal();
    expect(editor.saveState).toBe('dirty'); // Acknowledging a conflict is NOT a save receipt.
    expect(editor.units[0]!.narration).toBe(origText);
    expect(editor.saveMessage).toContain('不落盘');

    // Neither typing nor a global shortcut may invoke a default OS/browser voice.
    const desk = mount(LessonDesk, {
      props: { mode: 'script' },
      attachTo: document.body,
    });
    const textarea = desk.find('textarea.cue-textarea').element as HTMLTextAreaElement;
    textarea.focus();
    textarea.dispatchEvent(new KeyboardEvent('keydown', { code: 'Space', bubbles: true }));
    expect(editor.isPlaying).toBe(false);

    window.dispatchEvent(new KeyboardEvent('keydown', { code: 'Space' }));
    expect(editor.isPlaying).toBe(false);
    desk.unmount();

    // 155-unit stress fixture renders windowed subset cleanly
    editor.loadStressFixture(155);
    expect(editor.units).toHaveLength(155);
    const stressDesk = mount(LessonDesk, { props: { mode: 'script' } });
    expect(stressDesk.findAll('.cue-card').length).toBeLessThan(40);
    stressDesk.unmount();
  });

  it('ZK-08: indeterminate progress, interruption recovery, hard-failure block, and stale report invalidation', async () => {
    const prod = useProductionStore();

    useImportSessionStore().loadDemoDeck();
    prod.resetForProject(true);
    // Unknown total never fabricates a percentage
    prod.startSimulation({ unknownTotal: true });
    const prodView = mount(ProductionView);
    expect(prodView.text()).toContain('不定进度');
    expect(prodView.find('.progress-indeterminate').exists()).toBe(true);

    // Safe pause & interruption recovery
    prod.requestSafePause();
    expect(prod.currentStage).toContain('本段完成后暂停');
    prod.finishSafePause();
    expect(prod.state).toBe('paused');
    prod.simulateInterruption();
    expect(prod.state).toBe('interrupted');
    expect(prod.failures.length).toBe(1);
    prod.resumeProduction();
    expect(prod.state).toBe('running');
    prodView.unmount();

    prod.startSimulation();
    while (prod.state === 'running') prod.advanceSimulatedStep();
    // Review hard failure cannot be bypassed with confirmed_ok
    const reviewView = mount(ReviewView);
    expect(prod.canPreviewDemo).toBe(false);
    const hardIssue = prod.issues.find((i) => i.hardFailure)!;
    prod.confirmOriginal(hardIssue.id);
    expect(hardIssue.resolved).toBe(false);

    // The actual repair button navigates but cannot sign away a blocker.
    await reviewView.find('.issue-card.blocking .btn-secondary').trigger('click');
    expect(reviewView.emitted('jumpToScriptUnit')).toBeTruthy();
    expect(hardIssue.resolved).toBe(false);
    for (const sc of prod.scenes) prod.toggleSceneReviewed(sc.id);
    expect(prod.canPreviewDemo).toBe(false);
    expect(prod.reviewedSceneCount).toBe(0);
    expect(reviewView.text()).toContain('待复检');
    await reviewView.find('.review-header-actions .btn-secondary').trigger('click');
    expect(prod.unresolvedBlockingCount).toBe(0);
    expect(prod.canPreviewDemo).toBe(false);
    for (const sc of prod.scenes) {
      if (!sc.reviewed) prod.toggleSceneReviewed(sc.id);
    }
    expect(prod.canPreviewDemo).toBe(true);

    // Stale report invalidation re-blocks export
    prod.requestRepair('iss-audio-1', 'redub');
    prod.confirmOriginal('iss-audio-1');
    expect(prod.issues.find((i) => i.id === 'iss-audio-1')?.resolved).toBe(false);
    expect(prod.canPreviewDemo).toBe(false);
    prod.simulateRepairAndRecheck();
    prod.simulateStaleReportInvalidation();
    expect(prod.staleReportInvalidated).toBe(true);
    expect(prod.canPreviewDemo).toBe(false);
    reviewView.unmount();
  });
});
