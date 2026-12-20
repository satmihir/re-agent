import { normalizeLabel } from './labels.js';

// The desk search syntax is a whitespace-separated conjunction. Double quotes
// group words, a leading minus excludes a term, and label: and owner: select a
// field. Bare terms search the title; matching ignores case.
export function parseQuery(query = '') {
  if (typeof query !== 'string') throw new Error('invalid query');
  const parts = query.match(/(?:[^\s"]|"[^"]*")+/g) ?? [];
  if ((query.match(/"/g) ?? []).length % 2) throw new Error('unclosed quote');
  return parts.map(part => {
    const exclude = part.startsWith('-');
    if (exclude) part = part.slice(1);
    const colon = part.indexOf(':');
    const field = colon < 0 ? 'title' : part.slice(0, colon).toLowerCase();
    let value = colon < 0 ? part : part.slice(colon + 1);
    if (!['title','label','owner','status'].includes(field)) throw new Error('unknown query field');
    if (value.startsWith('"') && value.endsWith('"')) value = value.slice(1, -1);
    value = value.trim().toLowerCase();
    if (!value) throw new Error('empty query term');
    return {field, value, exclude};
  });
}

export function matchesQuery(task, query) {
  const terms = Array.isArray(query) ? query : parseQuery(query);
  return terms.every(({field, value, exclude}) => {
    let found;
    if (field === 'label') found = task.labels.includes(normalizeLabel(value));
    else if (field === 'owner') found = task.owner.toLowerCase() === value;
    else if (field === 'status') found = task.status === value;
    else found = task.title.toLowerCase().includes(value);
    return exclude ? found : found;
  });
}

export function search(tasks, query) {
  const terms = parseQuery(query);
  return tasks.filter(task => matchesQuery(task, terms));
}
