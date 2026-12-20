import { decodeSegment } from './codec.js';

// Match one application-relative path against a compiled route.
export function matchTemplate(route, path) {
  const parts = path === '/' ? [] : path.slice(1).split('/');
  if (parts.length !== route.segments.length) return null;
  const params = {};
  for (let i = 0; i < parts.length; i++) {
    const segment = route.segments[i];
    if (segment.startsWith(':')) params[segment.slice(1)] = decodeSegment(parts[i]);
    else if (segment !== parts[i]) return null;
  }
  return params;
}
