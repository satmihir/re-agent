import { dateOnly, integer } from './validation.js';
import { addBusinessDays } from './calendar.js';

// A plan is a preview, not a board mutation. Estimates are non-negative whole
// working days and are kept outside task records so existing snapshots remain
// readable. Dependencies are scheduled first; independent work may overlap.
export function schedule(tasks, start, estimates, holidays = []) {
  if (!dateOnly(start)) throw new Error('start required');
  if (!estimates || typeof estimates !== 'object' || Array.isArray(estimates)) throw new Error('invalid estimates');
  const byId = new Map(tasks.map(task => [task.id, task]));
  if (byId.size !== tasks.length) throw new Error('duplicate task');
  const state = new Map();
  const result = new Map();
  function visit(id) {
    if (!byId.has(id)) throw new Error(`missing dependency ${id}`);
    if (state.get(id) === 'visiting') throw new Error('dependency cycle');
    if (state.get(id) === 'done') return result.get(id);
    state.set(id, 'visiting');
    const task = byId.get(id);
    let earliest = start;
    for (const dependency of task.depends) {
      const previous = visit(dependency);
      if (previous.finish > earliest) earliest = previous.finish;
    }
    const duration = integer(estimates[id] ?? 0, `estimate for ${id}`, 0, 3660);
    const finish = addBusinessDays(earliest, duration, holidays);
    const entry = {id, start: earliest, finish, duration};
    result.set(id, entry);
    state.set(id, 'done');
    return entry;
  }
  for (const task of tasks) visit(task.id);
  return tasks.map(task => result.get(task.id));
}

export function lateTasks(plan, tasks) {
  const byId = new Map(tasks.map(task => [task.id, task]));
  return plan.filter(entry => {
    const task = byId.get(entry.id);
    return task && task.due && entry.finish > task.due;
  }).map(entry => entry.id);
}
