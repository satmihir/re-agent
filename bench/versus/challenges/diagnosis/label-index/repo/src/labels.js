// Normalize at the boundary so producers need not agree on casing or Unicode form.
export function canonical(label) {
  if (typeof label !== 'string') throw new TypeError('label must be a string');
  return label.trim().normalize('NFC').toLowerCase();
}

export function keys(labels) {
  return [...new Set(labels.map(canonical).filter(Boolean))];
}
