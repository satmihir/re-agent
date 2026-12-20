// Retain source spelling for future exports; do not retain the caller's array.
export class Documents {
  constructor() { this.records = new Map(); }
  get(id) { return this.records.get(id); }
  set(id, labels) { this.records.set(id, [...labels]); }
  delete(id) { this.records.delete(id); }
}
