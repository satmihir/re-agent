import { compileTemplate } from './template.js';
import { matchTemplate } from './matcher.js';

export function createRegistry(routes) {
  const compiled = routes.map(route => ({ name: route.name, ...compileTemplate(route.path) }));
  const names = new Map(compiled.map(route => [route.name, route]));
  return {
    routes: compiled,
    get(name) {
      const route = names.get(name);
      if (!route) throw new Error(`unknown route ${name}`);
      return route;
    },
    match(path) {
      for (const route of compiled) {
        const params = matchTemplate(route, path);
        if (params) return { name: route.name, params };
      }
      return null;
    }
  };
}
