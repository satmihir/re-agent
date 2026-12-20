import { normalizePath } from './normalize.js';

export function createMount(prefix = '') {
  if (prefix) normalizePath(prefix);
  return {
    prefix,
    join(path) { return prefix + path; },
    strip(path) { return path.startsWith(prefix) ? path.slice(prefix.length) || '/' : null; }
  };
}
