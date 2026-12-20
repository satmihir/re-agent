import { makeTask } from './task.js';
import { validateDependencies } from './dependencies.js';
import { integer, copy } from './validation.js';

export function snapshot(board) {
  return {version: 1, revision: board.revision, tasks: [...board.tasks.values()].map(copy), events: copy(board.events)};
}

// Validate the complete document before replacing any in-memory state. Undo
// history is intentionally local to the process and is not persisted.
export function restore(board, data) {
  if (!data || data.version !== 1 || !Array.isArray(data.tasks) || !Array.isArray(data.events)) {
    throw new Error('invalid snapshot');
  }
  integer(data.revision, 'revision', 0, Number.MAX_SAFE_INTEGER);
  const tasks = data.tasks.map(makeTask);
  const ids = new Set(tasks.map(task => task.id));
  if (ids.size !== tasks.length) throw new Error('duplicate task');
  validateDependencies(tasks);
  board.tasks = new Map(tasks.map(task => [task.id, task]));
  board.events = copy(data.events);
  board.revision = 0;
  board.undoStack = [];
}
