import { DurableObject } from "cloudflare:workers";
import { renderStatusPage, keyQrSvg } from "./ui";

export interface Env {
  PAIR: DurableObjectNamespace<Pair>;
}

const MAX_MESSAGE_BYTES = 64 * 1024;
const FORWARDED = new Set(["event", "ack"]);
const WINDOW_MS = 10_000; // kunci pasangan bergilir tiap 10 detik

export default {
  async fetch(req: Request, env: Env): Promise<Response> {
    const url = new URL(req.url);

    // Halaman status sederhana (QR kunci + info) + health & kunci bergilir untuk UI.
    if (req.method === "GET" && url.pathname === "/") {
      const pairKey = await currentKey(env.PAIR.getByName("pair"));
      if (!pairKey) return new Response("relay key unavailable", { status: 500 });
      return new Response(renderStatusPage(url.origin, pairKey), {
        headers: { "content-type": "text/html; charset=utf-8", "cache-control": "no-store" },
      });
    }
    if (req.method === "GET" && url.pathname === "/v1/key") {
      const pairKey = await currentKey(env.PAIR.getByName("pair"));
      if (!pairKey) return new Response("relay key unavailable", { status: 500 });
      return Response.json({ key: pairKey, svg: keyQrSvg(pairKey) }, { headers: { "cache-control": "no-store" } });
    }
    if (req.method === "GET" && url.pathname === "/v1/health") {
      return Response.json({ ok: true, ts: Date.now() }, { headers: { "cache-control": "no-store" } });
    }

    if (url.pathname !== "/v1/ws") return new Response("not found", { status: 404 });
    if (req.headers.get("Upgrade") !== "websocket") return new Response("expected websocket", { status: 426 });

    // One pair per deployment, so one DO instance.
    const stub = env.PAIR.getByName("pair");
    const seed = await seedOf(stub);
    if (!seed) return new Response("relay key unavailable", { status: 500 });

    const deviceId = req.headers.get("x-device-id");
    const key = req.headers.get("x-key");
    if (!deviceId || !key) return new Response("unauthorized", { status: 401 });
    if (!(await acceptKey(key, seed))) return new Response("unauthorized", { status: 401 });

    const fwd = new Request(req);
    fwd.headers.set("x-device-id", deviceId);
    return stub.fetch(fwd);
  },
} satisfies ExportedHandler<Env>;

/**
 * Headers: x-device-id (pengenal perangkat, untuk tagging socket di DO) dan
 * x-key (kunci bergilir hex-32 dari QR di halaman "/"; valid 2 jendela).
 */
async function seedOf(stub: DurableObjectStub<Pair>): Promise<string | null> {
  try {
    const res = await stub.fetch(new Request("https://pair.internal/internal/seed"));
    if (!res.ok) return null;
    const { seed } = (await res.json()) as { seed?: string };
    return seed ?? null;
  } catch {
    return null;
  }
}

/** Kunci jendela waktu berjalan, ditampilkan sebagai QR. */
async function currentKey(stub: DurableObjectStub<Pair>): Promise<string | null> {
  const seed = await seedOf(stub);
  return seed ? windowKey(seed, Math.floor(Date.now() / WINDOW_MS)) : null;
}

/** hex-32 = 16 byte pertama dari SHA-256(seed:windowIndex). */
function windowKey(seed: string, win: number): Promise<string> {
  const data = new TextEncoder().encode(`${seed}:${win}`);
  return crypto.subtle
    .digest("SHA-256", data)
    .then((digest) => Array.from(new Uint8Array(digest).subarray(0, 16), (b) => b.toString(16).padStart(2, "0")).join(""));
}

/** Terima kunci jendela berjalan atau satu jendela sebelumnya (jeda scan→connect). */
async function acceptKey(key: string, seed: string): Promise<boolean> {
  const enc = new TextEncoder();
  const given = await crypto.subtle.digest("SHA-256", enc.encode(key));
  const win = Math.floor(Date.now() / WINDOW_MS);
  for (const w of [win, win - 1]) {
    const derived = await windowKey(seed, w);
    const want = await crypto.subtle.digest("SHA-256", enc.encode(derived));
    if (crypto.subtle.timingSafeEqual(given, want)) return true;
  }
  return false;
}

/** Live relay between the two devices. Only persisted data: the key seed. */
export class Pair extends DurableObject<Env> {
  constructor(ctx: DurableObjectState, env: Env) {
    super(ctx, env);
    // Answered by the runtime without waking the DO.
    ctx.setWebSocketAutoResponse(new WebSocketRequestResponsePair("ping", "pong"));
    // Seed kunci dibuat sekali saja (hex-32); kunci QR diturunkan darinya per jendela 10 detik.
    ctx.blockConcurrencyWhile(async () => {
      if (!(await ctx.storage.get<string>("seed"))) {
        const bytes = crypto.getRandomValues(new Uint8Array(16));
        const seed = Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
        await ctx.storage.put("seed", seed);
      }
    });
  }

  async fetch(req: Request): Promise<Response> {
    if (new URL(req.url).pathname === "/internal/seed") {
      return Response.json({ seed: await this.ctx.storage.get<string>("seed") });
    }
    const me = req.headers.get("x-device-id")!;
    // Replace any older socket of the same device.
    for (const old of this.ctx.getWebSockets(me)) old.close(4000, "replaced");

    const { 0: client, 1: server } = new WebSocketPair();
    this.ctx.acceptWebSocket(server, [me]);

    const peer = this.peerSocket(me);
    send(server, { type: "presence", online: !!peer, at: Date.now() });
    if (peer) send(peer, { type: "presence", online: true, at: Date.now() });

    return new Response(null, { status: 101, webSocket: client });
  }

  async webSocketMessage(ws: WebSocket, raw: string | ArrayBuffer) {
    if (typeof raw !== "string" || raw.length > MAX_MESSAGE_BYTES) return ws.close(1009, "too big");
    let msg: { type?: string; event_id?: string };
    try {
      msg = JSON.parse(raw);
    } catch {
      return ws.close(1003, "bad json");
    }
    if (!msg.type || !FORWARDED.has(msg.type)) return;

    const peer = this.peerSocket(this.ctx.getTags(ws)[0]);
    if (peer) peer.send(raw); // payload is E2EE ciphertext; forwarded as-is
    else if (msg.type === "event") send(ws, { type: "peer_offline", event_id: msg.event_id });
  }

  async webSocketClose(ws: WebSocket) {
    const me = this.ctx.getTags(ws)[0];
    // Closed because the same device reconnected: it is still online.
    if (this.ctx.getWebSockets(me).some((s) => s !== ws && s.readyState === WebSocket.OPEN)) return;
    const peer = this.peerSocket(me);
    if (peer) send(peer, { type: "presence", online: false, at: Date.now() });
  }

  async webSocketError(ws: WebSocket) {
    await this.webSocketClose(ws);
  }

  private peerSocket(me: string): WebSocket | undefined {
    return this.ctx.getWebSockets().find((s) => this.ctx.getTags(s)[0] !== me && s.readyState === WebSocket.OPEN);
  }
}

function send(ws: WebSocket, obj: unknown) {
  try {
    ws.send(JSON.stringify(obj));
  } catch {}
}
