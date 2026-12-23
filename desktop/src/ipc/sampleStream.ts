import { fetchSampleStreamInfo, readSampleStreamChunk, type ProductionLock, type SampleRenderResult, type SampleStreamInfo } from './client';

export const SAMPLE_STREAM_CAP = 96 * 1024 * 1024;
export const SAMPLE_CHUNK_SIZE = 512 * 1024;

/** Read only bytes granted for the matching sample. Never use a path supplied by web content. */
export async function loadSampleStream(lock: ProductionLock, receipt: SampleRenderResult,
  current: () => boolean, progress: (loaded: number, total: number) => void): Promise<{info: SampleStreamInfo; blob: Blob} | null> {
  if (!current()) return null;
  const reply = await fetchSampleStreamInfo(lock, receipt.job_id);
  if (!current()) return null;
  if (!reply.ok) throw Error(reply.error.message);
  const info = reply.data;
  if (reply.revision !== lock.base_revision || reply.draft_seq !== lock.draft_seq || info.job_id !== receipt.job_id ||
      !Number.isSafeInteger(info.bytes) || info.bytes <= 0 ||
      !Number.isSafeInteger(info.duration_ms) || info.duration_ms <= 0 || Math.abs(info.duration_ms - receipt.duration_ms) > 1000 ||
      typeof info.sha256 !== 'string' || !/^[a-f0-9]{64}$/i.test(info.sha256)) throw Error('未取得当前代表片的有效媒体回执。');
  if (info.bytes > SAMPLE_STREAM_CAP) throw Error('代表片超过 96 MiB，使用系统播放器完整播放。');
  if (!Array.isArray(info.cues) || !info.cues.length || info.cues.length > 65536 ||
      !Array.isArray(info.peaks) || !info.peaks.length || info.peaks.length > 8192 ||
      info.peaks.some(v => !Number.isFinite(v) || v < 0 || v > 1)) throw Error('代表片缺少有效字幕或实际音频波形。');
  let lastEnd = 0;
  const scenes: string[] = [];
  for (const cue of info.cues) {
    if (!receipt.scene_ids.includes(cue.scene_id) || typeof cue.text !== 'string' || !cue.text.trim() ||
        !Number.isSafeInteger(cue.start_ms) || !Number.isSafeInteger(cue.end_ms) ||
        cue.start_ms < lastEnd || cue.end_ms <= cue.start_ms || cue.end_ms > info.duration_ms + 100) throw Error('代表片字幕时间或语段清单不一致。');
    if (scenes.at(-1) !== cue.scene_id) scenes.push(cue.scene_id);
    lastEnd = cue.end_ms;
  }
  if (JSON.stringify(scenes) !== JSON.stringify(receipt.scene_ids)) throw Error('代表片字幕语段覆盖不完整。');
  if (!globalThis.crypto?.subtle || typeof globalThis.atob !== 'function') throw Error('当前环境不支持安全的媒体字节校验，请使用系统播放器。');
  const bytes = new Uint8Array(info.bytes);
  for (let offset = 0; offset < bytes.length; offset += SAMPLE_CHUNK_SIZE) {
    if (!current()) return null;
    const chunk = await readSampleStreamChunk(lock, receipt.job_id, offset);
    if (!current()) return null;
    if (!chunk.ok) throw Error(chunk.error.message);
    const data = chunk.data, expected = Math.min(SAMPLE_CHUNK_SIZE, bytes.length - offset);
    const encoded = data.bytes_base64;
    if (chunk.revision !== lock.base_revision || chunk.draft_seq !== lock.draft_seq || data.job_id !== receipt.job_id ||
        data.offset !== offset || typeof encoded !== 'string' || encoded.length !== Math.ceil(expected / 3) * 4 ||
        !/^[A-Za-z0-9+/]+={0,2}$/.test(encoded)) throw Error('代表片媒体块回执缺失、过期或长度不一致。');
    const decoded = atob(encoded);
    if (decoded.length !== expected) throw Error('代表片媒体块实际长度不一致。');
    for (let i = 0; i < decoded.length; i++) bytes[offset + i] = decoded.charCodeAt(i);
    progress(offset + expected, bytes.length);
  }
  const digest = Array.from(new Uint8Array(await crypto.subtle.digest('SHA-256', bytes)), b => b.toString(16).padStart(2,'0')).join('');
  if (!current()) return null;
  if (digest !== info.sha256.toLowerCase()) throw Error('代表片媒体内容校验失败，不能在本机内嵌播放。');
  return { info, blob: new Blob([bytes], {type:'video/mp4'}) };
}
