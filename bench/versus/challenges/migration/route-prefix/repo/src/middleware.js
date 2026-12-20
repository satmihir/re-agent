import { requestPath } from './path.js';

// Transport-independent handler used by the CLI and embedders.
export function resolve(registry, mount, target) {
  const path = requestPath(target);
  if (path === null) return null;
  const relative = mount.strip(path);
  return relative === null ? null : registry.match(relative);
}
export function handle(registry, mount, target) {
  const match = resolve(registry, mount, target);
  return match ? { status: 200, route: match.name, params: match.params } : { status: 404 };
}
