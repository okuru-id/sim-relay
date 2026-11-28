import { DurableObject } from "cloudflare:workers";
import { renderStatusPage } from "./ui";

export interface Env {
  PAIR: DurableObjectNamespace<Pair>;
  /** JSON: {"<deviceId>": "<base64 SPKI P-256 public key>"} — exactly two devices. */
  DEVICE_KEYS: string;
}

const MAX_SKEW_MS = 60_000;
const MAX_MESSAGE_BYTES = 64 * 1024;
const FORWARDED = new Set(["event", "ack"]);

export default {
  async fetch(req: Request, env: Env): Promise<Response> {
    const url = new URL(req.url);

    // Halaman status sederhana (tanpa data perangkat) + health check untuk UI.
    if (req.method === "GET" && url.pathname === "/") {
      return new Response(renderStatusPage(url.origin), {
        headers: { "content-type": "text/html; charset=utf-8", "cache-control": "no-store" },
      });
    }
    if (req.method === "GET" && url.pathname === "/v1/health") {
      return Response.json({ ok: true, ts: Date.now() }, { headers: { "cache-control": "no-store" } });
    }

    if (url.pathname !== "/v1/ws") return new Response("not found", { status: 404 });
    if (req.headers.get("Upgrade") !== "websocket") return new Response("expected websocket", { status: 426 });

    const deviceId = await authenticate(req, env);
    if (!deviceId) return new Response("unauthorized", { status: 401 });

    // One pair per deployment, so one DO instance.
    const fwd = new Request(req);
    fwd.headers.set("x-device-id", deviceId);
    return env.PAIR.getByName("pair").fetch(fwd);
  },
} satisfies ExportedHandler<Env>;

/**
 * Headers: x-device-id, x-timestamp (ms), x-signature (base64 ECDSA P-256/SHA-256, DER or raw)
 * over "GET /v1/ws\n<deviceId>\n<timestamp>".
 */
async function authenticate(req: Request, env: Env): Promise<string | null> {
  const id = req.headers.get("x-device-id");
  const ts = req.headers.get("x-timestamp");
  const sig = req.headers.get("x-signature");
  if (!id || !ts || !sig) return null;
  if (Math.abs(Date.now() - Number(ts)) > MAX_SKEW_MS) return null;

  const keys: Record<string, string> = JSON.parse(env.DEVICE_KEYS || "{}");
  const spki = keys[id];
  if (!spki) return null;

  try {
    const key = await crypto.subtle.importKey("spki", b64(spki), { name: "ECDSA", namedCurve: "P-256" }, false, ["verify"]);
    const data = new TextEncoder().encode(`GET /v1/ws\n${id}\n${ts}`);
    const ok = await crypto.subtle.verify({ name: "ECDSA", hash: "SHA-256" }, key, toRawSig(b64(sig)), data);
    return ok ? id : null;
  } catch {
    return null;
  }
}

/** Live relay between the two devices. Memory only: never touches ctx.storage. */
export class Pair extends DurableObject<Env> {
  constructor(ctx: DurableObjectState, env: Env) {
    super(ctx, env);
    // Answered by the runtime without waking the DO.
    ctx.setWebSocketAutoResponse(new WebSocketRequestResponsePair("ping", "pong"));
  }

  async fetch(req: Request): Promise<Response> {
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

function b64(s: string): Uint8Array {
  return Uint8Array.from(atob(s), (c) => c.charCodeAt(0));
}

/** Android's SHA256withECDSA emits DER; WebCrypto wants raw r||s (64 bytes). */
function toRawSig(sig: Uint8Array): Uint8Array {
  if (sig.length === 64 || sig[0] !== 0x30) return sig;
  let i = 2;
  const read = () => {
    i++; // 0x02
    const len = sig[i++];
    let v = sig.slice(i, i + len);
    i += len;
    while (v.length > 32 && v[0] === 0) v = v.slice(1);
    const out = new Uint8Array(32);
    out.set(v, 32 - v.length);
    return out;
  };
  const r = read();
  const s = read();
  const raw = new Uint8Array(64);
  raw.set(r);
  raw.set(s, 32);
  return raw;
}
