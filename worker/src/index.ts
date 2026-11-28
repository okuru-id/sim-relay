import { DurableObject } from "cloudflare:workers";
import { renderStatusPage, keyQrSvg } from "./ui";

export interface Env {
  PAIR: DurableObjectNamespace<Pair>;
}

const MAX_MESSAGE_BYTES = 64 * 1024;
const INVITE_TTL_MS = 10 * 60_000; // kode undangan antar perangkat, sekali pakai
const DEVICE_RE = /^[A-Za-z0-9_-]{1,64}$/;
const MEMBER = "member:";
const INVITE = "invite:";
const WINDOW_MS = 10_000; // kunci pasangan bergilir tiap 10 detik
const SESSION_TTL_MS = 30_000; // sesi halaman mati bila halaman tidak lagi meminta kunci
const SID_RE = /^[0-9a-f]{16,64}$/;
// Group id: one DO per family group. "pair" = the original single group (also the registry).
const GID_RE = /^(pair|[0-9a-f]{16})$/;
const REGISTRY = "pair";

export default {
  async fetch(req: Request, env: Env): Promise<Response> {
    const url = new URL(req.url);
    // Behind a TLS reverse proxy (Docker/Caddy) the Worker sees http://; trust the proxy's scheme.
    if (req.headers.get("x-forwarded-proto") === "https") url.protocol = "https:";
    const wsUrl = url.origin.replace(/^http/, "ws") + "/v1/ws";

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
      return Response.json({ key: pairKey, svg: keyQrSvg(pairKey, wsUrl) }, { headers: { "cache-control": "no-store" } });
    }
    if (req.method === "GET" && url.pathname === "/v1/health") {
      return Response.json({ ok: true, ts: Date.now() }, { headers: { "cache-control": "no-store" } });
    }

    if (url.pathname !== "/v1/ws") return new Response("not found", { status: 404 });
    if (req.headers.get("Upgrade") !== "websocket") return new Response("expected websocket", { status: 426 });

    // One DO per family group. Token = "<gid>.<secret>" (legacy tokens without a gid: group "pair").
    // A key is resolved by the registry: status-page key = a brand-new group, invite = its group.
    const deviceId = req.headers.get("x-device-id") ?? "";
    const token = req.headers.get("x-token");
    const key = req.headers.get("x-key");
    if (!DEVICE_RE.test(deviceId) || !(token || key)) return new Response("unauthorized", { status: 401 });
    const fwd = new Request(req);
    fwd.headers.delete("x-join"); // internal only
    let gid: string;
    if (key) {
      const g = await env.PAIR.getByName(REGISTRY).resolveKey(key.toLowerCase());
      if (!g) return new Response("unauthorized", { status: 401 });
      gid = g;
      fwd.headers.delete("x-token");
      fwd.headers.set("x-join", gid);
    } else {
      gid = token!.includes(".") ? token!.split(".")[0] : REGISTRY;
      if (!GID_RE.test(gid)) return new Response("unauthorized", { status: 401 });
    }
    return env.PAIR.getByName(gid).fetch(fwd);
  },
} satisfies ExportedHandler<Env>;

/**
 * Handshake headers:
 * - x-device-id: device id (socket tag).
 * - x-token: device token from an earlier `welcome` (normal reconnects), or
 * - x-key: join key — the rotating hex-32 from the status page QR (current or previous
 *   10 s window of an active page session), or a one-time invite code from a member device.
 *   A successful join answers with `{"type":"welcome","token"}`.
 * - x-device-name (URI-encoded), x-public-key: optional, shown to the other members.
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

interface Member {
  name: string;
  public_key: string;
  token_hash: string;
  joined_at: number;
  seen_at: number;
}

/**
 * Live relay for one family group (any number of devices).
 * Persisted: key seed, member registry (token hash, name, public key), pending invites,
 * and active page sessions (sid → last key request). Messages are never stored.
 */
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
    const url = new URL(req.url);
    if (url.pathname === "/internal/derive") {
      const sid = (url.searchParams.get("sid") ?? "").toLowerCase();
      if (!SID_RE.test(sid)) return new Response("bad sid", { status: 400 });
      const now = Date.now();
      await this.pruneSessions(now);
      await this.ctx.storage.put(`s:${sid}`, now);
      return Response.json({ key: await this.windowKey(sid, Math.floor(now / WINDOW_MS)) });
    }
    return this.join(req);
  }

  private async join(req: Request): Promise<Response> {
    const me = req.headers.get("x-device-id")!;
    const token = req.headers.get("x-token");
    const gid = req.headers.get("x-join"); // set by the Worker once the registry accepted the key
    const old = await this.ctx.storage.get<Member>(MEMBER + me);

    let newToken: string | null = null;
    if (token && old && (await this.sameKey(await sha(token), old.token_hash))) {
      // known device
    } else if (gid) {
      // join (or re-join): issue a fresh device token that names this group
      await this.ctx.storage.put("gid", gid);
      newToken = gid === REGISTRY ? hex(16) : `${gid}.${hex(16)}`;
    } else {
      return new Response("unauthorized", { status: 401 });
    }

    let name = old?.name ?? me;
    try {
      name = decodeURIComponent(req.headers.get("x-device-name") ?? "").slice(0, 40) || name;
    } catch {}
    const member: Member = {
      name,
      public_key: (req.headers.get("x-public-key") ?? "").slice(0, 200) || old?.public_key || "",
      token_hash: newToken ? await sha(newToken) : old!.token_hash,
      joined_at: old?.joined_at ?? Date.now(),
      seen_at: Date.now(),
    };
    await this.ctx.storage.put(MEMBER + me, member);

    // Replace any older socket of the same device.
    for (const s of this.ctx.getWebSockets(me)) s.close(4000, "replaced");
    const { 0: client, 1: server } = new WebSocketPair();
    this.ctx.acceptWebSocket(server, [me]);
    if (newToken) send(server, { type: "welcome", token: newToken });
    await this.broadcastMembers();
    return new Response(null, { status: 101, webSocket: client });
  }

  async webSocketMessage(ws: WebSocket, raw: string | ArrayBuffer) {
    if (typeof raw !== "string" || raw.length > MAX_MESSAGE_BYTES) return ws.close(1009, "too big");
    let msg: { type?: string; event_id?: string; to?: string; device_id?: string };
    try {
      msg = JSON.parse(raw);
    } catch {
      return ws.close(1003, "bad json");
    }
    const from = this.ctx.getTags(ws)[0];

    if (msg.type === "event" || msg.type === "ack") {
      // `to` = one device; no `to` = every other member (events only). `from` is always set here.
      if (msg.type === "ack" && !msg.to) return;
      const targets = msg.to ? this.open(msg.to) : this.others(from);
      if (!targets.length) {
        if (msg.type === "event") send(ws, { type: "peer_offline", event_id: msg.event_id, to: msg.to ?? null });
        return;
      }
      const out = JSON.stringify({ ...msg, from }); // payload is E2EE ciphertext (`c`); forwarded as-is
      for (const t of targets) t.send(out);
    } else if (msg.type === "invite") {
      // One-time join code for a new device, shown as a QR by this member.
      const code = hex(16);
      const expires_at = Date.now() + INVITE_TTL_MS;
      const gid = (await this.ctx.storage.get<string>("gid")) ?? REGISTRY;
      await this.env.PAIR.getByName(REGISTRY).addInvite(await sha(code), gid, expires_at);
      send(ws, { type: "invite", code, expires_at });
    } else if (msg.type === "remove" && msg.device_id && DEVICE_RE.test(msg.device_id)) {
      // Any member may remove any member (incl. itself = leave). The main device only while it's
      // offline (e.g. a lost phone or an old install that never left); then the next oldest leads.
      if (msg.device_id !== from && msg.device_id === (await this.mainId()) && this.open(msg.device_id).length) {
        return send(ws, { type: "error", message: "Perangkat utama sedang online, tidak bisa dikeluarkan" });
      }
      await this.ctx.storage.delete(MEMBER + msg.device_id);
      for (const s of this.ctx.getWebSockets(msg.device_id)) s.close(4001, "removed");
      await this.broadcastMembers();
    }
  }

  async webSocketClose(ws: WebSocket) {
    const me = this.ctx.getTags(ws)[0];
    // Closed because the same device reconnected: it is still online.
    if (this.open(me).some((s) => s !== ws)) return;
    const m = await this.ctx.storage.get<Member>(MEMBER + me);
    if (m) await this.ctx.storage.put(MEMBER + me, { ...m, seen_at: Date.now() });
    await this.broadcastMembers(ws);
  }

  async webSocketError(ws: WebSocket) {
    await this.webSocketClose(ws);
  }

  /** Sends every connected device the other members with their online state. */
  private async broadcastMembers(closing?: WebSocket) {
    const list = await this.members();
    const main = list[0]?.id;
    for (const s of this.ctx.getWebSockets()) {
      if (s === closing || s.readyState !== WebSocket.OPEN) continue;
      const me = this.ctx.getTags(s)[0];
      const devices = list
        .filter((d) => d.id !== me)
        .map(({ id, m }) => ({
          device_id: id,
          name: m.name,
          public_key: m.public_key,
          online: this.open(id).some((x) => x !== closing),
          seen_at: m.seen_at,
          main: id === main,
        }));
      send(s, { type: "members", devices, you_main: me === main, at: Date.now() });
    }
  }

  /** Members, oldest first. The oldest is the main device (the group's first phone). */
  private async members(): Promise<{ id: string; m: Member }[]> {
    const all = await this.ctx.storage.list<Member>({ prefix: MEMBER });
    return [...all].map(([k, m]) => ({ id: k.slice(MEMBER.length), m })).sort((a, b) => a.m.joined_at - b.m.joined_at);
  }

  private async mainId(): Promise<string | undefined> {
    return (await this.members())[0]?.id;
  }

  private open(id: string): WebSocket[] {
    return this.ctx.getWebSockets(id).filter((s) => s.readyState === WebSocket.OPEN);
  }

  private others(me: string): WebSocket[] {
    return this.ctx.getWebSockets().filter((s) => this.ctx.getTags(s)[0] !== me && s.readyState === WebSocket.OPEN);
  }

  /** Rotating key of any active status-page session (current or previous window). */
  private async pageKeyOk(presented: string): Promise<boolean> {
    const win = Math.floor(Date.now() / WINDOW_MS);
    for (const [sid] of await this.pruneSessions(Date.now())) {
      for (const w of [win, win - 1]) {
        if (await this.sameKey(presented, await this.windowKey(sid, w))) return true;
      }
    }
    return false;
  }

  /** Registry (RPC): join key -> group id. Status-page key = new group; invite = its group (single use). */
  async resolveKey(key: string): Promise<string | null> {
    if (await this.pageKeyOk(key)) return hex(8);
    const k = INVITE + (await sha(key));
    const v = await this.ctx.storage.get<number | { gid: string; exp: number }>(k);
    if (v === undefined) return null;
    await this.ctx.storage.delete(k);
    const { gid, exp } = typeof v === "number" ? { gid: REGISTRY, exp: v } : v; // number = legacy invite
    return exp > Date.now() ? gid : null;
  }

  /** Registry (RPC): store a member's one-time invite for its group. */
  async addInvite(hash: string, gid: string, exp: number) {
    const now = Date.now();
    for (const [k, v] of await this.ctx.storage.list<number | { exp: number }>({ prefix: INVITE })) {
      if ((typeof v === "number" ? v : v.exp) <= now) await this.ctx.storage.delete(k);
    }
    await this.ctx.storage.put(INVITE + hash, { gid, exp });
  }

  /** Buang sesi kedaluwarsa; kembalikan sesi aktif [sid, terakhir meminta kunci]. */
  private async pruneSessions(now: number): Promise<Array<[string, number]>> {
    const stale: string[] = [];
    const active: Array<[string, number]> = [];
    for (const [key, touched] of await this.ctx.storage.list({ prefix: "s:" })) {
      if (now - (touched as number) > SESSION_TTL_MS) stale.push(key);
      else active.push([key.slice(2), touched as number]);
    }
    if (stale.length) await this.ctx.storage.delete(stale);
    return active;
  }

  private seedPromise?: Promise<string>;

  private seed(): Promise<string> {
    return (this.seedPromise ??= this.ctx.storage.get<string>("seed").then((s) => s ?? ""));
  }

  /** hex-32 = 16 byte pertama dari SHA-256(seed:sid:windowIndex). */
  private async windowKey(sid: string, win: number): Promise<string> {
    const data = new TextEncoder().encode(`${await this.seed()}:${sid}:${win}`);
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

async function sha(s: string): Promise<string> {
  const d = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(s));
  return Array.from(new Uint8Array(d), (b) => b.toString(16).padStart(2, "0")).join("");
}

function hex(bytes: number): string {
  return Array.from(crypto.getRandomValues(new Uint8Array(bytes)), (b) => b.toString(16).padStart(2, "0")).join("");
}

function send(ws: WebSocket, obj: unknown) {
  try {
    ws.send(JSON.stringify(obj));
  } catch {}
}
