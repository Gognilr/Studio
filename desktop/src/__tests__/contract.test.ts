import { beforeEach, describe, expect, it } from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import { useStudioStore } from '../stores/studio';
import { IPC_PROTOCOL_VERSION, type DraftCourse, type JobEvent } from '../ipc/types';

describe('M0 IPC & Domain Contract', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
  });

  it('preserves DraftCourse snake_case JSON roundtrip without losing fields', () => {
    const draft: DraftCourse = {
      schema_version: 1,
      title: '会议记录练习（虚构）',
      audience: '新员工',
      source_sha256: 'a'.repeat(64),
      page_count: 1,
      chapters: [{ id: 1, title: '让行动可跟进' }],
      core_items: [{ id: 'k1', page: 1, text: '记录谁做、何时完成' }],
      units: [
        {
          id: 'p0001_u001',
          page: 1,
          chapter: 1,
          kind: 'lecture',
          narration: '写清负责人和完成日期。',
          core_ids: ['k1'],
          reference: 'explanation',
          speed: 0.98,
          temperature: 0.85,
          pause_after_ms: 400,
          thinking_ms: 0,
          seed: 42,
          locked: false,
        },
      ],
      critical_phrases: ['负责人'],
      protected_terms: ['MCP'],
    };

    const parsed = JSON.parse(JSON.stringify(draft)) as DraftCourse;
    expect(parsed).toEqual(draft);
  });

  it('deduplicates, isolates revisions, and flags seq gaps on studio://job events', () => {
    const store = useStudioStore();
    const base: JobEvent = {
      v: IPC_PROTOCOL_VERSION,
      job_id: 'job-1',
      project_id: 'proj-1',
      revision: 2,
      seq: 1,
      stage: 'voice',
      status: 'running',
      unit_id: 'p0001_u001',
      done: 1,
      total: 3,
      event: 'unit_ready',
      at_ms: 1000,
    };

    expect(store.ingestJobEvent(base, 'proj-1', 2)).toBe(true);
    // Duplicate seq ignored
    expect(store.ingestJobEvent({ ...base, seq: 1 }, 'proj-1', 2)).toBe(false);
    // Stale revision event ignored
    expect(store.ingestJobEvent({ ...base, revision: 1, seq: 2 }, 'proj-1', 2)).toBe(false);
    // Cross-project event ignored
    expect(store.ingestJobEvent({ ...base, project_id: 'proj-other', seq: 2 }, 'proj-1', 2)).toBe(
      false
    );
    // Gap seq=4 accepted and flagged for recovery
    expect(store.ingestJobEvent({ ...base, seq: 4, done: 3 }, 'proj-1', 2)).toBe(true);
    expect(store.jobStreams['job-1']?.needsGapRecovery).toBe(true);
    expect(store.jobStreams['job-1']?.lastSeq).toBe(4);
  });
});
