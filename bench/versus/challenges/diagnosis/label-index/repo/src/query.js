import { keys } from './labels.js';

export function findPostings(postings, labels, mode) {
  if (mode !== 'any' && mode !== 'all') throw new RangeError('unknown query mode');
  const terms = keys(labels);
  if (!terms.length) return [];
  const sets = terms.map(term => postings.get(term));
  const matches = new Set(sets[0]);
  if (mode === 'any') {
    for (const set of sets.slice(1)) for (const id of set) matches.add(id);
  } else {
    for (const id of matches) if (!sets.every(set => set.has(id))) matches.delete(id);
  }
  return [...matches].sort();
}
