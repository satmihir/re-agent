import { normalizePath } from './normalize.js';

export function compileTemplate(path) {
  const template = normalizePath(path);
  const segments = template === '/' ? [] : template.slice(1).split('/');
  return { template, segments };
}
