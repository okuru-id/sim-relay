// Browser-only preview (vite dev): fakes the Tauri API with sample data. Inert inside the app,
// where Tauri injects window.__TAURI__ before any script runs.
if (!window.__TAURI__) {
  const now = Date.now();
  const listeners = {};
  const status = { connected: true, last_connected: now - 120000, peer_online: true, peer_since: now - 3600000, last_error: null, outbox: 0 };
  const settings = { relay_url: "wss://simrelay.contoh.workers.dev/v1/ws", device_id: "hp-a51", public_key: "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAE…(contoh)" };
  const sims = [
    { sub_id: 1, slot: 1, label: "Telkomsel", carrier: "Telkomsel" },
    { sub_id: 2, slot: 2, label: "XL", carrier: "XL Axiata" },
  ];
  let target = 2;
  let inbox = [
    { event_id: "s1", sender: "BANK XYZ", body: "OTP: ****** untuk verifikasi transaksi. Berlaku 5 menit.", sim_label: "SIM 2 · XL", at: now - 2 * 60e3, read: false },
    { event_id: "s2", sender: "Telkomsel", body: "Paket Internet 10 GB Anda sudah aktif. Berlaku 30 hari.", sim_label: "SIM 2 · XL", at: now - 80 * 60e3, read: false },
    { event_id: "s3", sender: "PLN", body: "Tagihan listrik bulan ini sebesar Rp***.***. Bayar sebelum tanggal 20.", sim_label: "SIM 2 · XL", at: now - 5 * 3600e3, read: true },
  ];
  window.__TAURI__ = {
    core: {
      invoke: async (cmd, args) => {
        switch (cmd) {
          case "get_settings": return settings;
          case "get_status": return status;
          case "save_settings": Object.assign(settings, { relay_url: args.relayUrl, device_id: args.deviceId }); return null;
          case "test_connection": return "Terhubung (pratinjau)";
          case "send_test": return "test-" + Date.now();
          case "list_inbox": return inbox;
          case "mark_inbox_read": inbox = inbox.map((i) => ({ ...i, read: true })); return null;
          case "list_sims": return { permission: true, sims, target };
          case "set_target_sim": target = args.subId; return null;
          case "clear_local_data": inbox = []; return null;
          default: return null;
        }
      },
    },
    event: { listen: async (name, f) => ((listeners[name] ||= []).push(f), () => {}) },
  };
  document.documentElement.dataset.preview = "1";
}
