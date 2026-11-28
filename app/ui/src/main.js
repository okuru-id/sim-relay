import "./preview-mock.js"; // no-op inside Tauri
import "./style.css";
import { createApp } from "vue";
import App from "./App.vue";
import { boot } from "./store.js";

createApp(App).mount("#app");
boot();
