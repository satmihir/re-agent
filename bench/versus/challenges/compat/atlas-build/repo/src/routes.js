import path from 'node:path';

export function outputFor(source) {
  return path.posix.basename(source).replace(/\.md$/, '.html');
}
export function urlFor(source) {
  return '/' + outputFor(source);
}
export function linkTo(source, target, pages) {
  if (target.startsWith('#') || /^https:\/\//.test(target)) return target;
  const [name, fragment] = target.split('#', 2);
  if (!name.endsWith('.md')) return target;
  return '/' + path.posix.basename(name, '.md') + '.html' + (fragment === undefined ? '' : '#' + fragment);
}
