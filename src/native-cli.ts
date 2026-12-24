/** The `ix-flow` command: the native executable, plus the npm update offer. */
import { spawn } from "node:child_process";
import { homedir } from "node:os";
import { join, resolve } from "node:path";

import {
  configureRuntimeContext,
  maybeOfferUpdate,
} from "@agent-ix/ix-cli-core";

import { nativeBinary, nativeEnv } from "./binary.js";
import { packageVersion } from "./version.js";

export { packageVersion } from "./version.js";

const SIGNALS = ["SIGINT", "SIGTERM", "SIGHUP"] as const;

/** `--config-root <dir>` or `--config-root=<dir>`; the last one given. */
function configRootFlag(argv: string[]): string | undefined {
  let found: string | undefined;
  argv.forEach((arg, at) => {
    if (arg === "--config-root") found = argv[at + 1];
    else if (arg.startsWith("--config-root="))
      found = arg.slice("--config-root=".length);
  });
  return found;
}

async function offerUpdate(argv: string[]): Promise<void> {
  const quiet = ["--json", "--help", "-h", "--version", "-v", "version"];
  if (!argv.length || argv.some((arg) => quiet.includes(arg))) return;
  configureRuntimeContext({
    configRoot: configRootFlag(argv) || join(homedir(), ".ix"),
    configNamespace: "ix",
    projectConfigRoot: resolve(process.cwd(), ".ix"),
    projectConfigEnabled: !argv.includes("--no-project-config"),
  });
  await maybeOfferUpdate({
    packageName: "@agent-ix/ix-flow",
    currentVersion: packageVersion(),
  });
}

/** Runs `argv` and leaves this process with the runner's exit code or signal. */
export async function main(argv: string[]): Promise<void> {
  await offerUpdate(argv);
  const child = spawn(nativeBinary(), argv, {
    stdio: "inherit",
    env: nativeEnv(),
  });
  const forward = (signal: NodeJS.Signals) => child.kill(signal);
  for (const signal of SIGNALS) process.on(signal, forward);
  await new Promise<void>((done, fail) => {
    child.on("error", fail);
    child.on("exit", (code, signal) => {
      for (const name of SIGNALS) process.off(name, forward);
      if (signal) process.kill(process.pid, signal);
      else process.exitCode = code ?? 1;
      done();
    });
  });
}
