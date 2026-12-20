// Legacy configuration is already expected to have leading slashes.
export function normalizePath(path) {
  if (typeof path !== 'string' || !path.startsWith('/')) throw new Error('expected absolute path');
  return path;
}
