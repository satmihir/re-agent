import { fillSegments } from './parameters.js';
import { queryString } from './query.js';

export function reverse(registry, mount, name, params = {}, query = {}) {
  const route = registry.get(name);
  const path = '/' + fillSegments(route.segments, params).join('/');
  return mount.prefix + path + queryString(query);
}
