const finiteTime = value => Number.isFinite(Number(value)) && Number(value) >= 0;

export function parseLrc(text) {
  const rows = [];
  for (const line of String(text || "").split(/\r?\n/)) {
    const matches = [...line.matchAll(/\[(\d{1,2}):(\d{2})(?:[.:](\d{1,3}))?\]/g)];
    const lyric = line.replace(/\[[^\]]+\]/g, "").trim();
    if (!lyric) continue;
    for (const match of matches) {
      const fraction = match[3] ? Number("0." + match[3]) : 0;
      const start = Number(match[1]) * 60 + Number(match[2]) + fraction;
      if (Number(match[2]) >= 60 || !Number.isFinite(start)) continue;
      rows.push({ start, text: lyric });
    }
  }
  return rows.sort((a, b) => a.start - b.start);
}

export function normalizeLyrics(metadata = {}) {
  const tags = metadata?.tags && typeof metadata.tags === "object" ? metadata.tags : {};
  const source = metadata?.lyrics ?? tags.lyrics ?? {};
  const plainValue = metadata?.lyrics_plain ?? tags.lyrics_plain ?? (typeof source === "string" && !source.includes("[") ? source : source?.plain);
  const syncedValue = metadata?.lyrics_lrc ?? tags.lyrics_lrc ?? source?.synced ?? source?.lrc;
  const wordValue = metadata?.lyrics_word_timed ?? tags.lyrics_word_timed ?? source?.word_timed ?? source?.wordTimed;
  const plain = typeof plainValue === "string" ? plainValue : "";
  const synced = Array.isArray(syncedValue)
    ? syncedValue.filter(row => finiteTime(row?.start) && typeof row?.text === "string").map(row => ({ start: Number(row.start), text: row.text })).sort((a,b) => a.start-b.start)
    : typeof syncedValue === "string" ? parseLrc(syncedValue) : [];
  const wordLines = Array.isArray(wordValue) ? wordValue : wordValue?.lines;
  const words = Array.isArray(wordLines) ? wordLines.map(line => {
    const lineWords = Array.isArray(line?.words) ? line.words.filter(word => finiteTime(word?.start) && finiteTime(word?.end) && Number(word.end) > Number(word.start)).map(word => ({ start: Number(word.start), end: Number(word.end), text: String(word.text ?? word.word ?? "") })) : [];
    const text = typeof line?.text === "string" ? line.text : lineWords.map(word => word.text).join(" ");
    return { start: Number(line?.start ?? lineWords[0]?.start), end: Number(line?.end ?? lineWords.at(-1)?.end ?? Infinity), text, words: lineWords };
  }).filter(line => finiteTime(line.start) && line.text.trim()).sort((a,b) => a.start-b.start) : [];
  return { plain, synced, words };
}