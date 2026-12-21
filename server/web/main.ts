// The order is roku-ui's (docs/setup.md): its reset and component classes sit in a cascade layer,
// so what follows wins; the tokens come after the utilities to override theirs
import "@roku-ui/vue/reset.css";
import "@roku-ui/vue/components.css";
import "./styles/base.css";
import "virtual:uno.css";
import "@roku-ui/vue/tokens.css";
import { createApp } from "vue";
import App from "./App.vue";
import { router } from "./router.ts";

createApp(App).use(router).mount("#app");
