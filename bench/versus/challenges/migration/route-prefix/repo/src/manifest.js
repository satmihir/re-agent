// Snapshot consumed by offline diagnostics and static deployments.
export function manifest(registry, mount) {
  return {
    prefix: mount.prefix,
    routes: registry.routes.map(route => ({ name: route.name, path: mount.prefix + route.template }))
  };
}
