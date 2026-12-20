import { test } from "node:test";
import assert from "node:assert/strict";
import { parseDuration } from "../src/duration.js";

test("compound durations add up", () => {
  assert.equal(parseDuration("1h30m"), 5400);
  assert.equal(parseDuration("2h5m10s"), 7510);
});
