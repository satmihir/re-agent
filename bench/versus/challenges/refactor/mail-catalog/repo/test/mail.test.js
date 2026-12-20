import { test } from 'node:test';
import assert from 'node:assert/strict';
import { render } from '../mail.js';

test('account mail interpolates details', () => {
  assert.equal(render('welcome', {name:'Lin',team:'Harbor'}), 'Welcome Lin to Harbor.');
  assert.equal(render('verify', {name:'Ari',url:'https://example.invalid/a?x=1'}), 'Hi Ari, verify your email: https://example.invalid/a?x=1');
  assert.equal(render('reset', {name:'Jo',url:'/reset'}), 'Jo, reset your password at /reset.');
});

test('orders and billing use caller-provided values', () => {
  assert.equal(render('order', {number:'X-1',total:'$4.50'}), 'Order X-1 received. Total: $4.50.');
  assert.equal(render('refund', {number:'X-1',amount:'$2'}), 'Refund $2 for order X-1 is on its way.');
  assert.equal(render('renewal', {plan:'Basic',date:'Oct 8'}), 'Your Basic renews on Oct 8.');
  assert.throws(() => render('other', {}));
});
