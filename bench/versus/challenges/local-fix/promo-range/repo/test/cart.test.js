import { test } from 'node:test';
import assert from 'node:assert/strict';
import { quoteCart } from '../src/cart.js';

const offer = { startsAt: '2026-04-01T00:00:00Z', endsAt: '2026-04-03T00:00:00Z', minimumCents: 1000, discountCents: 300 };
const lines = [{ unitCents: 600, quantity: 2 }];

test('active offer reduces the cart total', () => {
  assert.deepEqual(quoteCart(lines, offer, '2026-04-02T12:00:00Z'),
    { subtotalCents: 1200, discountCents: 300, totalCents: 900 });
});

test('offer is unavailable after its window', () => {
  assert.equal(quoteCart(lines, offer, '2026-04-04T00:00:00Z').totalCents, 1200);
});

test('minimum purchase is checked against subtotal', () => {
  assert.equal(quoteCart([{ unitCents: 999, quantity: 1 }], offer, '2026-04-02T00:00:00Z').discountCents, 0);
});
