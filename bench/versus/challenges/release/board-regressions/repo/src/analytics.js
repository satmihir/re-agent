import { dateOnly } from './validation.js';
import { blockers } from './dependencies.js';

// Management reports operate on an already-authorized set of cards. They do
// not mutate cards or perform authorization, and are usable independently.
function increment(map, key) {
  map.set(key, (map.get(key) || 0) + 1);
}

function sortedCounts(map) {
  return [...map].sort(([a], [b]) => a < b ? -1 : a > b ? 1 : 0)
    .map(([name, count]) => ({name, count}));
}

export function workload(tasks) {
  const owners = new Map();
  const statuses = new Map();
  let open = 0;
  let complete = 0;
  for (const task of tasks) {
    increment(owners, task.owner);
    increment(statuses, task.status);
    if (task.status === 'done') complete++;
    else open++;
  }
  return {total: tasks.length, open, complete,
    owners: sortedCounts(owners), statuses: sortedCounts(statuses)};
}

export function dueReport(tasks, today) {
  dateOnly(today);
  if (!today) throw new Error('today required');
  const overdue = [];
  const dueToday = [];
  const upcoming = [];
  const unscheduled = [];
  for (const task of tasks) {
    if (task.status === 'done') continue;
    if (!task.due) unscheduled.push(task.id);
    else if (task.due < today) overdue.push(task.id);
    else if (task.due === today) dueToday.push(task.id);
    else upcoming.push(task.id);
  }
  for (const group of [overdue,dueToday,upcoming,unscheduled]) group.sort();
  return {overdue, dueToday, upcoming, unscheduled};
}

export function blockedReport(tasks) {
  return tasks.filter(task => task.status !== 'done')
    .map(task => ({id: task.id, blockers: blockers(task, tasks)}))
    .filter(entry => entry.blockers.length)
    .sort((a,b) => a.id < b.id ? -1 : a.id > b.id ? 1 : 0);
}

export function priorityReport(tasks) {
  const groups = new Map();
  for (const task of tasks) {
    if (!groups.has(task.priority)) groups.set(task.priority, []);
    groups.get(task.priority).push(task.id);
  }
  return [...groups].sort(([a],[b]) => b - a).map(([priority, ids]) => ({priority, ids: ids.sort()}));
}
