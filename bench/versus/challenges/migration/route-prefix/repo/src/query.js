// Query options are appended to links for the report screens.
export function queryString(query = {}) {
  const entries = Object.entries(query);
  return entries.length ? '?' + entries.map(([key, value]) => `${key}=${value}`).join('&') : '';
}
