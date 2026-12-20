import { fillSegments } from './parameters.js';
import { queryString } from './query.js';

// HTTP adapters use this serializable response description.
export function redirect(registry, mount, name, params = {}, query = {}) {
  const route = registry.get(name);
  const path = '/' + fillSegments(route.segments, params).join('/');
  return { status: 302, location: mount.prefix + path + queryString(query) };
}
