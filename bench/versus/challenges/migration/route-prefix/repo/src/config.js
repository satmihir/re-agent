import { readFileSync } from 'node:fs';

export function validateConfig(config) {
  if (!config || typeof config !== 'object' || !Array.isArray(config.routes)) throw new Error('routes required');
  for (const route of config.routes) {
    if (!route || typeof route.name !== 'string' || !route.name || typeof route.path !== 'string') throw new Error('invalid route');
  }
  return config;
}
export function loadConfig(filename) {
  return validateConfig(JSON.parse(readFileSync(filename, 'utf8')));
}
