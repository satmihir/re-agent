import { encodeSegment } from './codec.js';

// Convert a template to a path using the supplied identifier values.
export function fillSegments(segments, params = {}) {
  return segments.map(segment => {
    if (!segment.startsWith(':')) return segment;
    const name = segment.slice(1);
    if (!(name in params)) throw new Error(`missing parameter ${name}`);
    return encodeSegment(params[name]);
  });
}
