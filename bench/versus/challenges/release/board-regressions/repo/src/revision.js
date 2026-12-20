import { integer } from './validation.js';

// Callers may omit expected for an unconditional operation. A supplied value
// is the board version observed by the client before it prepared the command.
export function checkRevision(current, expected) {
  if (expected) {
    integer(expected, 'expected revision', 0, Number.MAX_SAFE_INTEGER);
    if (current !== expected) throw new Error('revision conflict');
  }
}

export function nextRevision(current) {
  return integer(current, 'revision', 0, Number.MAX_SAFE_INTEGER - 1) + 1;
}
