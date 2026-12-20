# Label catalog

A small in-memory index for article labels, used by the offline catalog builder. Import `LabelIndex` from `src/catalog.js`. `put(id, labels)` replaces all labels for that ID, creating it if necessary. `remove(id)` deletes an ID (and does nothing if it is absent). `find(labels, mode)` returns sorted IDs matching `any` or `all` of the labels; mode defaults to `any`. Empty queries return no IDs. Labels are compared after trimming whitespace, Unicode NFC normalization and lowercasing; empty labels are ignored. Duplicate labels are harmless. IDs are nonempty strings and labels are strings.

Example:

```js
const index = new LabelIndex();
index.put('article-1', [' News ', 'local']);
index.find(['news']); // ['article-1']
index.put('article-1', ['local']);
index.find(['news']); // []
```

The index keeps original labels for its document registry and uses normalized labels in the inverted lookup. A document update replaces the entire label set, not a patch. The index has no persistence or external dependencies. Run `npm test` or `node --test` for the existing regression and query matrix.
