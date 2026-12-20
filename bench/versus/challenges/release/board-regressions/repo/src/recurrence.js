import { dateOnly, integer } from './validation.js';

function parts(day) {
  dateOnly(day);
  const [year, month, date] = day.split('-').map(Number);
  return {year, month, date};
}

function format(date) {
  return date.toISOString().slice(0, 10);
}

// The station stores local calendar dates and a fixed UTC offset, not an IANA
// timezone. Adding days or weeks is calendar arithmetic; adding a month should
// retain the day where possible and otherwise clamp to the target month's end.
export function nextDate(day, interval, offsetMinutes = 0) {
  const {year, month, date} = parts(day);
  integer(offsetMinutes, 'offsetMinutes', -840, 840);
  if (!['day','week','month'].includes(interval)) throw new Error('invalid recurrence');
  const time = Date.UTC(year, month - 1, date) - offsetMinutes * 60000;
  const local = new Date(time + offsetMinutes * 60000);
  if (interval === 'day') local.setUTCDate(local.getUTCDate() + 1);
  if (interval === 'week') local.setUTCDate(local.getUTCDate() + 7);
  if (interval === 'month') local.setUTCMonth(local.getUTCMonth() + 1);
  return format(local);
}

export function occurrences(start, interval, count, offsetMinutes = 0) {
  integer(count, 'count', 0, 1000);
  dateOnly(start);
  const result = [];
  let day = start;
  for (let i = 0; i < count; i++) {
    result.push(day);
    day = nextDate(day, interval, offsetMinutes);
  }
  return result;
}
