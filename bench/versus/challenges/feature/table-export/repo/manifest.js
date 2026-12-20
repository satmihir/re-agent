// Format records for dispatch. The input is already parsed by the caller.
export function renderManifest(records) {
  if (!Array.isArray(records)) throw new Error('manifest must be an array');
  return JSON.stringify(records, null, 2) + '\n';
}
