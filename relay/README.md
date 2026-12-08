# Nota listen-along relay

Cloudflare Worker + one Durable Object per room (SQLite-backed, so it runs on the free plan), using the WebSocket Hibernation API: an idle room sleeps and costs nothing. The relay keeps only the room's host-secret hash, the host's display name and the last playback state; it writes no logs (`observability` is off).

## Protocol

- `POST /rooms` `{"name": "…"}` → `{"room": "<code>", "secret": "<host secret>"}`. The code is 128 random bits (base64url), the secret 256 bits; the room stores only `SHA-256(secret)`.
- `GET /rooms/<code>/ws` (WebSocket upgrade). With `Authorization: Bearer <secret>` you are the host, without it a read-only guest. Errors before the upgrade: `404` no such room, `403` wrong secret, `429` room is full.
- Every server message carries `now` (server time, ms) for clock calibration.
- `GET /listen#<code>` – the landing page shared in "Listen along" links (`src/listen.html`, bundled as a text module): it opens `nota://listen/<code>` or, if Nota isn't installed, offers the download. The code stays in the fragment and never reaches the relay.

Host → relay:

- `{"t":"state","state":{videoId,title,artist,cover,positionMs,playing,sentAt}}` – `sentAt` is server time (host calibrates with ping/pong); more than 10 s off and the relay substitutes its own time. Sent on every change plus a heartbeat every 30 s.
- `{"t":"end"}` – closes the room for everyone.

Anyone → relay: `{"t":"ping","c":<client ms>}` → `{"t":"pong","c":…,"now":…}`.

Relay → guests: `welcome {name, state, host, now}` (last state immediately), `state {state, now}`, `host {online}`, `end`. Relay → host: `welcome {listeners}`, `listeners {listeners}`. A guest that tries to publish gets `{"t":"error","error":"read-only"}`.

Limits: 50 guests per room, 4 KB per message (larger closes the socket with 1009), 10 messages burst then 2/s per socket (`rate limit` error, 20 violations close with 1008), room deleted 10 minutes after the host disconnects (or if the host never connects).

## Develop and deploy

```
cd relay
npx wrangler dev            # http://127.0.0.1:8787
npx wrangler login          # once
npx wrangler deploy         # https://nota-listen.notaplayer.workers.dev
```

The deployed relay is `https://nota-listen.notaplayer.workers.dev` (`DEFAULT_RELAY` in `src/listen.rs`). A fork deploying its own copy gets `https://nota-listen.<its subdomain>.workers.dev` – put that into `DEFAULT_RELAY`, or set `"listen_relay"` in Nota's `config.json` to use it without rebuilding.
