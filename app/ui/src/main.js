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
