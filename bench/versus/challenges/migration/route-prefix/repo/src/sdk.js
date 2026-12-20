import { validateConfig, loadConfig } from './config.js';
import { createMount } from './mount.js';
import { createRegistry } from './registry.js';
import { reverse } from './reverse.js';
import { resolve, handle } from './middleware.js';
import { assetLink } from './assets.js';
import { redirect } from './redirect.js';
import { pagination } from './pagination.js';
import { breadcrumbs } from './breadcrumbs.js';
import { manifest } from './manifest.js';

export { loadConfig };
export function createRouter(config) {
  validateConfig(config);
  const mount = createMount(config.prefix);
  const registry = createRegistry(config.routes);
  return {
    url: (name, params, query) => reverse(registry, mount, name, params, query),
    resolve: target => resolve(registry, mount, target),
    handle: target => handle(registry, mount, target),
    asset: path => assetLink(mount, path),
    redirect: (name, params, query) => redirect(registry, mount, name, params, query),
    pagination: (name, params, page, total, query) => pagination(registry, mount, name, params, page, total, query),
    breadcrumbs: items => breadcrumbs(registry, mount, items),
    manifest: () => manifest(registry, mount)
  };
}
