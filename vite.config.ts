/// <reference types="vitest" />
import {
  chmodSync,
  copyFileSync,
  existsSync,
  mkdirSync,
  readdirSync,
} from "node:fs";
import { builtinModules } from "node:module";
import { fileURLToPath } from "node:url";

import { defineConfig, type Plugin } from "vite";
import dts from "vite-plugin-dts";

const external = [
  ...builtinModules,
  ...builtinModules.map((name) => `node:${name}`),
  /^@agent-ix\//,
  /^@napi-rs\/keyring/,
  "@clack/prompts",
  "@oclif/core",
  "age-encryption",
  "react",
  "cross-spawn",
  "yaml",
  "zod",
];

const here = (path: string) => fileURLToPath(new URL(path, import.meta.url));
const cargoTarget = process.env.CARGO_TARGET_DIR ?? here("./rust/target");

/**
 * Puts native binaries under `dist/native/<platform>-<arch>/`: those a release
 * job left in `native/`, else this host's own release build. Artifact stores
 * drop the executable bit, so it is set again here.
 */
function nativeBinaries(): Plugin {
  return {
    name: "ix-flow-native-binaries",
    closeBundle() {
      const name = (platform: string) =>
        platform.startsWith("win32") ? "ix-flow.exe" : "ix-flow";
      const host = `${process.platform}-${process.arch}`;
      const sources = existsSync(here("./native"))
        ? readdirSync(here("./native")).map((platform) => ({
            platform,
            path: here(`./native/${platform}/${name(platform)}`),
          }))
        : [
            {
              platform: host,
              path: `${cargoTarget}/release/${name(host)}`,
            },
          ];
      for (const { platform, path } of sources) {
        if (!existsSync(path)) continue;
        const directory = here(`./dist/native/${platform}`);
        mkdirSync(directory, { recursive: true });
        const target = `${directory}/${name(platform)}`;
        copyFileSync(path, target);
        chmodSync(target, 0o755);
      }
    },
  };
}

export default defineConfig({
  plugins: [dts({ rollupTypes: true, include: ["src"] }), nativeBinaries()],
  build: {
    lib: {
      entry: {
        // The package runs the native runner. `src/index.ts`, `src/cli.ts` and
        // `src/host.ts` are the TypeScript runner it is compared with.
        index: "src/native-cli.ts",
        cli: "src/native-cli.ts",
        host: "src/native-host.ts",
      },
      name: "Ixflow",
      fileName: (format, entryName) => `${entryName}.js`,
      formats: ["es"],
    },
    target: "node18",
    rollupOptions: {
      external,
    },
  },
  test: {
    globals: true,
    environment: "node",
    // The TypeScript store writes through the native runner.
    env: {
      IX_FLOW_BINARY:
        process.env.IX_FLOW_BINARY ??
        `${cargoTarget}/release/ix-flow${process.platform === "win32" ? ".exe" : ""}`,
    },
    coverage: {
      provider: "v8",
      include: ["src/**/*.{ts,js}"],
      thresholds: {
        branches: 100,
        functions: 100,
        lines: 100,
        statements: 100,
      },
    },
  },
});
