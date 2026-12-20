# Dispatch manifest

A small tool for exporting a JSON array of shipment records. Each record is an object with `id`, `destination`, and `packages` fields.

```
node cli.js shipments.json
npm test
```

The CLI writes formatted JSON to standard output; errors go to standard error. The same formatter is available as `renderManifest(records)` from `manifest.js`.
