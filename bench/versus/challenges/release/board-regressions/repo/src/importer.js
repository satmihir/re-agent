import { makeTask } from './task.js';

// An import is one operation even when it carries many tasks. It accepts JSON
// rows, checks each row just as the API does, and preserves request order.
export function importRows(board, rows, actor, expected) {
  if (!Array.isArray(rows)) throw new Error('rows must be an array');
  for (const row of rows) {
    const task = makeTask(row);
    board.add(task, actor, expected);
    expected = undefined;
  }
  return rows.length;
}

export function exportRows(board, actor) {
  return board.list(actor, '', {sort: 'id', limit: 1000}).items;
}
