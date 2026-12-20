import { test } from 'node:test';
import assert from 'node:assert/strict';
import { isPromotionActive, promotionDiscount } from '../src/promotions.js';
import { quoteCart } from '../src/cart.js';

const offer = { startsAt: '2026-04-01T00:00:00Z', endsAt: '2026-04-03T00:00:00Z', minimumCents: 1000, discountCents: 300 };
const lines = [{ unitCents: 500, quantity: 2 }];

test('window is inclusive at start and exclusive at end, to the millisecond', () => {
  for (const [at, active] of [
    ['2026-03-31T23:59:59.999Z', false], ['2026-04-01T00:00:00.000Z', true],
    ['2026-04-01T00:00:00.001Z', true], ['2026-04-02T23:59:59.999Z', true],
    ['2026-04-03T00:00:00.000Z', false], ['2026-04-03T00:00:00.001Z', false],
    ['2026-03-31T20:00:00-04:00', true],
  ]) assert.equal(isPromotionActive(offer, at), active, at);
});

test('start applies to a qualifying cart and end does not', () => {
  assert.deepEqual(quoteCart(lines, offer, offer.startsAt), { subtotalCents: 1000, discountCents: 300, totalCents: 700 });
  assert.deepEqual(quoteCart(lines, offer, offer.endsAt), { subtotalCents: 1000, discountCents: 0, totalCents: 1000 });
});

test('empty, reversed, and invalid windows are inactive', () => {
  assert.equal(isPromotionActive({ ...offer, endsAt: offer.startsAt }, offer.startsAt), false);
  assert.equal(isPromotionActive({ ...offer, endsAt: '2026-03-01T00:00:00Z' }, offer.startsAt), false);
  assert.equal(isPromotionActive(offer, 'not a date'), false);
});

test('no promotion, threshold, and discount cap remain intact', () => {
  assert.equal(promotionDiscount(1000, null, offer.startsAt), 0);
  assert.equal(promotionDiscount(999, offer, offer.startsAt), 0);
  assert.equal(promotionDiscount(1000, { ...offer, discountCents: 1200 }, offer.startsAt), 1000);
  assert.deepEqual(quoteCart([], { ...offer, minimumCents: 0 }, offer.startsAt), { subtotalCents: 0, discountCents: 0, totalCents: 0 });
});
