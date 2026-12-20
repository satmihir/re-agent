import { makeTask, patchTask } from './task.js';
import { validateActor, requireRead, requireWrite, canRead } from './permissions.js';
import { checkRevision, nextRevision } from './revision.js';
import { validateDependencies, blockers, ready } from './dependencies.js';
import { search } from './query.js';
import { page } from './pagination.js';
import { capture, journal, undo, eventLog } from './history.js';
import { snapshot, restore } from './snapshot.js';
import { importRows, exportRows } from './importer.js';
import { copy, identifier } from './validation.js';

export class Board {
  constructor() {
    this.tasks = new Map();
    this.revision = 0;
    this.events = [];
    this.undoStack = [];
  }

  add(input, actor, expected) {
    validateActor(actor);
    checkRevision(this.revision, expected);
    const task = makeTask(input);
    requireWrite(actor, task);
    if (this.tasks.has(task.id)) throw new Error('duplicate task');
    validateDependencies([...this.tasks.values(), task]);
    capture(this, 'add', actor);
    this.tasks.set(task.id, task);
    this.revision = nextRevision(this.revision);
    journal(this, 'add', actor, {id: task.id});
    return copy(task);
  }

  update(id, changes, actor, expected) {
    checkRevision(this.revision, expected);
    const current = this.mustGet(id);
    requireWrite(actor, current);
    const updated = patchTask(current, changes);
    requireWrite(actor, updated);
    const candidates = [...this.tasks.values()].map(t => t.id === id ? updated : t);
    validateDependencies(candidates);
    capture(this, 'update', actor);
    Object.assign(current, updated);
    this.revision = nextRevision(this.revision);
    journal(this, 'update', actor, {id});
    return copy(updated);
  }

  remove(id, actor, expected) {
    checkRevision(this.revision, expected);
    const task = this.mustGet(id);
    requireWrite(actor, task);
    const remaining = [...this.tasks.values()].filter(t => t.id !== id);
    validateDependencies(remaining);
    capture(this, 'remove', actor);
    this.tasks.delete(id);
    this.revision = nextRevision(this.revision);
    journal(this, 'remove', actor, {id});
  }

  mustGet(id) {
    identifier(id);
    const task = this.tasks.get(id);
    if (!task) throw new Error('not found');
    return task;
  }

  get(id, actor) {
    const task = this.mustGet(id);
    requireRead(actor, task);
    return copy(task);
  }

  list(actor, query = '', options = {}) {
    validateActor(actor);
    const visible = [...this.tasks.values()].filter(task => canRead(actor, task));
    const result = page(search(visible, query), options);
    return {...result, items: result.items.map(copy)};
  }

  blockers(id, actor) {
    const task = this.mustGet(id);
    requireRead(actor, task);
    return blockers(task, [...this.tasks.values()]);
  }

  ready(actor) {
    validateActor(actor);
    return ready([...this.tasks.values()]).filter(task => canRead(actor, task)).map(copy);
  }

  undo(actor, expected) {
    validateActor(actor);
    if (actor.role !== 'admin') throw new Error('permission denied');
    checkRevision(this.revision, expected);
    const action = undo(this, actor);
    this.revision = nextRevision(this.revision);
    journal(this, 'undo', actor, {undid: action});
    return action;
  }

  log(actor) {
    validateActor(actor);
    if (actor.role !== 'admin') throw new Error('permission denied');
    return eventLog(this);
  }

  save(actor) {
    validateActor(actor);
    if (actor.role !== 'admin') throw new Error('permission denied');
    return snapshot(this);
  }

  restore(data, actor) {
    validateActor(actor);
    if (actor.role !== 'admin') throw new Error('permission denied');
    restore(this, data);
  }

  import(rows, actor, expected) {
    return importRows(this, rows, actor, expected);
  }

  export(actor) {
    return exportRows(this, actor);
  }
}
