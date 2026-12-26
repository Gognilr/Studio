export interface KaraokeSplit {
  spoken: string;
  current: string;
  remaining: string;
  spokenCount: number;
  progress: number;
}

const END_PUNCT_RE = /[。！？；.!?\n]/u;
const PAUSE_PUNCT_RE = /[，,、：:]/u;
const LIGHT_CHAR_RE = /[\s「」『』“”‘’（）()《》【】\[\]]/u;
const ALNUM_RE = /[A-Za-z0-9]/;

function charWeight(ch: string): number {
  if (END_PUNCT_RE.test(ch)) return 2.2;
  if (PAUSE_PUNCT_RE.test(ch)) return 1.3;
  if (LIGHT_CHAR_RE.test(ch)) return 0.15;
  if (ALNUM_RE.test(ch)) return 0.65;
  return 1.0;
}

function estimateSpeechWindow(peaks?: number[]): { leadRatio: number; tailRatio: number } {
  if (!peaks || peaks.length < 8) {
    return { leadRatio: 0, tailRatio: 0 };
  }
  const threshold = 0.12;
  const n = peaks.length;
  let firstActive = 0;
  while (firstActive < n && (peaks[firstActive] ?? 0) <= threshold) {
    firstActive += 1;
  }
  let lastActive = n - 1;
  while (lastActive > firstActive && (peaks[lastActive] ?? 0) <= threshold) {
    lastActive -= 1;
  }
  if (firstActive >= n) {
    return { leadRatio: 0, tailRatio: 0 };
  }
  const leadRatio = Math.min(0.15, firstActive / n);
  const tailRatio = Math.min(0.18, (n - 1 - lastActive) / n);
  if (leadRatio + tailRatio >= 0.8) {
    return { leadRatio: 0, tailRatio: 0 };
  }
  return { leadRatio, tailRatio };
}

/**
 * 根据当前语段播放进度与可选波形峰值，将字幕文本拆分为已读、当前字、未读三段，
 * 用于歌词式逐字高亮显示。
 */
export function computeKaraokeSplit(
  narration: string,
  localMs: number,
  durationMs: number,
  peaks?: number[],
): KaraokeSplit {
  if (!narration || localMs <= 0 || durationMs <= 0) {
    return {
      spoken: '',
      current: '',
      remaining: narration,
      spokenCount: 0,
      progress: 0,
    };
  }

  const chars = Array.from(narration);
  if (chars.length === 0) {
    return {
      spoken: '',
      current: '',
      remaining: '',
      spokenCount: 0,
      progress: 0,
    };
  }

  const rawProgress = Math.max(0, Math.min(1, localMs / durationMs));
  const { leadRatio, tailRatio } = estimateSpeechWindow(peaks);
  const activeSpan = Math.max(0.01, 1 - leadRatio - tailRatio);
  const speechProgress = Math.max(0, Math.min(1, (rawProgress - leadRatio) / activeSpan));

  if (speechProgress <= 0) {
    return {
      spoken: '',
      current: '',
      remaining: narration,
      spokenCount: 0,
      progress: 0,
    };
  }

  if (speechProgress >= 0.995) {
    return {
      spoken: narration,
      current: '',
      remaining: '',
      spokenCount: chars.length,
      progress: 1,
    };
  }

  const weights = chars.map(charWeight);
  const totalWeight = weights.reduce((acc, w) => acc + w, 0);
  if (totalWeight <= 0) {
    return {
      spoken: narration,
      current: '',
      remaining: '',
      spokenCount: chars.length,
      progress: 1,
    };
  }

  const target = speechProgress * totalWeight;
  let acc = 0;
  let idx = chars.length - 1;
  for (let i = 0; i < chars.length; i += 1) {
    acc += weights[i]!;
    if (acc >= target) {
      idx = i;
      break;
    }
  }

  return {
    spoken: chars.slice(0, idx).join(''),
    current: chars[idx] ?? '',
    remaining: chars.slice(idx + 1).join(''),
    spokenCount: idx + 1,
    progress: speechProgress,
  };
}
