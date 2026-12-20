// The posting map is keyed by canonical labels.
export class Postings {
  constructor() { this.byLabel = new Map(); }
  add(label, id) {
    if (!this.byLabel.has(label)) this.byLabel.set(label, new Set());
    this.byLabel.get(label).add(id);
  }
  remove(label, id) {
    const posting = this.byLabel.get(label);
    if (!posting) return;
    posting.delete(id);
    if (!posting.size) this.byLabel.delete(label);
  }
  get(label) { return this.byLabel.get(label) ?? new Set(); }
}
