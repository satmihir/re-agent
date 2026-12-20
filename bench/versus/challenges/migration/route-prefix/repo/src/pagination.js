import { fillSegments } from './parameters.js';
import { queryString } from './query.js';

// Page numbers are one-based; links beyond the first/last page are absent.
export function pagination(registry, mount, name, params, page, total, query = {}) {
  if (!Number.isInteger(page) || !Number.isInteger(total) || page < 1 || total < 1 || page > total) throw new Error('invalid pagination');
  const path = mount.prefix + '/' + fillSegments(registry.get(name).segments, params).join('/');
  const link = n => path + queryString({ ...query, page: String(n) });
  return { previous: page > 1 ? link(page - 1) : null, next: page < total ? link(page + 1) : null };
}
