import { integer, identifier, copy } from './validation.js';

// Select events for a polling client without exposing mutable journal entries.
// `after` is exclusive, so the next call can reuse the last seen revision.
export function eventFeed(events, options = {}) {
  if (!Array.isArray(events)) throw new Error('invalid events');
  const {after = 0, limit = 100, actor, action} = options;
  integer(after, 'after', 0, Number.MAX_SAFE_INTEGER);
  integer(limit, 'limit', 1, 1000);
  if (actor !== undefined) identifier(actor, 'actor');
  if (action !== undefined && (typeof action !== 'string' || !action)) throw new Error('invalid action');
  const selected = [];
  for (const event of events) {
    if (event.revision <= after) continue;
    if (actor !== undefined && event.actor !== actor) continue;
    if (action !== undefined && event.action !== action) continue;
    selected.push(event);
    if (selected.length === limit) break;
  }
  return {events: copy(selected), next: selected.length ? selected[selected.length - 1].revision : after};
}

export function eventCounts(events) {
  const counts = new Map();
  for (const event of events) counts.set(event.action, (counts.get(event.action) || 0) + 1);
  return [...counts].sort(([a],[b]) => a < b ? -1 : a > b ? 1 : 0)
    .map(([action,count]) => ({action,count}));
}
