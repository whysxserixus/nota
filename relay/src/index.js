// Nota "Listen along" – a go-between for the host and the guests. A room = a Durable Object
// (SQLite-backed), connections use the WebSocket Hibernation API: while nobody sends
// anything, the object sleeps and does not use up the duration limit.

import { DurableObject } from "cloudflare:workers";
// Landing page for "Listen along" links: the room code is in the fragment, it never gets here.
import LISTEN_PAGE from "./listen.html";

const MAX_GUESTS = 50;
const MAX_MESSAGE = 4096;
const MAX_BODY = 1024;
// A room without a host (or whose host never connected) lives this long, then disappears.
const ROOM_TTL = 10 * 60 * 1000;
// Token bucket per connection: 10 messages at once, then 2 per second.
const BURST = 10;
const REFILL_MS = 500;
const STRIKES = 20;
const CODE = /^[A-Za-z0-9_-]{22,64}$/;
const VIDEO_ID = /^[A-Za-z0-9_-]{1,20}$/;
// After calibration the host's clock differs from ours by milliseconds; anything more is
// not trusted.
const CLOCK_SLACK = 10_000;
const OPEN = 1;
// "Where you left off" sync: the state lives for 30 days without updates, then disappears.
const SYNC_TTL = 30 * 24 * 60 * 60 * 1000;

const b64url = (bytes) => btoa(String.fromCharCode(...bytes)).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
const random = (n) => b64url(crypto.getRandomValues(new Uint8Array(n)));
const hash = async (text) => b64url(new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text))));
const text = (value, max) => (typeof value === "string" ? value.replace(/[\u0000-\u001f]/g, " ").trim().slice(0, max) : "");
const json = (data, status = 200) => new Response(JSON.stringify(data), { status, headers: { "content-type": "application/json" } });

function cleanState(raw, now) {
  if (!raw || typeof raw !== "object") return null;
  const videoId = typeof raw.videoId === "string" ? raw.videoId : "";
  const positionMs = Number(raw.positionMs);
  if (!VIDEO_ID.test(videoId) || !Number.isFinite(positionMs) || positionMs < 0 || positionMs > 86_400_000) return null;
  const sentAt = Number(raw.sentAt);
  const cover = typeof raw.cover === "string" && raw.cover.startsWith("https://") && raw.cover.length <= 512 ? raw.cover : "";
  return {
    videoId,
    title: text(raw.title, 200),
    artist: text(raw.artist, 200),
    cover,
    positionMs: Math.round(positionMs),
    playing: raw.playing === true,
    sentAt: Number.isFinite(sentAt) && Math.abs(sentAt - now) <= CLOCK_SLACK ? Math.round(sentAt) : now,
  };
}

// State for the "where you left off" sync (one track + position per account).
function cleanSyncState(raw, now) {
  if (!raw || typeof raw !== "object") return null;
  const videoId = typeof raw.videoId === "string" ? raw.videoId : "";
  const positionMs = Number(raw.positionMs);
  if (!VIDEO_ID.test(videoId) || !Number.isFinite(positionMs) || positionMs < 0 || positionMs > 86_400_000) return null;
  const durationMs = Number(raw.durationMs);
  const offsetMs = Number(raw.offsetMs);
  const cover = typeof raw.cover === "string" && raw.cover.startsWith("https://") && raw.cover.length <= 512 ? raw.cover : "";
  return {
    videoId,
    title: text(raw.title, 200),
    artist: text(raw.artist, 200),
    cover,
    positionMs: Math.round(positionMs),
    durationMs: Number.isFinite(durationMs) && durationMs >= 0 ? Math.round(durationMs) : 0,
    paused: raw.paused === true,
    offsetMs: Number.isFinite(offsetMs) ? Math.round(Math.max(-60_000, Math.min(60_000, offsetMs))) : 0,
    device: text(raw.device, 32),
    updatedAt: now,
  };
}

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    if (url.pathname === "/sync") {
      const auth = request.headers.get("authorization") || "";
      const key = auth.startsWith("Bearer ") ? auth.slice(7) : "";
      if (!CODE.test(key)) return new Response("unauthorized", { status: 401 });
      const stub = env.SYNC.get(env.SYNC.idFromName(await hash("sync:" + key)));
      if (request.method === "GET") {
        const state = await stub.read();
        return state ? json(state) : new Response(null, { status: 204 });
      }
      if (request.method === "PUT") {
        if (Number(request.headers.get("content-length") || 0) > MAX_BODY) return new Response("too large", { status: 413 });
        const clean = cleanSyncState(await request.json().catch(() => ({})), Date.now());
        if (!clean) return new Response("bad state", { status: 400 });
        await stub.write(clean);
        return json({ ok: true });
      }
      return new Response("method not allowed", { status: 405 });
    }
    if (url.pathname === "/rooms") {
      if (request.method !== "POST") return new Response("method not allowed", { status: 405 });
      if (Number(request.headers.get("content-length") || 0) > MAX_BODY) return new Response("too large", { status: 413 });
      const body = await request.json().catch(() => ({}));
      const room = random(16);
      const secret = random(32);
      await env.ROOMS.get(env.ROOMS.idFromName(room)).init(await hash(secret), text(body && body.name, 32));
      return json({ room, secret });
    }
    const match = url.pathname.match(/^\/rooms\/([^/]+)\/ws$/);
    if (match && CODE.test(match[1])) {
      if (request.headers.get("Upgrade") !== "websocket") return new Response("expected websocket", { status: 426 });
      return env.ROOMS.get(env.ROOMS.idFromName(match[1])).fetch(request);
    }
    if (url.pathname === "/") return new Response("Nota listen-along relay\n");
    if (url.pathname === "/listen" || url.pathname === "/listen/") {
      return new Response(LISTEN_PAGE, {
        headers: {
          "content-type": "text/html; charset=utf-8",
          "cache-control": "public, max-age=300",
          "referrer-policy": "no-referrer",
          "x-content-type-options": "nosniff",
        },
      });
    }
    return new Response("not found", { status: 404 });
  },
};

export class Room extends DurableObject {
  async init(secretHash, name) {
    if (await this.ctx.storage.get("secret")) throw new Error("room exists");
    await this.ctx.storage.put({ secret: secretHash, name, state: null });
    await this.ctx.storage.setAlarm(Date.now() + ROOM_TTL);
  }

  async fetch(request) {
    const secret = await this.ctx.storage.get("secret");
    if (!secret) return new Response("no such room", { status: 404 });
    const auth = request.headers.get("Authorization") || "";
    const host = auth.startsWith("Bearer ");
    if (host && (await hash(auth.slice(7))) !== secret) return new Response("forbidden", { status: 403 });
    if (!host && this.guests().length >= MAX_GUESTS) return new Response("room is full", { status: 429 });

    const [client, server] = Object.values(new WebSocketPair());
    const now = Date.now();
    if (host) {
      for (const old of this.ctx.getWebSockets("host")) old.close(4000, "replaced");
      this.ctx.acceptWebSocket(server, ["host"]);
      server.serializeAttachment({ tokens: BURST, at: now, strikes: 0 });
      await this.ctx.storage.deleteAlarm();
      this.send(server, { t: "welcome", role: "host", listeners: this.guests().length, now });
      this.broadcast({ t: "host", online: true, now });
    } else {
      this.ctx.acceptWebSocket(server, ["guest"]);
      server.serializeAttachment({ tokens: BURST, at: now, strikes: 0 });
      const stored = await this.ctx.storage.get(["name", "state"]);
      this.send(server, { t: "welcome", role: "guest", name: stored.get("name") || "", state: stored.get("state") || null, host: this.hostOnline(), now });
      this.notifyHost();
    }
    return new Response(null, { status: 101, webSocket: client });
  }

  async webSocketMessage(ws, message) {
    const size = typeof message === "string" ? new TextEncoder().encode(message).length : message.byteLength;
    if (size > MAX_MESSAGE) return ws.close(1009, "message too large");
    if (!this.allow(ws)) return;
    let msg;
    try {
      msg = JSON.parse(typeof message === "string" ? message : new TextDecoder().decode(message));
    } catch (_) {
      return;
    }
    const now = Date.now();
    if (!msg || typeof msg !== "object") return;
    if (msg.t === "ping") {
      return this.send(ws, { t: "pong", c: Number.isFinite(msg.c) ? msg.c : 0, now });
    }
    if (!this.ctx.getTags(ws).includes("host")) {
      return this.send(ws, { t: "error", error: "read-only" });
    }
    if (msg.t === "state") {
      const state = cleanState(msg.state, now);
      if (!state) return this.send(ws, { t: "error", error: "bad state" });
      await this.ctx.storage.put("state", state);
      this.broadcast({ t: "state", state, now });
    } else if (msg.t === "end") {
      await this.close();
    }
  }

  async webSocketClose(ws, code) {
    try {
      ws.close(code === 1005 || code === 1006 ? 1000 : code, "bye");
    } catch (_) {}
    await this.gone(ws);
  }

  async webSocketError(ws) {
    await this.gone(ws);
  }

  async alarm() {
    if (this.hostOnline()) return;
    await this.close();
  }

  async gone(ws) {
    if (!this.ctx.getTags(ws).includes("host")) return this.notifyHost(ws);
    if (this.hostOnline(ws) || !(await this.ctx.storage.get("secret"))) return;
    this.broadcast({ t: "host", online: false, now: Date.now() });
    await this.ctx.storage.setAlarm(Date.now() + ROOM_TTL);
  }

  async close() {
    this.broadcast({ t: "end" });
    for (const ws of this.ctx.getWebSockets()) {
      try {
        ws.close(1000, "room closed");
      } catch (_) {}
    }
    await this.ctx.storage.deleteAlarm();
    await this.ctx.storage.deleteAll();
  }

  /** The token bucket is in the socket attachment: it survives the object's sleep. */
  allow(ws) {
    const now = Date.now();
    const bucket = ws.deserializeAttachment() || { tokens: BURST, at: now, strikes: 0 };
    bucket.tokens = Math.min(BURST, bucket.tokens + (now - bucket.at) / REFILL_MS);
    bucket.at = now;
    const ok = bucket.tokens >= 1;
    if (ok) bucket.tokens -= 1;
    else bucket.strikes += 1;
    ws.serializeAttachment(bucket);
    if (!ok) {
      if (bucket.strikes > STRIKES) ws.close(1008, "rate limit");
      else this.send(ws, { t: "error", error: "rate limit" });
    }
    return ok;
  }

  guests(except) {
    return this.ctx.getWebSockets("guest").filter((ws) => ws !== except && ws.readyState === OPEN);
  }

  hostOnline(except) {
    return this.ctx.getWebSockets("host").some((ws) => ws !== except && ws.readyState === OPEN);
  }

  notifyHost(except) {
    const listeners = this.guests(except).length;
    for (const ws of this.ctx.getWebSockets("host")) this.send(ws, { t: "listeners", listeners, now: Date.now() });
  }

  broadcast(msg) {
    const data = JSON.stringify(msg);
    for (const ws of this.ctx.getWebSockets("guest")) {
      try {
        ws.send(data);
      } catch (_) {}
    }
  }

  send(ws, msg) {
    try {
      ws.send(JSON.stringify(msg));
    } catch (_) {}
  }
}

// "Where you left off" sync: one state per account. The object name = hash(key), so it cannot be found
// without the key.
export class Sync extends DurableObject {
  async write(state) {
    await this.ctx.storage.put("state", state);
    await this.ctx.storage.setAlarm(Date.now() + SYNC_TTL);
  }

  async read() {
    return (await this.ctx.storage.get("state")) || null;
  }

  async alarm() {
    await this.ctx.storage.deleteAll();
  }
}
