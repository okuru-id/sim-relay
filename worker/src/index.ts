import { DurableObject } from "cloudflare:workers";
import { renderStatusPage, keyQrSvg } from "./ui";

export interface Env {
  PAIR: DurableObjectNamespace<Pair>;
}

const MAX_MESSAGE_BYTES = 64 * 1024;
const FORWARDED = new Set(["event", "ack"]);
const WINDOW_MS = 10_000; // kunci pasangan bergilir tiap 10 detik
const SESSION_TTL_MS = 30_000; // sesi halaman mati bila halaman tidak lagi meminta kunci
const SID_RE = /^[0-9a-f]{16,64}$/;

export default {
  async fetch(req: Request, env: Env): Promise<Response> {
    const url = new URL(req.url);

    // Halaman status sederhana (QR kunci dirender oleh JS via /v1/key) + health.
    if (req.method === "GET" && url.pathname === "/") {
      return new Response(renderStatusPage(url.origin), {
        headers: { "content-type": "text/html; charset=utf-8", "cache-control": "no-store" },
      });
    }
    if (req.method === "GET" && url.pathname === "/v1/key") {
      const sid = (url.searchParams.get("sid") ?? "").toLowerCase();
      if (!SID_RE.test(sid)) return new Response("bad sid", { status: 400 });
      const pairKey = await sessionKey(env.PAIR.getByName("pair"), sid);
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

    const deviceId = req.headers.get("x-device-id");
    const key = req.headers.get("x-key");
    if (!deviceId || !key) return new Response("unauthorized", { status: 401 });
    if (!(await acceptKey(stub, key))) return new Response("unauthorized", { status: 401 });

    const fwd = new Request(req);
    fwd.headers.set("x-device-id", deviceId);
    return stub.fetch(fwd);
  },
} satisfies ExportedHandler<Env>;

/**
 * Headers: x-device-id (pengenal perangkat, untuk tagging socket di DO) dan
 * x-key (kunci bergilir hex-32 dari QR salah satu sesi halaman aktif; valid
 * untuk jendela berjalan atau satu sebelumnya).
 */

/** Kunci jendela berjalan untuk sesi halaman (sid); sekaligus menjaga sesi tetap aktif. */
async function sessionKey(stub: DurableObjectStub<Pair>, sid: string): Promise<string | null> {
  try {
    const res = await stub.fetch(new Request("https://pair.internal/internal/derive?sid=" + sid));
    if (!res.ok) return null;
    const { key } = (await res.json()) as { key?: string };
    return key ?? null;
  } catch {
    return null;
  }
}

/** Terima kunci bila ada sesi halaman aktif yang cocok. */
async function acceptKey(stub: DurableObjectStub<Pair>, key: string): Promise<boolean> {
  try {
    const res = await stub.fetch(new Request("https://pair.internal/internal/accept", { method: "POST", body: key }));
    if (!res.ok) return false;
    const { ok } = (await res.json()) as { ok?: boolean };
    return ok === true;
  } catch {
    return false;
  }
}

/** Live relay between the two devices. Persisted data: the key seed only; active page sessions live in memory. */
export class Pair extends DurableObject<Env> {
  /** Sesi halaman aktif (sid → terakhir meminta kunci), memory only. */
  private sessions = new Map<string, number>();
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
    const url = new URL(req.url);
    if (url.pathname === "/internal/derive") {
      const sid = (url.searchParams.get("sid") ?? "").toLowerCase();
      if (!SID_RE.test(sid)) return new Response("bad sid", { status: 400 });
      this.pruneSessions();
      this.sessions.set(sid, Date.now());
      return Response.json({ key: await this.windowKey(sid, Math.floor(Date.now() / WINDOW_MS)) });
    }
    if (url.pathname === "/internal/accept") {
      const presented = await req.text();
      this.pruneSessions();
      const win = Math.floor(Date.now() / WINDOW_MS);
      let ok = false;
      for (const sid of this.sessions.keys()) {
        for (const w of [win, win - 1]) {
          if (await this.sameKey(presented, await this.windowKey(sid, w))) {
            ok = true;
            break;
          }
        }
        if (ok) break;
      }
      return Response.json({ ok });
    }
    const me = req.headers.get("x-device-id")!;;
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

  private pruneSessions() {
    const now = Date.now();
    for (const [sid, touched] of this.sessions) {
      if (now - touched > SESSION_TTL_MS) this.sessions.delete(sid);
    }
  }

  /** hex-32 = 16 byte pertama dari SHA-256(seed:sid:windowIndex). */
  private async windowKey(sid: string, win: number): Promise<string> {
    const seed = (await this.ctx.storage.get<string>("seed")) ?? "";
    const data = new TextEncoder().encode(`${seed}:${sid}:${win}`);
    const digest = await crypto.subtle.digest("SHA-256", data);
    return Array.from(new Uint8Array(digest).subarray(0, 16), (b) => b.toString(16).padStart(2, "0")).join("");
  }

  private async sameKey(presented: string, derived: string): Promise<boolean> {
    const enc = new TextEncoder();
    const [a, b] = await Promise.all([
      crypto.subtle.digest("SHA-256", enc.encode(presented)),
      crypto.subtle.digest("SHA-256", enc.encode(derived)),
    ]);
    return crypto.subtle.timingSafeEqual(a, b);
  }
}

function send(ws: WebSocket, obj: unknown) {
  try {
    ws.send(JSON.stringify(obj));
  } catch {}
}
