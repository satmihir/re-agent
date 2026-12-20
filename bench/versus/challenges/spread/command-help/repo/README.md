# Text bench

Text bench is an offline collection of small text transforms. Invoke
`node cli.js COMMAND TEXT [OPTIONS_JSON]`, for example
`node cli.js trim '  hello  ' '{"side":"start"}'`. Options JSON carries typed
values, not strings that are later coerced. Each command owns its own defaults
and validates its own options; see `plugins/`. Library callers can use
`createRunner().run(name, text, options)`. The runner also accepts a registry
for embedding custom plugins. All commands return text. Run `node --test` to
exercise the existing integration suite.
