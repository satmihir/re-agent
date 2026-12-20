import { Documents } from './documents.js';
import { Postings } from './postings.js';
import { keys } from './labels.js';
import { findPostings } from './query.js';

export class LabelIndex {
  constructor() {
    this.documents = new Documents();
    this.postings = new Postings();
  }

  put(id, labels) {
    if (typeof id !== 'string' || !id) throw new TypeError('invalid id');
    const next = keys(labels); // Validate before changing the existing index.
    this.remove(id);
    this.documents.set(id, labels);
    for (const label of next) this.postings.add(label, id);
  }

  remove(id) {
    const previous = this.documents.get(id);
    if (!previous) return;
    for (const label of previous) this.postings.remove(label, id);
    this.documents.delete(id);
  }

  find(labels, mode = 'any') { return findPostings(this.postings, labels, mode); }
}
