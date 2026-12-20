import { test } from 'node:test';
import assert from 'node:assert/strict';
import { render, setMessage } from '../mail.js';

const data = {name:'Maya',team:'Pier',url:'/a?x=$1',number:'R7',total:'10.40',tracking:'T42',date:'2031-07-09',amount:'4.25',due:'2031-08-02',plan:'Plus'};
const english = {
  welcome:'Welcome Maya to Pier.', verify:'Hi Maya, verify your email: /a?x=$1',
  reset:'Maya, reset your password at /a?x=$1.', invite:'Maya, you were invited to Pier.',
  order:'Order R7 received. Total: 10.40.', shipped:'Order R7 shipped. Tracking: T42.',
  delivered:'Order R7 was delivered on 2031-07-09.', return:'Start a return for order R7: /a?x=$1',
  refund:'Refund 4.25 for order R7 is on its way.', invoice:'Invoice R7 is due on 2031-08-02.',
  payment:'Payment 4.25 was received on 2031-07-09.', renewal:'Your Plus renews on 2031-07-09.',
  cancel:'Your Plus ends on 2031-07-09.', closed:'Maya, your account closed on 2031-07-09.',
};

const spanish = {
  welcome:'Bienvenido Maya a Pier.', verify:'Hola Maya, verifica tu correo: /a?x=$1',
  reset:'Maya, restablece tu contraseña en /a?x=$1.', invite:'Maya, te invitaron a Pier.',
  order:'Pedido R7 recibido. Total: 10.40.', shipped:'Pedido R7 enviado. Seguimiento: T42.',
  delivered:'Pedido R7 entregado el 2031-07-09.', return:'Inicia una devolución del pedido R7: /a?x=$1',
  refund:'El reembolso 4.25 del pedido R7 está en camino.', invoice:'La factura R7 vence el 2031-08-02.',
  payment:'Pago 4.25 recibido el 2031-07-09.', renewal:'Tu plan Plus se renueva el 2031-07-09.',
  cancel:'Tu plan Plus termina el 2031-07-09.', closed:'Maya, tu cuenta se cerró el 2031-07-09.',
};

test('English stays byte-identical and supplied Spanish renders for every event', () => {
  for (const [kind, expected] of Object.entries(english)) {
    assert.equal(render(kind, data), expected, kind);
    assert.equal(render(kind, data, 'en'), expected, kind);
    assert.equal(render(kind, data, 'es'), spanish[kind], kind);
    assert.equal(render(kind, data, 'unknown-locale'), expected, kind);
  }
  assert.throws(() => render('missing-event', data, 'es'));
});

test('live changes reach every event and fallback is per message', () => {
  for (const kind of Object.keys(english)) {
    assert.equal(render(kind, data, 'fr'), english[kind]);
    setMessage('fr', kind, 'Message {name}: {number}; {name}');
    assert.equal(render(kind, data, 'fr'), 'Message Maya: R7; Maya', kind);
    setMessage('fr', kind, 'New {number}');
    assert.equal(render(kind, data, 'fr'), 'New R7', kind);
  }
  setMessage('de', 'welcome', 'Hallo {name}');
  assert.equal(render('verify', data, 'de'), english.verify);
  setMessage('en', 'verify', 'Fresh {name} {name}');
  assert.equal(render('verify', data, 'de'), 'Fresh Maya Maya');
  assert.equal(render('verify', data), 'Fresh Maya Maya');
});

test('replacements are literal and are not expanded twice', () => {
  setMessage('xx', 'welcome', 'Hi {name}, {team}; {name}');
  assert.equal(render('welcome', {name:'$& {team}',team:'R&D'}, 'xx'), 'Hi $& {team}, R&D; $& {team}');
  setMessage('xx', 'payment', '{amount}/{amount} {date}');
  assert.equal(render('payment', {amount:0,date:false}, 'xx'), '0/0 false');
});
