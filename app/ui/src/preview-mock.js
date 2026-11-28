// Browser-only preview (vite dev): fakes the Tauri API with sample data. Inert inside the app,
// where Tauri injects window.__TAURI__ before any script runs.
if (!window.__TAURI__) {
  const now = Date.now();
  const listeners = {};
  const members = [
    { device_id: "hp-istri", name: "HP Istri", public_key: "MFkw…", online: true, seen_at: now - 60000, main: true, fingerprint: "3F2A 91C4 0B7E" },
    { device_id: "hp-anak", name: "HP Anak", public_key: "MFkw…", online: false, seen_at: now - 3 * 3600e3, fingerprint: "A81D 44F0 9C21" },
  ];
  const status = { connected: true, last_connected: now - 120000, last_error: null, outbox: 0, joined: true, members, fingerprint: "7C10 E2B9 55AD" };
  const settings = { relay_url: "wss://simrelay.contoh.workers.dev/v1/ws", device_id: "hp-a51", name: "HP Kurob", public_key: "MFkw…(contoh)", share_location: false, loc_every_min: 60, share_status: true, paused: false };
  const statuses = { "hp-a51": { batt: 64, charging: false, net: "wifi", sim: true, bg_ok: false, maker: "samsung", at: now }, "hp-istri": { batt: 18, charging: false, net: "cell", signal: 3, at: now - 5 * 60e3 } };
  let places = [{ id: "p1", name: "Rumah", lat: -6.2297, lon: 106.8295, r: 250 }];
  const sent = [
    { event_id: "t1", sender: "BANK XYZ", body: "OTP: 482913 untuk login.", at: now - 3 * 60e3, status: "delivered" },
    { event_id: "t2", sender: "Telkomsel", body: "Kuota Anda hampir habis.", at: now - 30 * 60e3, status: "pending" },
  ];
  const locations = { "hp-istri": { lat: -6.2297, lon: 106.8295, acc: 18, at: now - 4 * 60000 }, "hp-anak": { off: true, at: now - 3 * 3600e3 } };
  const sims = [
    { sub_id: 1, slot: 1, label: "Telkomsel", carrier: "Telkomsel" },
    { sub_id: 2, slot: 2, label: "XL", carrier: "XL Axiata" },
  ];
  let targets = [2];
  let inbox = [
    { event_id: "s1", sender: "BANK XYZ", body: "OTP: 739104 untuk verifikasi transaksi. Berlaku 5 menit.", sim_label: "SIM 2 · XL", at: now - 2 * 60e3, read: false },
    { event_id: "s2", sender: "Telkomsel", body: "Paket Internet 10 GB Anda sudah aktif. Berlaku 30 hari.", sim_label: "SIM 2 · XL", at: now - 80 * 60e3, read: false },
    { event_id: "a1", sender: "Baterai HP Istri 18%", body: "Baterai HP Istri tinggal 18%. Ingatkan untuk mengisi daya.", sim_label: "Baterai", at: now - 10 * 60e3, read: false },
    { event_id: "a2", sender: "HP Anak offline", body: "HP Anak tidak terhubung ke relay lebih dari 45 menit.", sim_label: "Sistem", at: now - 2 * 3600e3, read: true },
    { event_id: "s3", sender: "PLN", body: "Tagihan listrik bulan ini sebesar Rp***.***. Bayar sebelum tanggal 20.", sim_label: "SIM 2 · XL", at: now - 5 * 3600e3, read: true },
  ];
  const emit = (name, payload) => (listeners[name] || []).forEach((f) => f({ payload }));
  window.__TAURI__ = {
    core: {
      invoke: async (cmd, args) => {
        switch (cmd) {
          case "get_settings": return settings;
          case "get_status": return status;
          case "save_settings": Object.assign(settings, { relay_url: args.relayUrl, device_id: args.deviceId, name: args.name }); return null;
          case "invite": return JSON.stringify({ t: "simrelay-join", v: 2, u: settings.relay_url, k: "0123456789abcdef0123456789abcdef" });
          case "apply_qr":
            if (/^[0-9a-f]{32}$/i.test(args.text.trim())) return "joining";
            try { const v = JSON.parse(args.text); if (v.t !== "simrelay-join") throw 0; return "joining"; } catch { throw "QR bukan kode SIMRelay"; }
          case "remove_member": if (args.deviceId === settings.device_id) { Object.assign(status, { joined: false, connected: false, members: [] }); members.length = 0; emit("relay-status", { ...status }); return null; } { const i = members.findIndex((m) => m.device_id === args.deviceId); if (i >= 0) members.splice(i, 1); emit("relay-status", { ...status, members: [...members] }); return null; }
          case "plugin:barcode-scanner|request_permissions": return { camera: "granted" };
          case "plugin:barcode-scanner|scan": await new Promise((r) => setTimeout(r, 1500)); return { content: JSON.stringify({ t: "simrelay-join", v: 2, u: settings.relay_url, k: "0123456789abcdef0123456789abcdef" }) };
          case "get_locations": return locations;
          case "send_sos": setTimeout(() => emit("inbox-new", { event_id: "sos-" + Date.now(), sender: "SOS · HP Istri", body: "HP Istri mengirim sinyal darurat. Lokasi terakhir (±18 m): https://maps.google.com/?q=-6.229700,106.829500", sim_label: "SOS", at: Date.now(), read: false }), 1200); return members.length;
          case "set_share_location": settings.share_location = args.on; if (args.on) { locations[settings.device_id] = { lat: -6.2088, lon: 106.8456, acc: 25, at: Date.now() }; emit("location", { device_id: settings.device_id, loc: locations[settings.device_id] }); } return null;
          case "request_locations": setTimeout(() => { locations["hp-istri"] = { ...locations["hp-istri"], at: Date.now() }; emit("location", { device_id: "hp-istri", loc: locations["hp-istri"] }); }, 800); return null;
          case "get_statuses": return statuses;
          case "list_sent": return sent;
          case "get_places": return places;
          case "add_place": { if (!args.name.trim()) throw "Isi nama tempat"; const p = { id: "p" + Date.now(), name: args.name.trim(), lat: args.lat, lon: args.lon, r: 250 }; places = [...places, p]; return p; }
          case "remove_place": places = places.filter((p) => p.id !== args.id); return null;
          case "set_loc_every": settings.loc_every_min = args.min; return null;
          case "set_share_status": settings.share_status = args.on; return null;
          case "get_autostart": return true;
          case "set_autostart": return null;
          case "set_paused": settings.paused = args.on; return null;
          case "test_connection": return "Terhubung (pratinjau)";
          case "send_test": return "test-" + Date.now();
          case "list_inbox": return inbox;
          case "mark_inbox_read": inbox = inbox.map((i) => ({ ...i, read: true })); return null;
          case "list_sims": return { permission: true, sims, targets };
          case "set_target_sims": targets = args.subIds; return null;
          case "clear_local_data": inbox = []; return null;
          default: return null;
        }
      },
    },
    event: { listen: async (name, f) => ((listeners[name] ||= []).push(f), () => {}) },
  };
  document.documentElement.dataset.preview = "1";
}
