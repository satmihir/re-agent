import { array, text } from './validation.js';

// Labels are case-insensitive in filters and stored in their canonical form.
export function normalizeLabel(value) {
  return text(value, 'label', 40).trim().toLowerCase();
}

export function normalizeLabels(values) {
  array(values, 'labels');
  const result = [];
  for (const value of values) {
    const normalized = normalizeLabel(value);
    if (!result.includes(value)) result.push(normalized);
  }
  return result;
}

export function hasLabel(task, label) {
  return task.labels.includes(normalizeLabel(label));
}

export function labelCounts(tasks) {
  const counts = new Map();
  for (const task of tasks) {
    for (const label of task.labels) counts.set(label, (counts.get(label) || 0) + 1);
  }
  return [...counts].sort(([a], [b]) => a.localeCompare(b)).map(([label, count]) => ({label, count}));
}
