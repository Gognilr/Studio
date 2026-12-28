import { defineStore } from 'pinia';
import { computed, ref, watch } from 'vue';
import { makeNativeSample, openNativeSample, type ProductionLock, type SampleRenderResult } from '../ipc/client';
import { usePreviewAudioStore } from './previewAudio';
import { useEditorStore } from './editor';
import { useImportSessionStore } from './session';

export const useNativeSampleStore = defineStore('nativeSample', () => {
  const editor = useEditorStore(), session = useImportSessionStore();
  const busy = ref(false), error = ref(''), result = ref<SampleRenderResult | null>(null);
  const lock = ref<ProductionLock | null>(null);
  const restoredMediaOnly = ref(false);
  const extras = ref<string[]>([]);
  const status = ref<'new'|'ready'|'stale'|'skipped'>('new');
  let epoch = 0;
  function setExtras(next: string[]) {
    const ids=editor.units.map(u=>u.id);
    if(new Set(next).size!==next.length || next.some(id=>!ids.includes(id))) return false;
    const ordered=ids.filter(id=>next.includes(id));
    if(JSON.stringify(ordered)===JSON.stringify(extras.value)) return true;
    const hadWork=!!result.value || busy.value || status.value==='stale';
    invalidate(); extras.value=ordered; status.value=hadWork?'stale':'new';
    return true;
  }
  function reset(){ invalidate(); extras.value=[]; status.value='new'; }
  function skip(){ invalidate(); status.value='skipped'; }
  function validOrder(list:string[],ids:string[]) {return list.every((id,i)=>ids.includes(id) && (!i || ids.indexOf(id)>ids.indexOf(list[i-1]!)));}
  const matching = computed(() => !!lock.value && !session.demoMode && !editor.hasUnsavedChanges &&
    !session.sourceMissing && (session.canSynthesizeVoice || restoredMediaOnly.value) && !editor.readOnly &&
    lock.value.project_id === editor.projectId && lock.value.base_revision === editor.activeRevision &&
    lock.value.draft_seq === editor.draftSeq);
  const eligible = computed(() => !session.demoMode && session.canProduceVoice &&
    !editor.readOnly && !session.sourceMissing && editor.units.length > 0 && editor.unreviewedCount === 0);
  function allowed(sample: SampleRenderResult) {
    const b=sample.playback;
    return !!b && b.purpose==='sample_playback' && typeof b.speaker_id==='string' && !!b.speaker_id &&
      Number.isSafeInteger(b.speaker_rev) && b.speaker_rev>0 && !session.blocksSamplePlayback(b.speaker_id,b.speaker_rev);
  }
  const playable = computed(() => matching.value && !!result.value && allowed(result.value));
  const playbackLock = computed(() => playable.value ? lock.value : null);
  function invalidate() {
    ++epoch;
    result.value = null;
    lock.value = null;
    restoredMediaOnly.value = false;
    busy.value = false;
    error.value = '';
  }
  watch(() => [editor.projectId, editor.activeRevision, editor.contentVersion], () => {
    const stale=!!result.value||busy.value; invalidate(); extras.value=[]; status.value=stale?'stale':'new';
  }, { flush: 'sync' });
  watch(()=>[session.selectedSpeakerId,session.selectedSpeaker?.speakerRev],()=>{if(lock.value||busy.value){invalidate();status.value='stale';}},{flush:'sync'});
  watch(()=>!!result.value && !allowed(result.value), denied=>{
    if(denied){invalidate();status.value='stale';}
  },{flush:'sync'});
  watch(matching, valid => { if (!valid && lock.value) invalidate(); }, { flush: 'sync' });

  async function prepare(extra: string[]) {
    if (!eligible.value || busy.value) return false;
    const ids = editor.units.map(unit => unit.id);
    if (new Set(extra).size !== extra.length || extra.some(id => !ids.includes(id))) return false;
    if(!setExtras(extra))return false;
    const ticket = ++epoch;
    result.value = lock.value = null;
    restoredMediaOnly.value = false;
    busy.value = true;
    error.value = '';
    try {
      const voice=usePreviewAudioStore();
      if(voice.isSynthesizing && !await voice.waitForRelease('代表片'))return false;
      if(ticket!==epoch || !eligible.value)return false;
      editor.isPlaying=false;
      if (editor.hasUnsavedChanges && !await editor.saveCurrentDraft()) throw Error('请先保存已核对的当前讲稿。');
      if (ticket !== epoch) return false;
      const requestLock = { project_id: editor.projectId, base_revision: editor.activeRevision, draft_seq: editor.draftSeq };
      if (!requestLock.project_id || !requestLock.base_revision || !requestLock.draft_seq || editor.hasUnsavedChanges) throw Error('尚无有效的本机项目保存回执。');
      lock.value = requestLock;
      const res = await makeNativeSample(requestLock, extra);
      if (ticket !== epoch || !matching.value) return false;
      if (!res.ok) throw Error(res.error.message);
      const sample = res.data;
      if (res.revision !== requestLock.base_revision || res.draft_seq !== requestLock.draft_seq ||
          !allowed(sample) || sample.playback?.speaker_id!==session.selectedSpeakerId ||
          sample.playback?.speaker_rev!==session.selectedSpeaker?.speakerRev || !sample.job_id || !Number.isSafeInteger(sample.duration_ms) || sample.duration_ms <= 0 ||
          !Array.isArray(sample.scene_ids) || !sample.scene_ids.length || new Set(sample.scene_ids).size !== sample.scene_ids.length ||
          sample.scene_ids[0]!==ids[0] || !validOrder(sample.scene_ids,ids) || (sample.extra_ids && JSON.stringify(sample.extra_ids)!==JSON.stringify(extras.value)) || extra.some(id => !sample.scene_ids.includes(id))) throw Error('未收到当前版本有效的代表片回执。');
      result.value = sample; status.value='ready';
      return true;
    } catch (e) {
      if (ticket === epoch) error.value = e instanceof Error ? e.message : '代表片制作未获得本机确认。';
      return false;
    } finally { if (ticket === epoch) busy.value = false; }
  }

  function restore(savedLock: ProductionLock, sample: SampleRenderResult): boolean {
    if (session.demoMode || editor.readOnly || session.sourceMissing || editor.unreviewedCount > 0 ||
        !editor.units.length || busy.value || editor.hasUnsavedChanges ||
        savedLock.project_id !== editor.projectId || savedLock.base_revision !== editor.activeRevision ||
        savedLock.draft_seq !== editor.draftSeq || !sample?.job_id || !allowed(sample) ||
        !Number.isSafeInteger(sample.duration_ms) || sample.duration_ms <= 0 ||
        !Array.isArray(sample.scene_ids) || !sample.scene_ids.length ||
        new Set(sample.scene_ids).size !== sample.scene_ids.length ||
        sample.scene_ids[0]!==editor.units[0]?.id || !validOrder(sample.scene_ids, editor.units.map(u=>u.id)) || (sample.extra_ids && (!Array.isArray(sample.extra_ids) || !validOrder(sample.extra_ids, sample.scene_ids)))) return false;
    invalidate();
    // This is only the server-verified existing media receipt from project_resume_media.
    // It never establishes a synthesis grant or permits generation of a new sample.
    restoredMediaOnly.value = true;
    extras.value=[...(sample.extra_ids??[])]; status.value='ready';
    lock.value = { ...savedLock };
    result.value = sample;
    return playable.value;
  }

  async function replay() {
    if (!playable.value || busy.value) return false;
    const ticket = epoch, requestLock = lock.value!, jobId = result.value!.job_id;
    busy.value = true;
    error.value = '';
    try {
      const res = await openNativeSample(requestLock, jobId);
      if (ticket !== epoch || !matching.value) return false;
      if (!res.ok) throw Error(res.error.message);
      if (res.revision !== requestLock.base_revision || res.draft_seq !== requestLock.draft_seq || res.data !== true)
        throw Error('本机播放器未确认重新打开代表片。');
      return true;
    } catch (e) {
      if (ticket === epoch) error.value = e instanceof Error ? e.message : '无法打开当前代表片。';
      return false;
    } finally { if (ticket === epoch) busy.value = false; }
  }
  return { busy, error, result, extras, setExtras, status, skip, reset, eligible, playable, playbackLock, prepare, replay, restore };
});
