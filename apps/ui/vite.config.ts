import { fileURLToPath } from "node:url";
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

const mockStub = fileURLToPath(new URL("./src/bridge/mockStub.ts", import.meta.url));

export default defineConfig(({ mode }) => ({
  plugins: [react(), tailwindcss()],
  resolve: {
    // Release bundles must not ship demo devices/files. Vitest and `vite dev`
    // keep the real mock; `vite build` gets an empty throwing stub.
    alias: mode === "production" ? [{ find: /^\.\/mock$/, replacement: mockStub }] : [],
  },
  server: { port: 1420, strictPort: true },
  build: { target: "es2022", outDir: "dist" },
  test: {
    environment: "jsdom",
    globals: true,
    setupFiles: ["./src/test/setup.ts"],
    exclude: ["e2e/**", "node_modules/**", "dist/**"],
    css: false,
    restoreMocks: true,
  },
}));
