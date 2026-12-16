import { afterAll, beforeAll, expect, test } from 'bun:test';
import { startRelay } from './server.mjs';

let relay;
beforeAll(() => { relay = startRelay({ port: 0, turnMs: 20 }); });
afterAll(() => relay.stop());

/** A client that queues what it hears and waits for the next message of a type. */
function client() {
  const ws = new WebSocket(`ws://localhost:${relay.port}`);
  const heard = [];
  let wake = () => {};
  ws.onmessage = e => { heard.push(JSON.parse(e.data)); wake(); };
  const next = async (t, where = () => true) => {
    for (;;) {
      const i = heard.findIndex(m => m.t === t && where(m));
      if (i >= 0) return heard.splice(i, 1)[0];
      await new Promise(r => { wake = r; setTimeout(r, 50); });
    }
  };
  return { ws, next, open: new Promise(r => { ws.onopen = r; }), send: m => ws.send(JSON.stringify(m)) };
}

test('two seats share a room, orders arrive in one order, a desync is caught, a reconnect resumes', async () => {
  const a = client(), b = client();
  await Promise.all([a.open, b.open]);
  a.send({ t: 'host', slots: 2 });
  const hosted = await a.next('welcome');
  expect(hosted.seat).toBe(0);
  expect(hosted.room).toMatch(/^[A-Z2-9]{4}$/);
  b.send({ t: 'join', room: hosted.room.toLowerCase() });
  const joined = await b.next('welcome');
  expect(joined.seat).toBe(1);

  const units = [{ index: 5, generation: 0 }];
  a.send({ t: 'input', units, command: { name: 'Stop' } });
  b.send({ t: 'input', command: { name: 'ReturnCargo' } });
  const withOrders = m => m.orders.length > 0;
  const [ta, tb] = await Promise.all([a.next('turn', withOrders), b.next('turn', withOrders)]);
  expect(ta).toEqual(tb);
  expect(ta.orders.map(o => o.seat).sort()).toEqual([0, 1]);
  expect(ta.orders.find(o => o.seat === 0).units).toEqual(units);
  expect(ta.orders.find(o => o.seat === 1).units).toEqual([]);

  const third = client();
  await third.open;
  third.send({ t: 'join', room: hosted.room });
  expect((await third.next('error')).reason).toBe('room is full');

  a.send({ t: 'hash_check', tick: 60, hash: 111 });
  b.send({ t: 'hash_check', tick: 60, hash: 222 });
  const desync = await a.next('desync');
  expect(desync.tick).toBe(60);

  await a.next('turn', m => m.n >= 3);
  a.send({ t: 'snapshot', turn: 99999, data: 'future' });
  a.send({ t: 'snapshot', turn: 3, data: 'AAEC' });
  b.send({ t: 'snapshot', turn: 3, data: 'late' });
  a.send({ t: 'snapshot', turn: 2, data: 'old' });
  b.ws.close();
  await new Promise(r => setTimeout(r, 60));
  const back = client();
  await back.open;
  back.send({ t: 'join', room: hosted.room, token: joined.token });
  const again = await back.next('welcome');
  expect(again.seat).toBe(1);
  expect(again.snapshot).toEqual({ turn: 3, data: 'AAEC' });
  expect(again.turns[0].n).toBe(3);
  if (ta.n >= 3) expect(again.turns.find(t => t.n === ta.n)).toEqual(ta);
  else expect(again.turns.some(t => t.n === ta.n)).toBe(false);
  for (const c of [a, back, third]) c.ws.close();
});
