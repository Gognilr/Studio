import { mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import { nextTick } from 'vue';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import PreviewPlayer from '../components/PreviewPlayer/PreviewPlayer.vue';
import { computeKaraokeSplit } from '../components/PreviewPlayer/karaokeSync';
import WaveRail from '../components/WaveRail/WaveRail.vue';
import ProductionView from '../views/ProductionView.vue';
import { extractWavPeaks, useEditorStore } from '../stores/editor';
import { useImportSessionStore } from '../stores/session';
import { useProductionStore } from '../stores/production';

function makeTestWavDataUrl(seconds = 2, rate = 8000): string {
  const frames = seconds * rate;
  const dataBytes = frames * 2;
  const bytes = new Uint8Array(44 + dataBytes);
  const view = new DataView(bytes.buffer);
  const writeStr = (offset: number, s: string) => bytes.set(new TextEncoder().encode(s), offset);
  writeStr(0, 'RIFF');
  view.setUint32(4, bytes.length - 8, true);
  writeStr(8, 'WAVEfmt ');
  view.setUint32(16, 16, true);
  view.setUint16(20, 1, true);
  view.setUint16(22, 1, true);
  view.setUint32(24, rate, true);
  view.setUint32(28, rate * 2, true);
  view.setUint16(32, 2, true);
  view.setUint16(34, 16, true);
  writeStr(36, 'data');
  view.setUint32(40, dataBytes, true);
  for (let i = 0; i < frames; i += 1) {
    // Modulate amplitude over time to verify non-flat peaks extraction
    const env = i % 8000 < 4000 ? 0.8 : 0.15;
    const sample = Math.round(Math.sin(i * 0.2) * 30000 * env);
    view.setInt16(44 + i * 2, sample, true);
  }
  const b64 = btoa(Array.from(bytes, (b) => String.fromCharCode(b)).join(''));
  return `data:audio/wav;base64,${b64}`;
}

describe('Waveform extraction, playback sync, WaveRail controls, and ProductionView interlock', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
  });

  it('extracts normalized non-empty peaks from 16-bit PCM WAV and populates unit.peaks', () => {
    const url = makeTestWavDataUrl(2, 8000);
    const peaks = extractWavPeaks(url, 2000);
    expect(peaks.length).toBeGreaterThanOrEqual(48);
    expect(peaks.every((p) => p >= 0.06 && p <= 1)).toBe(true);
    expect(Math.max(...peaks)).toBeCloseTo(1, 2);

    const editor = useEditorStore();
    editor.loadDefaultDemo();
    const u = editor.units[0]!;
    u.peaks = [];
    editor.setUnitAudio(u.id, url, 2000);
    expect(u.peaks.length).toBeGreaterThanOrEqual(48);
    expect(u.duration_ms).toBe(2000);
  });

  it('switches between current page and whole course and zooms 1x..8x in WaveRail', async () => {
    const editor = useEditorStore();
    editor.loadDefaultDemo();
    editor.selectPage(1);
    const wrapper = mount(WaveRail, {
      props: {
        units: editor.units,
        timeline: editor.timeline,
        totalDurationMs: editor.totalDurationMs,
        timeMs: editor.timeMs,
        selectedUnitId: editor.selectedUnitId,
        selectedPage: 1,
        defaultScope: 'page',
      },
    });
    expect(wrapper.get('.zoom-readout').text()).toBe('1x');
    const zoomIn = wrapper.findAll('.zoom-btn')[1]!;
    await zoomIn.trigger('click');
    expect(wrapper.get('.zoom-readout').text()).toBe('2x');
    await zoomIn.trigger('click');
    expect(wrapper.get('.zoom-readout').text()).toBe('4x');
    await zoomIn.trigger('click');
    expect(wrapper.get('.zoom-readout').text()).toBe('8x');
    expect((wrapper.get('.wave-inner').element as HTMLElement).style.width).toBe('800%');
    await wrapper.get('.zoom-fit').trigger('click');
    expect(wrapper.get('.zoom-readout').text()).toBe('1x');

    const pageEndBefore = wrapper.get('.wave-clock').text();
    await wrapper.findAll('.scope-btn')[1]!.trigger('click');
    const courseEndAfter = wrapper.get('.wave-clock').text();
    expect(courseEndAfter).not.toBe(pageEndBefore);
    wrapper.unmount();
  });

  it('syncs audio timeupdate to editor.timeMs and applies manual seek back to audio.currentTime', async () => {
    const session = useImportSessionStore();
    session.loadDemoDeck();
    const editor = useEditorStore();
    editor.loadDefaultDemo();
    const u = editor.units[0]!;
    const wav = makeTestWavDataUrl(4, 8000);
    editor.setUnitAudio(u.id, wav, 4000);
    editor.selectUnit(u.id);

    const wrapper = mount(PreviewPlayer, {
      props: {
        slide: session.slides[0]!,
        unit: u,
        mode: 'sample',
        isPlaying: false,
        playbackRate: 1,
        subtitleMode: 'soft_track',
        showSubtitles: true,
        annotations: [],
      },
    });
    const audioEl = wrapper.get('audio').element as HTMLAudioElement;
    vi.spyOn(audioEl, 'play').mockResolvedValue(undefined);
    vi.spyOn(audioEl, 'load').mockImplementation(() => {});
    Object.defineProperty(audioEl, 'readyState', { value: 4, configurable: true });
    Object.defineProperty(audioEl, 'duration', { value: 4, configurable: true });

    await wrapper.setProps({ isPlaying: true });
    await nextTick();
    audioEl.currentTime = 1.5;
    await wrapper.get('audio').trigger('timeupdate');
    expect(Math.round(editor.timeMs)).toBe(1500);

    editor.seekToMs(2600);
    await nextTick();
    expect(audioEl.currentTime).toBeCloseTo(2.6, 1);
    wrapper.unmount();
  });

  it('detects non-neutral tone conflicts in ProductionView and reverts them to authorized neutral voice', async () => {
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
    try {
      const session = useImportSessionStore();
      session.demoMode = false;
      session.speakers = [{
        id: 'spk-1',
        name: '预置女声',
        role: '讲师',
        authorized: true,
        referenceText: '参考句',
        noiseWarning: false,
        sampleDurationMs: 4000,
        grant:{scope:'delivery',keep_playback:true,expires_unix:null},speakerRev: 1,
      }];
      session.selectedSpeakerId = 'spk-1';

      const editor = useEditorStore();
      editor.loadStressFixture(3);
      editor.projectId = 'proj-1';
      editor.activeRevision = 1;
      editor.draftSeq = 1;
      for (const u of editor.units) u.reviewed = true;
      editor.units[2]!.reference = 'closing';

      const prod = useProductionStore();
      prod.resetForProject(false);

      const wrapper = mount(ProductionView);
      expect(wrapper.text()).toContain('closing');
      expect(wrapper.text()).toContain('stress-u-003');
      // First button remains the primary start button for contract compatibility
      expect(wrapper.get('button').text()).toBe('开始全课制作');

      await wrapper.get('.btn-fix-rose').trigger('click');
      await nextTick();
      expect(editor.units[2]!.reference).toBe('neutral');
      expect(wrapper.find('.conflict-bridge').exists()).toBe(false);
      wrapper.unmount();
    } finally {
      delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__;
    }
  });

  it('splits narration with weighted punctuation and silence trimming in karaokeSync', () => {
    const text = '你好，世界。欢迎学习！';
    expect(computeKaraokeSplit(text, 0, 5000)).toEqual({
      spoken: '',
      current: '',
      remaining: text,
      spokenCount: 0,
      progress: 0,
    });

    const mid = computeKaraokeSplit(text, 2500, 5000);
    expect(mid.spoken + mid.current + mid.remaining).toBe(text);
    expect(mid.spokenCount).toBeGreaterThan(0);
    expect(mid.spokenCount).toBeLessThan(Array.from(text).length);

    // Silence at both ends should keep progress at 0 while still inside leading silence
    const paddedPeaks = [
      0.02, 0.03, 0.04, 0.05, 0.05, 0.04, 0.03, 0.02,
      0.6, 0.7, 0.8, 0.7, 0.6, 0.8, 0.7, 0.6,
      0.02, 0.03, 0.04, 0.05,
    ];
    const inLead = computeKaraokeSplit(text, 500, 5000, paddedPeaks);
    expect(inLead.spokenCount).toBe(0);

    const end = computeKaraokeSplit(text, 5000, 5000);
    expect(end.spoken).toBe(text);
    expect(end.current).toBe('');
    expect(end.remaining).toBe('');
  });

  it('renders karaoke highlights in PreviewPlayer sample caption without line clamp and hides transport when requested', async () => {
    const session = useImportSessionStore();
    session.loadDemoDeck();
    const editor = useEditorStore();
    editor.loadDefaultDemo();
    const u = editor.units[0]!;
    u.narration = '这是一段足够长的字幕内容，用于验证播放时歌词式逐字高亮与可调高度显示，不再截断后续文字。'.repeat(2);
    const wav = makeTestWavDataUrl(4, 8000);
    editor.setUnitAudio(u.id, wav, 4000);
    editor.selectUnit(u.id);

    const wrapper = mount(PreviewPlayer, {
      props: {
        slide: session.slides[0]!,
        unit: u,
        mode: 'sample',
        isPlaying: false,
        playbackRate: 1,
        subtitleMode: 'soft_track',
        showSubtitles: true,
        annotations: [],
        hideTransport: true,
      },
    });

    expect(wrapper.find('.transport-bar').exists()).toBe(false);
    const caption = wrapper.get('.sample-caption');
    expect(caption.classes()).toContain('is-long');

    editor.setPlaybackTimeMs(2000);
    await nextTick();
    expect(wrapper.find('.karaoke-spoken').exists()).toBe(true);
    expect(wrapper.find('.karaoke-current').exists()).toBe(true);
    expect(wrapper.find('.karaoke-remaining').exists()).toBe(true);
    const combined =
      wrapper.get('.karaoke-spoken').text() +
      wrapper.get('.karaoke-current').text() +
      wrapper.get('.karaoke-remaining').text();
    expect(combined).toBe(u.narration);
    wrapper.unmount();
  });

  it('renders merged play/rate controls and lock hint in WaveRail when showTransport is enabled', async () => {
    const editor = useEditorStore();
    editor.loadDefaultDemo();
    const wrapper = mount(WaveRail, {
      props: {
        units: editor.units,
        timeline: editor.timeline,
        totalDurationMs: editor.totalDurationMs,
        timeMs: editor.timeMs,
        selectedUnitId: editor.selectedUnitId,
        selectedPage: 1,
        defaultScope: 'page',
        showTransport: true,
        canPlay: false,
        playbackRate: 1,
        transportHint: '请先点击上方「生成第 1 页试听」后再播放',
        transportHintTone: 'muted',
      },
    });

    expect(wrapper.get('.wave-play-btn').attributes('disabled')).toBeDefined();
    expect(wrapper.get('.wave-transport-hint').text()).toContain('生成第 1 页试听');

    await wrapper.setProps({ canPlay: true, transportHint: null });
    await wrapper.get('.wave-play-btn').trigger('click');
    expect(wrapper.emitted('togglePlay')).toHaveLength(1);

    const rateBtns = wrapper.findAll('.wave-rate-btn');
    await rateBtns[2]!.trigger('click');
    expect(wrapper.emitted('setRate')).toEqual([[1.25]]);
    wrapper.unmount();
  });

  it('renders ProductionView safely even if eventLog/startedAtMs/currentStageKey are undefined (stale HMR store)', () => {
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
    try {
      const editor = useEditorStore();
      editor.loadStressFixture(2);
      const prod = useProductionStore();
      prod.resetForProject(false);
      // 模拟热更新残留的旧 store 实例缺少新增字段
      (prod as unknown as Record<string, unknown>).eventLog = undefined;
      (prod as unknown as Record<string, unknown>).startedAtMs = undefined;
      (prod as unknown as Record<string, unknown>).currentStageKey = undefined;

      const wrapper = mount(ProductionView);
      expect(wrapper.get('.log-badge').text()).toBe('0');
      expect(wrapper.text()).toContain('实时事件流');
      wrapper.unmount();
    } finally {
      delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__;
    }
  });
});
