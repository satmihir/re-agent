// Boundary validation for persisted boards and API commands. These functions
// deliberately return values rather than mutating the request being validated.
const IDENTIFIER = /^[A-Za-z0-9_-]+$/;

export function identifier(value, field = 'id') {
  if (typeof value !== 'string' || !IDENTIFIER.test(value)) {
    throw new Error(`${field} must contain letters, digits, underscore or hyphen`);
  }
  return value;
}

export function text(value, field, maximum = 300) {
  if (typeof value !== 'string' || !value.trim() || value.length > maximum) {
    throw new Error(`invalid ${field}`);
  }
  return value.trim();
}

export function integer(value, field, min, max) {
  if (!Number.isSafeInteger(value) || value < min || value > max) {
    throw new Error(`invalid ${field}`);
  }
  return value;
}

export function dateOnly(value) {
  if (value === null || value === undefined || value === '') return null;
  if (typeof value !== 'string' || !/^\d{4}-\d{2}-\d{2}$/.test(value)) {
    throw new Error('invalid date');
  }
  const date = new Date(`${value}T00:00:00.000Z`);
  if (!Number.isFinite(date.valueOf()) || date.toISOString().slice(0, 10) !== value) {
    throw new Error('invalid date');
  }
  return value;
}

export function array(value, field) {
  if (!Array.isArray(value)) throw new Error(`${field} must be an array`);
  return value;
}

export function copy(value) {
  return structuredClone(value);
}
