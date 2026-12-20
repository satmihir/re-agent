import { integer } from './validation.js';

// Pages are offset based because nightly exports must be reproducible. Values
// with equal sort keys are ordered by id, independent of insertion order.
export function page(tasks, options = {}) {
  const {sort = 'id', direction = 'asc', offset = 0, limit = 50} = options;
  if (!['id','title','priority','due'].includes(sort)) throw new Error('invalid sort');
  if (!['asc','desc'].includes(direction)) throw new Error('invalid direction');
  integer(offset, 'offset', 0, Number.MAX_SAFE_INTEGER);
  integer(limit, 'limit', 1, 1000);
  const sign = direction === 'asc' ? 1 : -1;
  const rows = [...tasks].sort((a, b) => {
    const left = a[sort] ?? '';
    const right = b[sort] ?? '';
    if (left < right) return -sign;
    if (left > right) return sign;
    return 0;
  });
  return {total: rows.length, offset, limit, items: rows.slice(offset, offset + limit)};
}
