import { existsSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

import { packageVersion } from "./version.js";

/**
 * What the native runner needs from this package: the Node to run skill
 * modules with, the YAML library the TypeScript runner reads with, for its
 * error wording, and the released version.
 */
export function nativeEnv(): NodeJS.ProcessEnv {
  const yaml = createRequire(import.meta.url).resolve("yaml");
  return {
    ...process.env,
    IX_FLOW_NODE: process.env.IX_FLOW_NODE ?? process.execPath,
    IX_FLOW_YAML: pathToFileURL(yaml).href,
    IX_FLOW_VERSION: packageVersion(),
  };
}

/** The native `ix-flow` for this platform. `IX_FLOW_BINARY` overrides it. */
export function nativeBinary(): string {
  const override = process.env.IX_FLOW_BINARY;
  if (override) return override;
  const platform = `${process.platform}-${process.arch}`;
  const name = process.platform === "win32" ? "ix-flow.exe" : "ix-flow";
  const root = dirname(dirname(fileURLToPath(import.meta.url)));
  const path = join(root, "dist", "native", platform, name);
  if (!existsSync(path)) {
    throw new Error(
      `ix-flow has no native binary for ${platform} (looked at ${path})`,
    );
  }
  return path;
}
