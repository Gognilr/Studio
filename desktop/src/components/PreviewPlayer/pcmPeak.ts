// Maximum absolute signed PCM16 sample over this clip (fraction of full scale).
// This is a source measurement, not output volume, a spectrum or a quality verdict.
export function wavPeak(source?: string | null): number | null {
  const prefix = 'data:audio/wav;base64,';
  if (!source?.startsWith(prefix)) return null;
  let bytes: string;
  try { bytes = atob(source.slice(prefix.length)); } catch { return null; }
  const u16 = (i: number) => bytes.charCodeAt(i) + 256 * bytes.charCodeAt(i + 1);
  const u32 = (i: number) => u16(i) + 65536 * u16(i + 2);
  if (bytes.slice(0,4) !== 'RIFF' || bytes.slice(8,12) !== 'WAVE' || u32(4) + 8 !== bytes.length) return null;
  let align = 0, dataOffset = 0, dataBytes = 0, i = 12;
  while (i + 8 <= bytes.length) {
    const id = bytes.slice(i,i+4), size = u32(i+4), start = i+8;
    i = start + size + size % 2;
    if (i > bytes.length) return null;
    if (id === 'fmt ') {
      if (align || size < 16 || u16(start) !== 1 || u16(start+14) !== 16) return null;
      align = 2 * u16(start+2);
      if (!align || u16(start+12) !== align || !u32(start+4) || u32(start+8) !== align*u32(start+4)) return null;
    } else if (id === 'data') {
      if (!align || dataOffset || !size || size % align) return null;
      dataOffset = start; dataBytes = size;
    }
  }
  if (i !== bytes.length || !dataOffset) return null;
  let peak = 0;
  for (let j=dataOffset;j<dataOffset+dataBytes;j+=2) {
    const sample = u16(j);
    peak = Math.max(peak, sample >= 32768 ? 65536 - sample : sample);
  }
  return peak / 32768;
}
