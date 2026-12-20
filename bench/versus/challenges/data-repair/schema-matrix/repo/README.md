# Regional messages

The app loads one JSON resource per locale and domain from `resources/`. `src/pack.js` builds a JSON transport bundle; `src/render.js` reads that same transport bundle in the application. The current renderer consumes `messages`, a map from message key to descriptor:

* `{ "type": "text", "template": "Hello {name}" }`
* `{ "type": "plural", "variable": "count", "choices": { "one": "{count} item", "other": "{count} items" } }` (one only for numeric 1)
* `{ "type": "select", "variable": "mode", "choices": { "pickup": "Collect", "other": "Deliver" } }`

In templates `{name}` is substituted from the argument map. `{{` and `}}` render literal braces. All other text, including quotes, punctuation and whitespace, is literal. Select uses the exact string value or `other`. Unknown message keys resolve through a bundle's `fallback` locale within the same domain; no fallback returns null. Each resource's `locale` and `domain` identify its bundle.

Older exports use `strings` for flat messages, `groups` for nested message groups (join their keys with a dot), and `entries` for descriptors. Legacy descriptors contain `text`, or `plural` / `select` choice maps plus `variable`. The exports themselves are the authoritative wording and variable/choice mapping. New-format `messages` may coexist with old sections: retain them all. Missing sections are normal. Preserve fallback metadata and the exact text of every choice; absent translations deliberately fall back, not to an invented string. These historical formats are inputs awaiting migration, not renderer formats.

`loadResources()` / `pack()` / `unpack()` are exported by `src/pack.js`; `render()` is exported by `src/render.js`. Run `node --test`.
