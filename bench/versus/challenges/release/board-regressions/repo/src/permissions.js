import { identifier } from './validation.js';

export function validateActor(actor) {
  if (!actor || typeof actor !== 'object') throw new Error('actor required');
  identifier(actor.id, 'actor');
  if (!['admin','member','viewer'].includes(actor.role)) throw new Error('invalid role');
  return actor;
}

export function canRead(actor, task) {
  validateActor(actor);
  return actor.role === 'admin' || !task.private || task.owner === actor.id;
}

export function canWrite(actor, task) {
  validateActor(actor);
  if (actor.role === 'admin') return true;
  return task.owner === actor.id;
}

export function requireRead(actor, task) {
  if (!canRead(actor, task)) throw new Error('not found');
}

export function requireWrite(actor, task) {
  if (!canWrite(actor, task)) throw new Error('permission denied');
}
