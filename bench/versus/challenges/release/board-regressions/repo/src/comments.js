import { identifier, text, integer, copy } from './validation.js';
import { validateActor } from './permissions.js';

// Discussion is an auxiliary store rather than part of a task snapshot. An
// application can persist its export beside the board, or keep it ephemeral.
// Sequence numbers are local to a thread and remain stable after deletion.
export class Discussion {
  constructor() {
    this.threads = new Map();
    this.next = new Map();
  }

  add(taskId, actor, body) {
    identifier(taskId, 'task id');
    validateActor(actor);
    if (actor.role === 'viewer') throw new Error('permission denied');
    const message = text(body, 'comment', 2000);
    const sequence = this.next.get(taskId) ?? 1;
    const comment = {sequence, author: actor.id, body: message, edited: false, deleted: false};
    const thread = this.threads.get(taskId) ?? [];
    thread.push(comment);
    this.threads.set(taskId, thread);
    this.next.set(taskId, sequence + 1);
    return copy(comment);
  }

  find(taskId, sequence) {
    identifier(taskId, 'task id');
    integer(sequence, 'sequence', 1, Number.MAX_SAFE_INTEGER);
    const comment = (this.threads.get(taskId) ?? []).find(item => item.sequence === sequence);
    if (!comment || comment.deleted) throw new Error('comment not found');
    return comment;
  }

  edit(taskId, sequence, actor, body) {
    validateActor(actor);
    const comment = this.find(taskId, sequence);
    if (actor.role === 'viewer' || (actor.role !== 'admin' && comment.author !== actor.id)) {
      throw new Error('permission denied');
    }
    comment.body = text(body, 'comment', 2000);
    comment.edited = true;
    return copy(comment);
  }

  remove(taskId, sequence, actor) {
    validateActor(actor);
    const comment = this.find(taskId, sequence);
    if (actor.role === 'viewer' || (actor.role !== 'admin' && comment.author !== actor.id)) {
      throw new Error('permission denied');
    }
    comment.body = '';
    comment.deleted = true;
  }

  list(taskId, includeDeleted = false) {
    identifier(taskId, 'task id');
    return copy((this.threads.get(taskId) ?? []).filter(item => includeDeleted || !item.deleted));
  }

  export() {
    return [...this.threads].map(([taskId, comments]) => ({taskId, comments: copy(comments)}));
  }

  restore(records) {
    if (!Array.isArray(records)) throw new Error('invalid discussion');
    const threads = new Map();
    const next = new Map();
    for (const record of records) {
      const taskId = identifier(record.taskId, 'task id');
      if (threads.has(taskId) || !Array.isArray(record.comments)) throw new Error('invalid thread');
      let highest = 0;
      const comments = [];
      for (const entry of record.comments) {
        integer(entry.sequence, 'sequence', 1, Number.MAX_SAFE_INTEGER - 1);
        if (entry.sequence <= highest) throw new Error('invalid sequence order');
        identifier(entry.author, 'author');
        if (typeof entry.edited !== 'boolean' || typeof entry.deleted !== 'boolean') throw new Error('invalid comment');
        const body = entry.deleted ? '' : text(entry.body, 'comment', 2000);
        highest = entry.sequence;
        comments.push({sequence: entry.sequence, author: entry.author, body, edited: entry.edited, deleted: entry.deleted});
      }
      threads.set(taskId, comments);
      next.set(taskId, highest + 1);
    }
    this.threads = threads;
    this.next = next;
  }
}
