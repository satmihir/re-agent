import { readdirSync, readFileSync } from 'node:fs';
const directory = new URL('../resources/', import.meta.url);

export function loadResources() {
  return readdirSync(directory).filter(x => x.endsWith('.json')).sort().map(name =>
    JSON.parse(readFileSync(new URL(name, directory), 'utf8')));
}

export function pack(resources = loadResources()) {
  return JSON.stringify({version: 2, bundles: resources.map(({locale, domain, fallback = null, messages = {}}) => ({locale, domain, fallback, messages}))});
}

export function unpack(bytes) {
  const archive = JSON.parse(bytes);
  if (archive.version !== 2 || !Array.isArray(archive.bundles)) throw new Error('Invalid bundle archive');
  return archive.bundles;
}
