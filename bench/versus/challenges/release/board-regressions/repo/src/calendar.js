import { dateOnly, integer } from './validation.js';

function date(day) {
  if (!dateOnly(day)) throw new Error('date required');
  return new Date(day + 'T00:00:00.000Z');
}

function asDay(value) {
  return value.toISOString().slice(0, 10);
}

export function dayOfWeek(day) {
  return date(day).getUTCDay();
}

// Board calendars use date-only public holidays. They deliberately avoid the
// host's timezone: a team in any offset sees the same stored business date.
export function isBusinessDay(day, holidays = []) {
  const weekday = dayOfWeek(day);
  const excluded = new Set(holidays.map(day => dateOnly(day)));
  return weekday !== 0 && weekday !== 6 && !excluded.has(day);
}

export function addBusinessDays(start, amount, holidays = []) {
  integer(amount, 'business days', -3660, 3660);
  const current = date(start);
  const excluded = new Set(holidays.map(day => dateOnly(day)));
  const direction = amount < 0 ? -1 : 1;
  let remaining = Math.abs(amount);
  while (remaining) {
    current.setUTCDate(current.getUTCDate() + direction);
    const weekday = current.getUTCDay();
    if (weekday !== 0 && weekday !== 6 && !excluded.has(asDay(current))) remaining--;
  }
  return asDay(current);
}

export function businessDaysBetween(start, end, holidays = []) {
  const first = date(start);
  const last = date(end);
  if (first > last) throw new Error('date range reversed');
  const result = [];
  const excluded = new Set(holidays.map(day => dateOnly(day)));
  while (first <= last) {
    const day = asDay(first);
    const weekday = first.getUTCDay();
    if (weekday !== 0 && weekday !== 6 && !excluded.has(day)) result.push(day);
    first.setUTCDate(first.getUTCDate() + 1);
  }
  return result;
}
