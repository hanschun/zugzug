// ZugZug's room-code relay: zero dependencies, Bun only. Players open the same
// `?room=CODE` link; the relay gives each a seat, gathers every seat's orders,
// and broadcasts them as numbered turns in one order, so every machine runs the
// same deterministic match (delayed lockstep). It compares hash checks to catch
// a desync, and gives a late joiner or a reconnecting seat the latest snapshot (a
// seat's save) and only the turns after it. Message shapes follow Exact's draft relay RFC
// (hello/welcome, input, turn, hash_check, desync, snapshot).
//
//   bun relay/server.mjs            # ws://localhost:8787
//   PORT=9000 bun relay/server.mjs

export const TURN_MS = 100;
export const TICKS_PER_TURN = 6;
const ALPHABET = 'ABCDEFGHJKLMNPQRSTUVWXYZ23456789';

/** A room: its seats, the turn log, and what is waiting for the next turn. */
function room(code, slots) {
  return { code, slots, seats: Array(slots).fill(null), tokens: Array(slots).fill(null), turns: [], pending: [], hashes: new Map(), snapshot: null, timer: null };
}

export function makeCode(taken, random = Math.random) {
  for (;;) {
    let code = '';
    for (let i = 0; i < 4; i++) code += ALPHABET[Math.floor(random() * ALPHABET.length)];
    if (!taken.has(code)) return code;
  }
}

export function startRelay({ port = 8787, turnMs = TURN_MS, log = () => {} } = {}) {
  const rooms = new Map();
  const send = (ws, msg) => ws?.readyState === 1 && ws.send(JSON.stringify(msg));
  const roster = r => r.seats.map(ws => !!ws);
  const broadcast = (r, msg) => r.seats.forEach(ws => send(ws, msg));

  const turn = r => {
    const msg = { t: 'turn', n: r.turns.length, ticks: TICKS_PER_TURN, orders: r.pending };
    r.pending = [];
    r.turns.push(msg);
    broadcast(r, msg);
  };

  const seat = (ws, r, s) => {
    const token = r.tokens[s] ?? crypto.randomUUID();
    r.tokens[s] = token;
    r.seats[s] = ws;
    ws.data = { room: r.code, seat: s };
    const since = r.snapshot?.turn ?? 0;
    send(ws, { t: 'welcome', room: r.code, seat: s, slots: r.slots, token, ticks: TICKS_PER_TURN, snapshot: r.snapshot, turns: r.turns.slice(since) });
    broadcast(r, { t: 'roster', seats: roster(r) });
    if (!r.timer) r.timer = setInterval(() => turn(r), turnMs);
    log(`room ${r.code}: seat ${s} in`);
  };

  const handle = (ws, msg) => {
    const here = ws.data?.room && rooms.get(ws.data.room);
    switch (msg.t) {
      case 'host': {
        const slots = Math.min(4, Math.max(2, msg.slots | 0 || 2));
        const r = room(makeCode(rooms), slots);
        rooms.set(r.code, r);
        return seat(ws, r, 0);
      }
      case 'join': {
        const r = rooms.get(String(msg.room ?? '').toUpperCase());
        if (!r) return send(ws, { t: 'error', reason: 'no such room' });
        const back = r.tokens.indexOf(msg.token ?? null);
        const s = msg.token && back >= 0 ? back : r.seats.findIndex((w, i) => !w && !r.tokens[i]);
        if (s < 0) return send(ws, { t: 'error', reason: 'room is full' });
        return seat(ws, r, s);
      }
      case 'input':
        if (here) here.pending.push({ seat: ws.data.seat, units: Array.isArray(msg.units) ? msg.units : [], command: msg.command });
        return;
      case 'hash_check': {
        if (!here) return;
        const seen = here.hashes.get(msg.tick) ?? new Map();
        seen.set(ws.data.seat, msg.hash);
        here.hashes.set(msg.tick, seen);
        if (new Set(seen.values()).size > 1) broadcast(here, { t: 'desync', tick: msg.tick, hashes: Object.fromEntries(seen) });
        if (here.hashes.size > 64) here.hashes.delete(here.hashes.keys().next().value);
        return;
      }
      case 'snapshot': {
        // Every seat sends one at the same turns; the first for a newer turn is kept.
        const turn = msg.turn | 0;
        if (here && turn > (here.snapshot?.turn ?? 0) && turn <= here.turns.length) here.snapshot = { turn, data: String(msg.data ?? '') };
        return;
      }
      default:
        send(ws, { t: 'error', reason: `unknown message ${msg.t}` });
    }
  };

  const server = Bun.serve({
    port,
    fetch(req, srv) {
      if (srv.upgrade(req, { data: {} })) return;
      return new Response('zugzug relay: connect with a WebSocket\n');
    },
    websocket: {
      message(ws, text) {
        let msg;
        try { msg = JSON.parse(text); } catch { return send(ws, { t: 'error', reason: 'not json' }); }
        handle(ws, msg);
      },
      close(ws) {
        const r = ws.data?.room && rooms.get(ws.data.room);
        if (!r) return;
        if (r.seats[ws.data.seat] === ws) r.seats[ws.data.seat] = null;
        broadcast(r, { t: 'roster', seats: roster(r) });
        if (r.seats.every(w => !w)) { clearInterval(r.timer); r.timer = null; }
      },
    },
  });
  return {
    port: server.port, rooms,
    stop() { for (const r of rooms.values()) clearInterval(r.timer); server.stop(true); },
  };
}

if (import.meta.main) {
  const relay = startRelay({ port: Number(process.env.PORT ?? 8787), log: console.log });
  console.log(`zugzug relay on ws://localhost:${relay.port}`);
}
