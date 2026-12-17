/// <reference types="vitest/config" />
import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';

const target = process.env.SPECULOS_SERVER ?? 'http://127.0.0.1:4321';

export default defineConfig({
  plugins: [react()],
  build: { chunkSizeWarningLimit: 2500 },
  // CopilotKit imports its own CSS; bundle it in tests so Node does not load .css.
  test: { server: { deps: { inline: [/@copilotkit/] } } },
  server: {
    port: 5173,
    proxy: { '/api': { target, ws: true, changeOrigin: true } },
  },
});
