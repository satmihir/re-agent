import { identifier, text, integer, dateOnly, array } from './validation.js';
import { normalizeLabels } from './labels.js';

export const STATUSES = Object.freeze(['todo', 'doing', 'done']);

export function makeTask(input) {
  if (!input || typeof input !== 'object' || Array.isArray(input)) throw new Error('invalid task');
  const id = identifier(input.id);
  const title = text(input.title, 'title');
  const owner = identifier(input.owner, 'owner');
  const status = input.status ?? 'todo';
  if (!STATUSES.includes(status)) throw new Error('invalid status');
  const priority = integer(input.priority ?? 0, 'priority', 0, 9);
  const labels = normalizeLabels(input.labels ?? []);
  const depends = array(input.depends ?? [], 'depends').map(id => identifier(id, 'dependency'));
  if (new Set(depends).size !== depends.length) throw new Error('duplicate dependency');
  if (typeof (input.private ?? false) !== 'boolean') throw new Error('invalid private flag');
  return { id, title, owner, status, priority, labels, depends,
    due: dateOnly(input.due), private: input.private ?? false };
}

export function patchTask(task, changes) {
  if (!changes || typeof changes !== 'object' || Array.isArray(changes)) throw new Error('invalid changes');
  const allowed = new Set(['title','owner','status','priority','labels','depends','due','private']);
  for (const key of Object.keys(changes)) {
    if (!allowed.has(key)) throw new Error(`cannot change ${key}`);
  }
  return makeTask({...task, ...changes});
}

export function summarize(task) {
  return {id: task.id, title: task.title, owner: task.owner, status: task.status,
    priority: task.priority, due: task.due};
}
