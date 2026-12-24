/** The native package surface, compared with the TypeScript runner. */
import { execFileSync } from "node:child_process";
import {
  accessSync,
  constants,
  cpSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { trace } from "@agent-ix/ix-trace-ts/vitest";

import {
  WorkflowCommandRunner,
  type WorkflowInstance,
} from "../src/native-host";
import type { WorkflowRunnerOptions as Options } from "../src/workflow-runner/runner";
import { JsonFileInstanceStore } from "../src/workflow-core/store";
import { WorkflowCommandRunner as TypeScriptRunner } from "ix-flow-0.3.5/host";

const root = resolve(__dirname, "..");
const temporary: string[] = [];

function directory(): string {
  const path = mkdtempSync(join(tmpdir(), "ix-flow-native-"));
  temporary.push(path);
  return path;
}

afterAll(() => {
  for (const path of temporary) rmSync(path, { recursive: true, force: true });
});

function plugin(passes: () => boolean) {
  return {
    name: "p",
    workflows: [
      {
        def: {
          name: "w",
          version: "1",
          initialPhase: "open",
          phases: [{ name: "open" }, { name: "closed", terminal: true }],
          transitions: [
            {
              from: "open",
              to: "closed",
              invariants: ["gate"],
              defaultGate: "auto" as const,
            },
          ],
          contentHash: "0".repeat(64),
        },
        invariants: { gate: passes },
      },
    ],
  };
}

test("a host's store, sources and invariants", async () => {
  trace("FR-023-AC-10");
  const runs = new Map<string, WorkflowInstance>();
  let ids = 0;
  let passes = false;
  const runner = new WorkflowCommandRunner({
    plugins: [plugin(() => passes)] as Options["plugins"],
    store: {
      create: async (run) => void runs.set(run.id, run),
      get: async (id) => runs.get(id)!,
      appendAndSave: async (id, events, next, expected) => {
        runs.set(id, {
          ...next,
          events: [...runs.get(id)!.events, ...events],
          stateVersion: expected + 1,
        });
      },
      list: async () => [],
    },
    now: () => new Date(0),
    idFactory: () => `id-${ids++}`,
  });

  const created = await runner.create({ definitionName: "w", id: "r" });
  expect(created.ok).toBe(true);
  expect(runs.get("r")!.events[0].ts).toBe("1970-01-01T00:00:00.000Z");

  expect((await runner.advance({ id: "r", to: "closed" })).ok).toBe(false);
  expect(runs.get("r")!.phase).toBe("open");
  passes = true;
  const advanced = await runner.advance({ id: "r", to: "closed" });
  expect(advanced.current_phase).toBe("closed");
  expect((await runner.verifyChain("r")).ok).toBe(true);
});

test("the TypeScript runner reads and advances a native run", async () => {
  trace("FR-023-AC-9");
  const cwd = directory();
  const options = {
    cwd,
    plugins: [plugin(() => true)] as Options["plugins"],
  };
  const native = new WorkflowCommandRunner(options);
  expect((await native.create({ definitionName: "w", id: "r" })).ok).toBe(true);
  const typescript = new TypeScriptRunner(
    options as ConstructorParameters<typeof TypeScriptRunner>[0],
  );
  expect((await typescript.verifyChain("r")).ok).toBe(true);
  const advanced = await typescript.advance({ id: "r", to: "closed" });
  expect(advanced.current_phase).toBe("closed");
  expect((await native.verifyChain("r")).ok).toBe(true);
});

test("of two writers at one version exactly one wins", async () => {
  trace("FR-023-AC-12");
  const cwd = directory();
  const runner = new WorkflowCommandRunner({
    cwd,
    plugins: [plugin(() => true)] as Options["plugins"],
  });
  await runner.create({ definitionName: "w", id: "r" });
  const store = new JsonFileInstanceStore(join(cwd, ".workflow"));
  const state = await store.get("r");
  const writes = await Promise.allSettled(
    Array.from({ length: 8 }, () =>
      store.appendAndSave("r", [], state, state.stateVersion),
    ),
  );
  expect(writes.filter((w) => w.status === "fulfilled")).toHaveLength(1);
  expect((await store.get("r")).stateVersion).toBe(state.stateVersion + 1);
});

test("the installed package runs its binary with scripts disabled", () => {
  trace("FR-023-AC-13");
  const staging = directory();
  for (const entry of ["package.json", "bin", "dist"]) {
    cpSync(join(root, entry), join(staging, entry), { recursive: true });
  }
  const platform = `${process.platform}-${process.arch}`;
  const name = process.platform === "win32" ? "ix-flow.exe" : "ix-flow";
  const native = join(staging, "dist", "native", platform);
  mkdirSync(native, { recursive: true });
  // A release build has already put the binary it publishes in `dist`.
  if (!existsSync(join(native, name))) {
    cpSync(process.env.IX_FLOW_BINARY!, join(native, name));
  }
  const tarball = execFileSync(
    "npm",
    ["pack", "--ignore-scripts", "--silent"],
    {
      cwd: staging,
      encoding: "utf8",
      shell: process.platform === "win32",
    },
  ).trim();

  // Installed as a user's npm installs it, with no script of any package run.
  const installed = directory();
  writeFileSync(join(installed, "package.json"), '{"private":true}');
  // The dependencies are public, so no user credentials or registry apply.
  writeFileSync(join(installed, "npmrc"), "");
  execFileSync(
    "npm",
    [
      "install",
      "--ignore-scripts",
      "--no-audit",
      "--no-fund",
      "--userconfig=npmrc",
      "--registry=https://registry.npmjs.org/",
      join(staging, tarball),
    ],
    { cwd: installed, shell: process.platform === "win32" },
  );
  const pkg = join(installed, "node_modules", "@agent-ix", "ix-flow");
  accessSync(join(pkg, "dist", "native", platform, name), constants.X_OK);
  const env = { ...process.env, IX_FLOW_BINARY: "" };
  const version = execFileSync(
    process.execPath,
    [join(pkg, "bin", "ix-flow.js"), "--version"],
    { encoding: "utf8", env },
  );
  expect(version.trim()).toMatch(/^\d+\.\d+\.\d+/);
  writeFileSync(
    join(installed, "host.mjs"),
    `import { WorkflowCommandRunner } from "@agent-ix/ix-flow/host";
const result = await new WorkflowCommandRunner({ cwd: ${JSON.stringify(installed)}, plugins: [] }).status("none");
process.stdout.write(result.error.code);
`,
  );
  const code = execFileSync(process.execPath, [join(installed, "host.mjs")], {
    encoding: "utf8",
    env,
  });
  expect(code).toBe("instance_not_found");
}, 180_000);
