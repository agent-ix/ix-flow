/** The `ix-flow` command: the native executable. */
import { spawn } from "node:child_process";

import { nativeBinary, nativeEnv } from "./binary.js";
export { packageVersion } from "./version.js";

const SIGNALS = ["SIGINT", "SIGTERM", "SIGHUP"] as const;

/** Runs `argv` and leaves this process with the runner's exit code or signal. */
export async function main(argv: string[]): Promise<void> {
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
