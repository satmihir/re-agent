import { identifier } from './validation.js';

// A task's dependencies must exist and form a directed acyclic graph. A board
// may contain diamonds: sharing the same prerequisite is not itself a cycle.
export function validateDependencies(tasks) {
  const byId = new Map(tasks.map(task => [task.id, task]));
  for (const task of tasks) {
    for (const dependency of task.depends) {
      identifier(dependency, 'dependency');
      if (!byId.has(dependency)) throw new Error(`missing dependency ${dependency}`);
      if (dependency === task.id) throw new Error('dependency cycle');
      if (byId.get(dependency).depends.includes(task.id)) throw new Error('dependency cycle');
    }
  }
}

export function blockers(task, tasks) {
  const byId = new Map(tasks.map(item => [item.id, item]));
  return task.depends.filter(id => byId.get(id)?.status !== 'done');
}

export function ready(tasks) {
  return tasks.filter(task => task.status !== 'done' && blockers(task, tasks).length === 0);
}

export function dependents(id, tasks) {
  return tasks.filter(task => task.depends.includes(id)).map(task => task.id);
}
