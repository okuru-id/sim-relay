import "./preview-mock.js"; // no-op inside Tauri
import "./style.css";
import { createApp } from "vue";
import App from "./App.vue";
import { boot } from "./store.js";

// Desktop build: frameless, phone-shaped window with our own title bar (`?frame` previews it in a browser).
if ((window.__TAURI__ && !/Android|iPhone|iPad/i.test(navigator.userAgent)) || location.search.includes("frame")) {
  document.documentElement.classList.add("desktop");
}

createApp(App).mount("#app");
boot();

// Desktop: fixed phone-sized frame, so no page zoom by keyboard or Ctrl+scroll (pinch is blocked natively).
if (document.documentElement.classList.contains("desktop")) {
  addEventListener("wheel", (e) => e.ctrlKey && e.preventDefault(), { passive: false });
  addEventListener("keydown", (e) => (e.ctrlKey || e.metaKey) && ["+", "-", "=", "0"].includes(e.key) && e.preventDefault());
}
