import { copy } from './validation.js';

// Each successful mutation has a before-image for a single undo operation.
// The public event journal is separate: undo is itself an event, not deletion.
export function capture(board, action, actor) {
  board.undoStack.push({action, actor: actor.id, tasks: new Map(board.tasks)});
}

export function journal(board, action, actor, detail = {}) {
  board.events.push({revision: board.revision, action, actor: actor.id, ...copy(detail)});
}

export function undo(board, actor) {
  if (board.undoStack.length === 0) throw new Error('nothing to undo');
  const prior = board.undoStack.pop();
  board.tasks = new Map(prior.tasks);
  return prior.action;
}

export function eventLog(board) {
  return copy(board.events);
}
