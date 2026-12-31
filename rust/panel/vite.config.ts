import { fileURLToPath, URL } from 'node:url';
import { defineConfig, type Plugin } from 'vite';
import react from '@vitejs/plugin-react';
import { allNotes, readRelease } from './release';
import { render } from '../../site/landing/pages.mjs';

// The panel is a static bundle the jeeta binary serves from JEETA_PANEL_DIR (normally
// `panel/dist`). Content-hashed files land under `assets/`, which the server caches for good;
// `index.html` is revalidated on every load.
//
// `pnpm dev` proxies the server's own paths to a locally running `jeeta serve`
// (JEETA_PANEL_API, default http://127.0.0.1:8080), so the session cookie stays same-origin.
const api = process.env.JEETA_PANEL_API ?? 'http://127.0.0.1:8080';

const here = fileURLToPath(new URL('.', import.meta.url));

/** /how-to-use/, /blog/ and the sitemap (`site/landing/pages.mjs`): static pages the server finds in the panel's directory. */
const publicPages = (): Plugin => ({
  name: 'public-pages',
  apply: 'build',
  generateBundle() {
    for (const [fileName, source] of Object.entries(render(allNotes(here)))) this.emitFile({ type: 'asset', fileName, source });
  },
});

export default defineConfig({
  plugins: [react(), publicPages()],
  define: {
    // Which release this build is and what it brought (src/lib/release.ts).
    __JEETA_RELEASE__: JSON.stringify(readRelease(here)),
  },
  resolve: {
    alias: {
      '@': fileURLToPath(new URL('./src', import.meta.url)),
    },
  },
  server: {
    port: 5173,
    proxy: {
      // Match the API path segment, not the panel route /api-keys.
      '^/api(?:/|$)': { target: api, changeOrigin: false },
      '/healthz': { target: api, changeOrigin: false },
    },
  },
  build: {
    outDir: 'dist',
    assetsDir: 'assets',
    target: 'es2020',
    sourcemap: false,
    emptyOutDir: true,
    rollupOptions: {
      output: {
        // Libraries change far less often than the panel, so they get their own long-cached
        // files and a panel release re-downloads only its own chunk.
        manualChunks(id) {
          if (!id.includes('node_modules')) return undefined;
          // The studio's canvas (design 2026-11-29 §11.3): React Flow and what only it pulls in,
          // loaded with the studio alone, so the table never fetches it. `with-selector` is the part
          // of `use-sync-external-store` only zustand uses; its shim stays with the rest. The clip
          // list's slider is the studio's alone too.
          if (/[\\/]node_modules[\\/](@xyflow[\\/]|d3-[a-z]+[\\/]|zustand[\\/]|classcat[\\/]|@radix-ui[\\/]react-slider[\\/])/.test(id)) return 'canvas';
          if (/use-sync-external-store[\\/](shim[\\/]with-selector|cjs[\\/]use-sync-external-store-shim[\\/]with-selector|cjs[\\/]use-sync-external-store-shim-with-selector|with-selector)/.test(id)) return 'canvas';
          // The design page's 3D view: three.js is loaded with that view alone, so no other page
          // fetches it.
          if (/[\\/]node_modules[\\/]three[\\/]/.test(id)) return 'three';
          if (/[\\/]node_modules[\\/](react|react-dom|scheduler)[\\/]/.test(id)) return 'react';
          if (/react-router|@remix-run/.test(id)) return 'router';
          if (id.includes('@tanstack')) return 'tanstack';
          if (id.includes('i18next')) return 'i18n';
          return 'vendor';
        },
      },
    },
  },
});
