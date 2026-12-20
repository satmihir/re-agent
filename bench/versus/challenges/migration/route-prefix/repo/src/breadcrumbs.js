import { fillSegments } from './parameters.js';

// Labels are plain text, not HTML; rendering layers decide how to escape them.
export function breadcrumbs(registry, mount, items) {
  return items.map(item => ({
    label: item.label,
    href: mount.prefix + '/' + fillSegments(registry.get(item.name).segments, item.params).join('/')
  }));
}
