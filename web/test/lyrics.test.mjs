import test from "node:test";
import assert from "node:assert/strict";
import { normalizeLyrics, parseLrc } from "../src/lyrics.js";

test("parses and sorts LRC timestamps", () => {
  assert.deepEqual(parseLrc("[00:02.50]Second\n[00:01.20]First"), [{ start: 1.2, text: "First" }, { start: 2.5, text: "Second" }]);
});
test("supports multiple timestamps on one line", () => {
  assert.deepEqual(parseLrc("[00:01.00][00:03.00]Repeat"), [{ start: 1, text: "Repeat" }, { start: 3, text: "Repeat" }]);
});
test("normalizes plain, synced and word-timed lyrics", () => {
  const value = normalizeLyrics({ lyrics: { plain: "Full song", synced: "[00:01.00]Line one", word_timed: { lines: [{ start: 1, end: 2, text: "Hi there", words: [{ start: 1, end: 1.4, text: "Hi" }, { start: 1.4, end: 2, text: "there" }] }] } } });
  assert.equal(value.plain, "Full song");
  assert.deepEqual(value.synced, [{ start: 1, text: "Line one" }]);
  assert.equal(value.words[0].words[1].text, "there");
});
test("accepts metadata aliases and sorted timestamp rows", () => {
  const value = normalizeLyrics({ lyrics_plain: "Plain", lyrics_lrc: [{ start: 2, text: "Later" }, { start: 1, text: "Earlier" }], lyrics_word_timed: [{ start: 0, text: "Word", words: [{ start: 0, end: 0.5, word: "Word" }] }] });
  assert.equal(value.plain, "Plain");
  assert.deepEqual(value.synced.map(row => row.text), ["Earlier", "Later"]);
  assert.equal(value.words[0].words[0].text, "Word");
});
test("rejects malformed timestamps and word ranges", () => {
  assert.deepEqual(parseLrc("[00:99.00]Bad\n[00:01.00]Good"), [{ start: 1, text: "Good" }]);
  const value = normalizeLyrics({ lyrics: { word_timed: { lines: [{ start: 0, text: "Line", words: [{ start: 1, end: 0, text: "bad" }] }] } } });
  assert.equal(value.words[0].words.length, 0);
});