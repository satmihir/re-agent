// Split the request target into the path and the original query text.
export function requestPath(target) {
  if (typeof target !== 'string' || !target.startsWith('/')) return null;
  return target.split('?')[0];
}
