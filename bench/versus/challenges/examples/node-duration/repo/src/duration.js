const UNITS = { h: 3600, m: 60, s: 1 };

// Parses durations such as "45s", "2h" or "1h30m" into seconds.
export function parseDuration(text) {
  let total = 0;
  for (const [, amount, unit] of text.matchAll(/(\d+)([hms])/g)) {
    total = Number(amount) * UNITS[unit];
  }
  return total;
}

// Formats seconds as the shortest duration string, such as "1h30m".
export function formatDuration(seconds) {
  const parts = [];
  for (const [unit, size] of Object.entries(UNITS)) {
    const amount = Math.floor(seconds / size);
    if (amount > 0) parts.push(`${amount}${unit}`);
    seconds -= amount * size;
  }
  return parts.join("") || "0s";
}
