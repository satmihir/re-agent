import { test } from 'node:test';
import assert from 'node:assert/strict';
import { LabelIndex } from '../src/catalog.js';

const datasets = [
  { name: 'one shared label', docs: [['a', ['news']], ['b', ['news']], ['c', ['sports']]] },
  { name: 'two shared labels', docs: [['a', ['news', 'sports']], ['b', ['news']], ['c', ['sports']]] },
  { name: 'duplicate labels', docs: [['a', ['news', 'news']], ['b', ['news', 'sports']], ['c', []]] },
  { name: 'empty and missing labels', docs: [['a', ['news', '']], ['b', ['sports']], ['c', [' ']]] },
];
const queries = [
  { name: 'single news', terms: ['news'] },
  { name: 'single sports', terms: ['sports'] },
  { name: 'mixed', terms: ['news', 'sports'] },
  { name: 'missing with news', terms: ['unknown', 'news'] },
  { name: 'duplicates', terms: ['news', 'news'] },
  { name: 'empty', terms: [] },
  { name: 'blank', terms: [' ', ''] },
  { name: 'case and whitespace', terms: [' NEWS ', 'sports'] },
];
const normalize = s => s.trim().normalize('NFC').toLowerCase();

for (const data of datasets) {
  for (const query of queries) {
    for (const mode of ['any', 'all']) {
      test(`${data.name}: ${mode} ${query.name}`, () => {
        const index = new LabelIndex();
        for (const [id, labels] of data.docs) index.put(id, labels);
        const terms = [...new Set(query.terms.map(normalize).filter(Boolean))];
        const expected = data.docs.filter(([, labels]) => {
          const values = labels.map(normalize).filter(Boolean);
          return terms.length && (mode === 'any'
            ? terms.some(term => values.includes(term))
            : terms.every(term => values.includes(term)));
        }).map(([id]) => id).sort();
        assert.deepEqual(index.find(query.terms, mode), expected);
      });
    }
  }
}
