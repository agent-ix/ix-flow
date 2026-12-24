/**
 * The same calls on the released TypeScript runner 0.3.5 and on the native
 * runner, compared.
 */
import { spawnSync } from "node:child_process";
import {
  chmodSync,
  cpSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  readdirSync,
  realpathSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { trace } from "@agent-ix/ix-trace-ts/vitest";
import { WorkflowCommandRunner as TypeScriptRunner } from "ix-flow-0.3.5/host";

import { WorkflowCommandRunner } from "../src/native-host";
import { packageVersion } from "../src/version";

const root = resolve(__dirname, "..");
const require = createRequire(import.meta.url);
const released = join(root, "node_modules/ix-flow-0.3.5/bin/ix-flow.js");
const binary = process.env.IX_FLOW_BINARY!;
const yaml = pathToFileURL(require.resolve("yaml")).href;
const temporary: string[] = [];

function directory(): string {
  const path = realpathSync(mkdtempSync(join(tmpdir(), "ix-flow-compare-")));
  temporary.push(path);
  return path;
}

afterAll(() => {
  for (const path of temporary) rmSync(path, { recursive: true, force: true });
});

function write(at: string, path: string, content: string | Buffer): void {
  const file = join(at, path);
  mkdirSync(dirname(file), { recursive: true });
  writeFileSync(file, content);
}

function skill(at: string, definition: string): void {
  write(
    at,
    "skill/SKILL.md",
    "---\nmetadata:\n  ix-flow-workflows: ./workflows\n---\n",
  );
  write(at, "skill/workflows/w/def.yaml", definition);
}

const DEFINITION = `
name: w
version: "1"
initialPhase: open
phases: [{ name: open }, { name: closed, terminal: true }]
transitions: [{ from: open, to: closed }]
`;

/** One command line on one runner, in its own directory. */
function command(
  runner: "released" | "native",
  cwd: string,
  args: string[],
  env: Record<string, string> = {},
): { status: number | null; signal: string | null; out: string } {
  const all = [...args, "--state-dir", "flows", "--json"];
  const [program, argv] =
    runner === "released"
      ? [process.execPath, [released, ...all]]
      : [binary, all];
  const run = spawnSync(program as string, argv as string[], {
    cwd,
    encoding: "utf8",
    env: {
      ...process.env,
      IX_FLOW_YAML: yaml,
      IX_FLOW_VERSION: packageVersion(),
      ...env,
    },
  });
  return {
    status: run.status,
    signal: run.signal,
    out: (run.stdout + run.stderr).replaceAll(cwd, "<cwd>"),
  };
}

/** What both runners print for one command over the same files. */
function both(files: (at: string) => void, args: string[]) {
  const [old, native] = (["released", "native"] as const).map((runner) => {
    const cwd = directory();
    files(cwd);
    return { ...command(runner, cwd, args), cwd };
  });
  return { old, native };
}

const RUN = ["run", "--path", "skill", "--id", "r"];

function runFile(cwd: string) {
  return JSON.parse(readFileSync(join(cwd, "flows/instances/r.json"), "utf8"));
}

test("an invalid definition is refused in the released words", () => {
  trace("FR-014-AC-2", "FR-014-AC-3", "FR-014-AC-4", "FR-014-AC-5");
  const step = (body: string) => `${DEFINITION}recipes: { a: ${body} }\n`;
  const question = (body: string) =>
    `${DEFINITION}itemSchemas: { t: {} }\ninterviews: { i: { itemType: t, questions: [${body}] } }\n`;
  const definitions = [
    "[]",
    "name: 1\nphases: {}",
    "name: []\nversion: ''\ninitialPhase: { length: 0 }\nphases: []",
    DEFINITION.replace("initialPhase: open", "initialPhase: gone"),
    DEFINITION.replace("to: closed }", "to: gone, extra: 1, 2: x }"),
    `${DEFINITION}description: null\nitemSchemas: []\nlinkSchemas: null\nterminal: 1\n`,
    `${DEFINITION}systemOwnedItemTypes: [x, x]\n`,
    step("{ steps: [] }"),
    step("{ steps: [1, { command: shell }] }"),
    step("{ steps: [{ command: add-item, type: t }] }"),
    step("{ steps: [{ command: update-item, type: t, itemId: i }] }"),
    step("{ steps: [{ command: link-items }] }"),
    step("{ steps: [{ command: advance, to: '', more: 1, most: 2 }] }"),
    step(
      "{ steps: [{ command: record-answers, interviewId: '', answers: null, merge: null }] }",
    ),
    `${DEFINITION}recipes: { '': { steps: [] } }\n`,
    question("{ key: k, prompt: p, type: enum, required: true }"),
    question(
      "{ key: k, prompt: p, type: number, required: 1, options: x, guidance: null, followUpIf: full, minItems: -1.5 }",
    ),
    question(
      "{ key: k, prompt: p, type: int, required: true, minItems: -1e300 }",
    ),
    question(
      "{ key: k, prompt: p, type: int, required: true, minItems: 1e300 }",
    ),
    question(
      "{ key: k, prompt: p, type: bool, required: true }, { key: k, prompt: p, type: bool, required: true }",
    ),
    `${DEFINITION}itemSchemas: { t: {} }\ninterviews: { i: { itemType: u, completenessRule: some, questions: [] } }\n`,
    `${DEFINITION}artifactTemplates:\n  a: { source: /x, target: ../y, phase: gone }\n  b: { source: s, target: same }\n  c: { source: s, target: same }\n`,
    "name: [unclosed",
    "a: b: c",
  ];
  for (const definition of definitions) {
    const { old, native } = both((at) => skill(at, definition), RUN);
    // A failed `--json` command exits 1 here and 0 there, by FR-023-AC-7.
    expect(native.out, definition).toBe(old.out);
  }
}, 60_000);

test("unreadable input is refused in the released words", () => {
  trace("FR-016-AC-2", "FR-007-AC-4", "FR-023-AC-4");
  const bad = (at: string) =>
    write(at, "skill/SKILL.md", "---\nmetadata: [\n---\n");
  const unreadable = (at: string) => {
    skill(at, DEFINITION);
    rmSync(join(at, "skill/workflows/w/def.yaml"));
    mkdirSync(join(at, "skill/workflows/w/def.yaml"));
  };
  const broken = (at: string) => write(at, "flows/instances/r.json", "{ not");
  for (const [files, args] of [
    [bad, RUN],
    [unreadable, RUN],
    [broken, ["status", "r"]],
    [broken, ["add-item", "r", "t", "--item", "{ not"]],
    [broken, ["add-item", "r", "t", "--item-file", "absent.json"]],
  ] as const) {
    const { old, native } = both(files, [...args]);
    expect(native.out, args.join(" ")).toBe(old.out);
  }
}, 60_000);

test("a state directory that cannot be written is reported in the released words", () => {
  trace("FR-011-AC-4");
  const plain = (at: string) => skill(at, DEFINITION);
  const file = (at: string) => {
    plain(at);
    write(at, "flows", "");
  };
  const loop = (at: string) => {
    plain(at);
    symlinkSync("flows", join(at, "flows"));
  };
  const long = ["run", "--path", "skill", "--id", "x".repeat(300)];
  const index = (at: string) => {
    plain(at);
    mkdirSync(join(at, "flows/index.json"), { recursive: true });
  };
  // The temporary file is named after the writing process and the time.
  const stable = (out: string) => out.replace(/\.tmp\.[^']*/g, ".tmp");
  for (const [files, args] of [
    [file, RUN],
    [file, ["status", "r"]],
    [plain, long],
    [index, RUN],
    ...(process.platform === "win32" ? [] : [[loop, RUN] as const]),
  ] as const) {
    const { old, native } = both(files, [...args]);
    expect(stable(native.out)).toBe(stable(old.out));
    expect(native.status, native.out).toBe(1);
  }
}, 60_000);

test("tagged and oversized YAML values pin the released definition hash", () => {
  trace("FR-023-AC-1");
  const values = [
    "!!float 1",
    "!!float 1.5",
    "!!int '7'",
    "!!int abc",
    "!!null x",
    "!!bool yes",
    "!!str 5",
    "!!foo bar",
    "!custom { b: 1 }",
    "!!set { x, y }",
    "!!set {}",
    "!!binary aGk=",
    "!!binary '%%%'",
    "!!timestamp 2001-01-01",
    "!!timestamp 2001-12-14t21:59:43.10-05:00",
    "!!omap [ { x: 1 }, { y: 2 } ]",
    "!!pairs [ { x: 1 }, { x: 2 } ]",
    "1e400",
    "-1e400",
    ".inf",
    ".nan",
    "0xffffffffffffffffffff",
    "99999999999999999999",
  ];
  const keys = [
    "? [a, # c\n     b]\n  : 1",
    "? [ # c\n     a, b]\n  : 1",
    "? [a, b # c\n    ]\n  : 1",
    "? {x: 1, # c\n     y: 2}\n  : 1",
    "? - a\n    # c\n    - b\n  : 1",
    "? [a, [x, # d\n     y]]\n  : 1",
    "? [a, b] # trailing\n  : 1",
  ];
  const definitions = [
    ...values.map((value) => `  a: ${value}`),
    ...keys.map((key) => `  ${key}`),
  ];
  for (const body of definitions) {
    const definition = `${DEFINITION}itemSchemas:\n${body}\n`;
    const { old, native } = both((at) => skill(at, definition), RUN);
    expect(old.out, body).toContain('"ok": true');
    expect(native.out, body).toContain('"ok": true');
    const hash = (cwd: string) => runFile(cwd).workflowDefinitionHash;
    expect(hash(native.cwd), body).toBe(hash(old.cwd));
  }
}, 60_000);

test("a template that is not UTF-8 renders to the released bytes", () => {
  trace("FR-010-AC-1");
  const files = (at: string) => {
    skill(
      at,
      `${DEFINITION}artifactTemplates: { a: { source: t.md, target: out.md } }\n`,
    );
    write(at, "skill/t.md", Buffer.from([0x61, 0xff, 0xe2, 0x82, 0x0a]));
  };
  const [old, native] = (["released", "native"] as const).map((runner) => {
    const cwd = directory();
    files(cwd);
    command(runner, cwd, RUN);
    command(runner, cwd, ["advance", "r", "closed"]);
    return readFileSync(join(cwd, "out.md"));
  });
  expect(native).toEqual(old);
}, 60_000);

const plugins = () => [
  {
    name: "p",
    workflows: [
      {
        def: {
          name: "w",
          version: "1",
          initialPhase: "open",
          extra: "kept",
          phases: [
            { name: "open", color: "red" },
            { name: "closed", terminal: true },
          ],
          transitions: [
            {
              from: "open",
              to: "closed",
              invariants: ["gate", "batch:one", "probe"],
              defaultGate: "hitl" as const,
              weight: 3,
            },
          ],
          itemSchemas: { t: {}, sys: {}, notes: {} },
          systemOwnedItemTypes: ["sys"],
          interviews: {
            i: {
              itemType: "notes",
              questions: [
                {
                  key: "k",
                  prompt: "Why?",
                  type: "text" as const,
                  required: true,
                  followUpIf: "nonEmpty" as const,
                },
              ],
            },
          },
          recipes: {
            seed: {
              steps: [
                {
                  command: "add-item" as const,
                  type: "t",
                  item: { id: "recipe" },
                },
              ],
            },
          },
          contentHash: "1".repeat(64),
        },
        invariants: {
          gate: () => true,
          // A built-in reads only what it needs of what it is handed.
          probe: (context: {
            invariants: Record<string, (c: unknown) => unknown>;
          }) =>
            context.invariants.acyclic({
              ...context,
              definition: {},
              instance: { links: [] },
            }),
        },
        invariantProvider: {
          owns: (reference: string) => reference.startsWith("batch:"),
          evaluate: (_context: unknown, references: readonly string[]) =>
            new Map(references.map((reference) => [reference, true])),
        },
      },
    ],
  },
];

type Host = InstanceType<typeof WorkflowCommandRunner>;

/** Every method of the host runner, with the inputs JavaScript lets through. */
async function calls(runner: Host, service: Host): Promise<unknown[]> {
  const out: unknown[] = [];
  const say = async (result: Promise<unknown>) => {
    const envelope = await result;
    out.push(JSON.parse(JSON.stringify(envelope)));
    return envelope as { open_gates?: { token: string }[] };
  };
  const answers = (value: unknown, merge?: unknown) =>
    say(
      runner.recordAnswers({
        id: "r",
        interviewId: "i",
        answers: value as Record<string, unknown>,
        merge: merge as boolean,
      }),
    );
  await say(runner.create({ definitionName: "w", id: "r", name: "n" }));
  await say(runner.status("r"));
  await say(runner.progress("r"));
  await say(runner.addItem({ id: "r", type: "t", item: { id: "a" } }));
  await say(
    runner.addItem({
      id: "r",
      type: "t",
      item: { id: "b", text: "line\u2028and\u2029end" },
    }),
  );
  await say(
    runner.updateItem({
      id: "r",
      type: "t",
      itemId: "a",
      patch: { done: true },
    }),
  );
  await say(runner.linkItems({ id: "r", link: { from: "a", to: "b" } }));
  await say(runner.linkItems({ id: "r" } as { id: string; link: unknown }));
  await say(
    runner.seedSystemOwnedItem({ id: "r", type: "sys", item: { id: "s" } }),
  );
  await say(
    service.seedSystemOwnedItem({ id: "r", type: "sys", item: { id: "s" } }),
  );
  for (const value of [
    { k: "because" },
    undefined,
    null,
    "ab",
    "",
    [1],
    [],
    5,
    true,
  ]) {
    await answers(value);
  }
  await answers({ k: "again" }, "yes");
  await say(runner.runRecipe({ id: "r", name: "seed" }));
  await say(runner.runRecipe({ id: "r", name: "none" }));
  const deferred = await say(runner.advance({ id: "r", to: "closed" }));
  const token = deferred.open_gates?.[0]?.token ?? "none";
  await say(runner.ack({ id: "r", token: "wrong" }));
  await say(runner.ack({ id: "r", token, reviewer: "", note: "" }));
  await say(runner.advance({ id: "r", to: "closed" }));
  await say(runner.history("r"));
  await say(runner.verifyChain("r"));
  await say(runner.status("absent"));
  return out;
}

test("the ./host runner answers every method as the released one does", async () => {
  trace("FR-023-AC-10");
  const run = async (Runner: typeof WorkflowCommandRunner) => {
    const cwd = directory();
    let ids = 0;
    const options = {
      cwd,
      config: { stateDir: "flows" },
      plugins: plugins() as never,
      actor: { kind: "agent" as const, id: "tester" },
      invariants: { gate: () => true },
      now: () => new Date(0),
      idFactory: () => `id-${ids++}`,
    };
    const results = await calls(
      new Runner(options),
      new Runner({ ...options, actor: { kind: "service", id: "host" } }),
    );
    return {
      results: JSON.parse(JSON.stringify(results).replaceAll(cwd, "<cwd>")),
      file: runFile(cwd),
    };
  };
  const old = await run(
    TypeScriptRunner as unknown as typeof WorkflowCommandRunner,
  );
  const native = await run(WorkflowCommandRunner);
  // Each runner names its own version: a release bumps this package's.
  native.results.forEach((result: { cli_version?: string }, index: number) => {
    const { cli_version, ...answer } = result;
    const { cli_version: released, ...expected } = old.results[index];
    expect(answer, `call ${index}`).toEqual(expected);
    expect(cli_version, `call ${index}`).toBe(released && packageVersion());
  });
  expect(native.file).toEqual(old.file);
}, 120_000);

const scripted = (at: string, module: string) => {
  skill(
    at,
    DEFINITION.replace("to: closed }", "to: closed, invariants: [g] }"),
  );
  write(at, "skill/scripts/invariants.js", module);
  write(at, "skill/scripts/package.json", '{"type":"module"}');
};

test("a module's load-time callbacks run before it is asked", () => {
  trace("FR-015-AC-2", "FR-023-AC-6");
  for (const later of [
    'import { readFile } from "node:fs/promises";\nreadFile(new URL(import.meta.url)).then(() => { blocked = true; });',
    "setImmediate(() => { blocked = true; });",
    "setTimeout(() => { blocked = true; }, 0);",
  ]) {
    const cwd = directory();
    scripted(
      cwd,
      `let blocked = false;\n${later}\nexport const invariants = { g: () => !blocked };\n`,
    );
    command("native", cwd, RUN);
    command("native", cwd, ["advance", "r", "closed"]);
    expect(runFile(cwd).phase, later).toBe("open");
  }
});

test("a skill's gate that cannot be decided writes nothing", () => {
  trace("FR-023-AC-6");
  const cwd = directory();
  scripted(
    cwd,
    'export const invariants = { g: () => ({ ok: false, code: "c", details: { n: 1n } }) };\n',
  );
  expect(command("native", cwd, RUN).status).toBe(0);
  const before = readFileSync(join(cwd, "flows/instances/r.json"));
  // A reply the runner cannot read, from a stand-in for node.
  const garbled = join(cwd, "garbled.mjs");
  writeFileSync(
    garbled,
    `#!${process.execPath}
import { createInterface } from "node:readline";
let nonce;
createInterface({ input: process.stdin }).on("line", (line) => {
  if (!nonce) nonce = JSON.parse(line).nonce;
  else process.stdout.write("\\x1e" + nonce + "garbled\\n");
});
`,
  );
  chmodSync(garbled, 0o755);
  const hosts: Record<string, string>[] = [
    {},
    { IX_FLOW_NODE: join(cwd, "absent") },
    ...(process.platform === "win32" ? [] : [{ IX_FLOW_NODE: garbled }]),
  ];
  for (const env of hosts) {
    const advanced = command("native", cwd, ["advance", "r", "closed"], env);
    expect(advanced.status, advanced.out).toBe(1);
    expect(readFileSync(join(cwd, "flows/instances/r.json"))).toEqual(before);
  }
});

test("a caller's invariant takes precedence over the skill's", async () => {
  trace("FR-015-AC-3", "FR-023-AC-6");
  for (const [passes, phase] of [
    [true, "closed"],
    [false, "open"],
  ] as const) {
    const cwd = directory();
    scripted(cwd, `export const invariants = { g: () => ${!passes} };\n`);
    const runner = new WorkflowCommandRunner({
      cwd,
      config: { stateDir: "flows" },
      invariants: { g: () => passes },
    });
    const created = await runner.create({
      id: "r",
      skillPath: join(cwd, "skill"),
    });
    expect(created.ok, JSON.stringify(created.error)).toBe(true);
    await runner.advance({ id: "r", to: "closed" });
    expect(runFile(cwd).phase).toBe(phase);
  }
});

test.runIf(process.platform !== "win32")(
  "the bin mirrors the native program's exit code and signal",
  () => {
    trace("FR-023-AC-11");
    const cwd = directory();
    const stand = (body: string) => {
      const file = join(cwd, "stand-in.mjs");
      writeFileSync(file, `#!${process.execPath}\n${body}\n`);
      chmodSync(file, 0o755);
      return spawnSync(
        process.execPath,
        [join(root, "bin/ix-flow.js"), "--version"],
        { env: { ...process.env, IX_FLOW_BINARY: file } },
      );
    };
    expect(stand("process.exit(7);").status).toBe(7);
    expect(stand('process.kill(process.pid, "SIGTERM");').signal).toBe(
      "SIGTERM",
    );
  },
);

test("a platform with no binary is named", () => {
  trace("FR-023-AC-13");
  const cwd = directory();
  cpSync(join(root, "dist"), join(cwd, "dist"), {
    recursive: true,
    filter: (from) => from !== join(root, "dist", "native"),
  });
  for (const file of ["package.json", "bin/ix-flow.js"]) {
    write(cwd, file, readFileSync(join(root, file)));
  }
  symlinkSync(
    join(root, "node_modules"),
    join(cwd, "node_modules"),
    "junction",
  );
  const run = spawnSync(
    process.execPath,
    [join(cwd, "bin/ix-flow.js"), "--version"],
    { encoding: "utf8", env: { ...process.env, IX_FLOW_BINARY: "" } },
  );
  expect(run.status).not.toBe(0);
  expect(run.stderr).toContain(
    `no native binary for ${process.platform}-${process.arch}`,
  );
});

const GATED =
  DEFINITION.replace("to: closed }", "to: closed, defaultGate: hitl }") +
  "itemSchemas: { t: {} }\n";

/** A run of `GATED` with its gate open, as the released runner writes it. */
function releasedRun(): ReturnType<typeof JSON.parse> {
  const cwd = directory();
  skill(cwd, GATED);
  command("released", cwd, [...RUN, "--target", "a.md"]);
  command("released", cwd, ["advance", "r", "closed"]);
  // Relative, so that every directory resolves it to its own copy.
  return {
    ...runFile(cwd),
    skillPath: { relative: "skill", absolute: "/nonexistent" },
  };
}

/** Masks what differs between two writes of the same change. */
const masked = (text: string) =>
  text
    .replace(/\b(evt|ack)_[0-9a-f-]{36}/g, "$1_")
    // Each runner names its own version.
    .replace(/(\\?"cli_version\\?": \\?")[^"\\]+/g, "$1<version>")
    .replace(/\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z/g, "<time>")
    .replace(/"(hash|prevHash)": "[0-9a-f]{64}"/g, (match, key) =>
      match.includes("0".repeat(64)) ? match : `"${key}": "<hash>"`,
    );

/** One command on each runner over the same stored files: output and files. */
function overFiles(
  stored: Record<string, string>,
  args: string[],
): [string, string][] {
  return (["released", "native"] as const).map((runner) => {
    const cwd = directory();
    skill(cwd, GATED);
    for (const [path, content] of Object.entries(stored))
      write(cwd, path, content);
    const { out } = command(runner, cwd, args);
    const files = Object.keys(stored).map((path) =>
      readFileSync(join(cwd, path), "utf8"),
    );
    return [masked(out), masked(files.join(""))];
  });
}

const CHANGES = (token: string) => [
  ["status", "r"],
  ["history", "r"],
  ["verify", "r"],
  ["progress", "r"],
  ["ack", "r", token, "--reviewer", "x"],
  ["advance", "r", "closed"],
  ["add-item", "r", "t", "--item", '{"id":"i"}'],
  ["link-items", "r", "--link", '{"from":"a","to":"b"}'],
];

test("a run file holding another id is changed as the released one does", () => {
  trace("FR-012-AC-1", "FR-023-AC-1");
  const run = releasedRun();
  const stored = {
    "flows/instances/r.json": JSON.stringify({ ...run, id: "other" }),
    "flows/instances/other.json": JSON.stringify({ ...run, id: "other" }),
  };
  for (const args of CHANGES(run.openGates[0].token)) {
    const [old, native] = overFiles(stored, args);
    expect(native, args.join(" ")).toEqual(old);
  }
}, 60_000);

test("an array where a run file holds an object is read as the released one does", () => {
  trace("FR-012-AC-1", "FR-023-AC-1");
  const run = releasedRun();
  const values = Object.values;
  const [first, ...rest] = run.events;
  const shapes: Record<string, unknown> = {
    run: values(run),
    target: { ...run, targets: [["file", "a.md"]] },
    openGate: { ...run, openGates: [values(run.openGates[0])] },
    satisfiedGate: { ...run, satisfiedGates: [["a"]] },
    skillPath: { ...run, skillPath: ["skill"] },
    event: { ...run, events: [values(first), ...rest] },
    lastEvent: { ...run, events: [first, values(run.events.at(-1))] },
    actor: { ...run, events: [{ ...first, actor: ["agent"] }, ...rest] },
    gateConfig: { ...run, gateConfig: [] },
    items: { ...run, items: [] },
    filledItems: { ...run, items: [["a"]] },
  };
  for (const [name, shape] of Object.entries(shapes)) {
    const stored = { "flows/instances/r.json": JSON.stringify(shape) };
    for (const args of CHANGES(run.openGates[0].token)) {
      const [old, native] = overFiles(stored, args);
      expect(native, `${name}: ${args.join(" ")}`).toEqual(old);
    }
  }
}, 240_000);

test("a __proto__ key in the skill YAML loads as the released one loads it", () => {
  trace("FR-014-AC-1", "FR-023-AC-1");
  const added = [
    "itemSchemas: { __proto__: { type: object }, t: {} }\n",
    "itemSchemas: { t: { properties: { __proto__: { type: string } } } }\n",
    "linkSchemas: { __proto__: 1 }\n",
    "artifactTemplates: { __proto__: { source: a, target: b } }\n",
    "interviews: { __proto__: 1 }\n",
    "recipes: { __proto__: 1 }\n",
    "recipes: { r: { steps: [{ command: add-item, type: t, item: { id: i, __proto__: { x: 1 } } }] } }\n",
    "recipes: { r: { steps: [{ command: record-answers, interviewId: q, answers: { __proto__: 1, k: v } }] } }\ninterviews: { q: { itemType: t, questions: [{ key: k, prompt: p, type: text, required: true }] } }\nitemSchemas: { t: {} }\n",
    "__proto__: 1\n",
    "systemOwnedItemTypes: [__proto__]\n",
  ];
  const skills = [
    ...added.map((text) => ({ definition: DEFINITION + text, front: "" })),
    { definition: DEFINITION, front: "__proto__: { a: 1 }\n" },
    { definition: DEFINITION, front: "metadata:\n  __proto__: 1\n" },
  ];
  for (const { definition, front } of skills) {
    const files = (at: string) => {
      skill(at, definition);
      if (front) {
        const declared = front.startsWith("metadata")
          ? `${front}  ix-flow-workflows: ./workflows\n`
          : `${front}metadata:\n  ix-flow-workflows: ./workflows\n`;
        write(at, "skill/SKILL.md", `---\n${declared}---\n`);
      }
    };
    const { old, native } = both(files, RUN);
    const label = front || definition;
    expect(masked(native.out), label).toBe(masked(old.out));
    if (old.status !== 0 || !definition.includes("recipes: { r:")) continue;
    const [was, is] = (["released", "native"] as const).map((runner) => {
      const cwd = runner === "released" ? old.cwd : native.cwd;
      return masked(command(runner, cwd, ["recipe", "r", "r"]).out);
    });
    expect(is, label).toBe(was);
  }
}, 120_000);

// Every built-in condition, an interview, a recipe and an artifact.
const FULL = `
name: w
version: "1"
initialPhase: open
phases: [{ name: open }, { name: closed, terminal: true }]
transitions:
  - { from: open, to: closed, defaultGate: hitl, invariants: [no_open_questions, acyclic, "interview.complete:q"] }
itemSchemas: { t: {} }
interviews: { q: { itemType: t, questions: [{ key: k, prompt: p, type: text, required: true, followUpIf: nonEmpty }] } }
recipes: { r: { steps: [{ command: add-item, type: t, item: { id: z } }] } }
artifactTemplates: { a: { source: a.md, target: out.md, phase: closed } }
`;

function fullSkill(at: string): void {
  skill(at, FULL);
  write(at, "skill/a.md", "a\n");
}

/** A run of `FULL` with its gate open, as the released runner writes it. */
function fullRun(): ReturnType<typeof JSON.parse> {
  const cwd = directory();
  fullSkill(cwd);
  command("released", cwd, RUN);
  command("released", cwd, [
    "record-answers",
    "r",
    "q",
    "--answers",
    '{"k":"v"}',
  ]);
  command("released", cwd, ["advance", "r", "closed"]);
  return {
    ...runFile(cwd),
    skillPath: { relative: "skill", absolute: "/nonexistent" },
  };
}

/** Every file under the state directory, so that the index is compared too. */
function stateFiles(cwd: string): string {
  return readdirSync(join(cwd, "flows"), { recursive: true, encoding: "utf8" })
    .filter((path) => path.endsWith(".json"))
    .sort()
    .map((path) => `${path}: ${readFileSync(join(cwd, "flows", path), "utf8")}`)
    .join("");
}

/** Expects one command on each runner to print and leave the same. */
function sameAsReleased(
  label: string,
  stored: Record<string, unknown>,
  args: string[],
): void {
  const [old, native] = (["released", "native"] as const).map((runner) => {
    const cwd = directory();
    fullSkill(cwd);
    for (const [name, content] of Object.entries(stored))
      write(cwd, `flows/instances/${name}.json`, JSON.stringify(content));
    const { out } = command(runner, cwd, args);
    return [masked(out), masked(stateFiles(cwd).replaceAll(cwd, "<cwd>"))];
  });
  expect(native, `${label}: ${args.join(" ")}`).toEqual(old);
}

const EVERY = (token: string) => [
  ["status", "r"],
  ["history", "r"],
  ["verify", "r"],
  ["progress", "r"],
  ["ack", "r", token, "--reviewer", "x"],
  ["advance", "r", "closed"],
  ["add-item", "r", "t", "--item", '{"id":"i"}'],
  ["update-item", "r", "t", "q", "--patch", '{"p":1}'],
  ["link-items", "r", "--link", '{"from":"b","to":"a"}'],
  ["record-answers", "r", "q", "--answers", '{"k":"w"}'],
  ["recipe", "r", "r"],
];

test("a run file with missing or wrong-typed fields is used as the released one uses it", () => {
  trace("FR-012-AC-1", "FR-023-AC-1");
  const run = fullRun();
  const without = (field: string) => {
    const copy = { ...run };
    delete copy[field];
    return copy;
  };
  const approved = { ...run, satisfiedGates: run.openGates };
  const shapes: Record<string, unknown> = {
    noLinks: without("links"),
    noOpenQuestions: without("openQuestions"),
    noId: without("id"),
    noEvents: without("events"),
    noVersion: without("stateVersion"),
    noGateConfig: without("gateConfig"),
    numberPhase: { ...run, phase: 5 },
    objectItemList: { ...approved, items: { t: {} } },
    noItems: without("items"),
    textGates: { ...run, openGates: "xy", satisfiedGates: 5 },
    approvedTextLinks: { ...approved, links: "xy" },
    approvedNoLinks: { ...approved, links: undefined },
    nullEvent: { ...run, events: [...run.events, null] },
    objectEvents: { ...run, events: {} },
    numberArtifacts: { ...approved, artifacts: 5 },
    numberSkill: { ...run, skillPath: { relative: 5, absolute: 5 } },
    scalar: "xy",
  };
  for (const [name, shape] of Object.entries(shapes))
    for (const args of EVERY(run.openGates[0].token))
      sameAsReleased(name, { r: shape }, args);
}, 300_000);

test("an array run file is listed and sorted as the released one does it", () => {
  trace("FR-012-AC-1", "FR-023-AC-1");
  const run = fullRun();
  // The array collates as `undefined`, and fails the sort unless it is read
  // first.
  for (const name of ["a", "z"]) {
    const stored = {
      [name]: [],
      m: { ...run, id: "m" },
      v: { ...run, id: "v" },
    };
    sameAsReleased(name, stored, ["link-items", "m", "--link", "{}"]);
    sameAsReleased(name, stored, [...RUN.slice(0, -1), "n"]);
  }
}, 60_000);

test("an inherited member name is refused as the released one refuses it", () => {
  trace("FR-012-AC-1", "FR-023-AC-1");
  const run = fullRun();
  for (const name of ["__proto__", "constructor", "toString", "hasOwnProperty"])
    for (const args of [
      ["recipe", "r", name],
      ["record-answers", "r", name, "--answers", "{}"],
      ["update-item", "r", name, "i", "--patch", "{}"],
      ["add-item", "r", name, "--item", '{"id":"i"}'],
    ])
      sameAsReleased(name, { r: run }, args);
}, 120_000);

type HostOptions = ConstructorParameters<typeof WorkflowCommandRunner>[0];

/**
 * Host runners over one store that holds a run until `lose` is called, and
 * from the next write on returns `missing`.
 */
function losing(
  Runner: typeof WorkflowCommandRunner,
  missing: undefined | null,
  list = plugins(),
) {
  let run: unknown = missing;
  let lost = false;
  let armed = false;
  let ids = 0;
  const options = {
    cwd: directory(),
    plugins: list as never,
    invariants: { gate: () => true },
    now: () => new Date(0),
    idFactory: () => `id-${ids++}`,
    store: {
      create: async (instance: unknown) => {
        run = structuredClone(instance);
      },
      get: async () => (lost ? missing : structuredClone(run)) as never,
      appendAndSave: async (_id: unknown, _events: unknown, state: unknown) => {
        run = structuredClone(state);
        lost = armed;
      },
    },
  } satisfies Partial<HostOptions> as HostOptions;
  return {
    runner: new Runner({ ...options, actor: { kind: "agent", id: "tester" } }),
    service: new Runner({ ...options, actor: { kind: "service", id: "host" } }),
    lose: () => {
      armed = true;
    },
  };
}

const plain = (value: unknown) => {
  const answer = JSON.parse(JSON.stringify(value));
  delete answer.cli_version;
  return answer;
};

test("a ./host store that holds no run fails as the released one does", async () => {
  trace("FR-023-AC-10");
  for (const missing of [undefined, null]) {
    const answers = async (Runner: typeof WorkflowCommandRunner) => {
      const { runner, service } = losing(Runner, missing);
      const item = { id: "r", type: "t", item: { id: "a" } };
      const seeded = { id: "r", type: "sys", item: { id: "s" } };
      return [
        await runner.status("r"),
        await runner.history("r"),
        await runner.verifyChain("r"),
        await runner.progress("r"),
        await runner.addItem(item),
        await runner.seedSystemOwnedItem(seeded),
        await service.seedSystemOwnedItem(seeded),
        await runner.updateItem({
          id: "r",
          type: "t",
          itemId: "a",
          patch: {},
        }),
        await runner.linkItems({ id: "r", link: {} }),
        await runner.ack({ id: "r", token: "none" }),
        await runner.recordAnswers({
          id: "r",
          interviewId: "i",
          answers: { k: "v" },
        }),
        await runner.runRecipe({ id: "r", name: "seed" }),
        await runner.advance({ id: "r", to: "closed" }),
      ].map(plain);
    };
    const old = await answers(
      TypeScriptRunner as unknown as typeof WorkflowCommandRunner,
    );
    expect(await answers(WorkflowCommandRunner), String(missing)).toEqual(old);
  }
}, 120_000);

test("a ./host store that loses a run after a write fails as the released one does", async () => {
  trace("FR-023-AC-10");
  const silent = plugins();
  delete (silent[0].workflows[0].def as { interviews?: unknown }).interviews;
  type Hosts = ReturnType<typeof losing>;
  const to = { id: "r", to: "closed" };
  const open = async ({ runner }: Hosts) => {
    await runner.addItem({ id: "r", type: "t", item: { id: "a" } });
    const deferred = await runner.advance(to);
    return (deferred as { open_gates?: { token: string }[] }).open_gates![0]
      .token;
  };
  const writes: Record<
    string,
    (hosts: Hosts, token: string) => Promise<unknown>
  > = {
    addItem: ({ runner }) =>
      runner.addItem({ id: "r", type: "t", item: { id: "b" } }),
    seedSystemOwnedItem: ({ service }) =>
      service.seedSystemOwnedItem({ id: "r", type: "sys", item: { id: "s" } }),
    updateItem: ({ runner }) =>
      runner.updateItem({ id: "r", type: "t", itemId: "a", patch: {} }),
    linkItems: ({ runner }) => runner.linkItems({ id: "r", link: {} }),
    ack: ({ runner }, token) => runner.ack({ id: "r", token }),
    recordAnswers: ({ runner }) =>
      runner.recordAnswers({
        id: "r",
        interviewId: "i",
        answers: { k: "v" },
      }),
    runRecipe: ({ runner }) => runner.runRecipe({ id: "r", name: "seed" }),
  };
  const cases = [
    ...Object.entries(writes).map(([name, write]) => ({
      name,
      list: plugins(),
      gateMode: undefined,
      call: async (hosts: Hosts) => {
        const token = await open(hosts);
        hosts.lose();
        return write(hosts, token);
      },
    })),
    ...[
      { name: "advance deferred", list: plugins(), gateMode: undefined },
      { name: "advance", list: plugins(), gateMode: "auto" as const },
      {
        name: "advance, no interviews",
        list: silent,
        gateMode: "auto" as const,
      },
    ].map((given) => ({
      ...given,
      call: async (hosts: Hosts) => {
        hosts.lose();
        return hosts.runner.advance(to);
      },
    })),
  ];
  for (const missing of [undefined, null])
    for (const { name, list, gateMode, call } of cases) {
      const answer = async (Runner: typeof WorkflowCommandRunner) => {
        const hosts = losing(Runner, missing, list);
        await hosts.runner.create({
          definitionName: "w",
          id: "r",
          gateMode,
        });
        return plain(await call(hosts));
      };
      const old = await answer(
        TypeScriptRunner as unknown as typeof WorkflowCommandRunner,
      );
      expect(old.ok, name).toBe(false);
      expect(
        await answer(WorkflowCommandRunner),
        `${name} ${String(missing)}`,
      ).toEqual(old);
    }
}, 120_000);

test("a phase a module rewrites is recorded as the released one records it", () => {
  trace("FR-023-AC-1", "FR-023-AC-6");
  const advanced = (["released", "native"] as const).map((runner) => {
    const cwd = directory();
    scripted(
      cwd,
      'export const invariants = { g: ({ instance }) => { instance.phase = "elsewhere"; return true; } };\n',
    );
    skill(
      cwd,
      DEFINITION.replace(
        "to: closed }",
        "to: closed, invariants: [g], defaultGate: hitl }",
      ),
    );
    command(runner, cwd, [...RUN, "--gate-mode", "full-auto"]);
    command(runner, cwd, ["advance", "r", "closed"]);
    return runFile(cwd).events.map(
      (event: { kind: string; payload: unknown }) => [
        event.kind,
        event.payload,
      ],
    );
  });
  expect(advanced[1]).toEqual(advanced[0]);
  expect(JSON.stringify(advanced[0])).toContain('"from":"elsewhere"');
});
