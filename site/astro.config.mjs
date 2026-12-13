// @ts-check
import { defineConfig } from "astro/config";

// Fully static site: `astro build` writes plain files to ./dist, which the
// Worker in wrangler.jsonc serves as static assets. No adapter is needed.
export default defineConfig({
  site: "https://lega.alfatta.dev",
  trailingSlash: "ignore",
  i18n: {
    defaultLocale: "en",
    locales: ["en", "id"],
    routing: { prefixDefaultLocale: false },
  },
  vite: {
    // Screenshots and the version come from the Rust project one level up.
    server: { fs: { allow: [".."] } },
  },
});
