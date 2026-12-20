import { test } from "node:test";
import assert from "node:assert/strict";
import { formatDuration, parseDuration } from "../src/duration.js";

test("single unit", () => {
  assert.equal(parseDuration("45s"), 45);
});

test("format", () => {
  assert.equal(formatDuration(5400), "1h30m");
});
