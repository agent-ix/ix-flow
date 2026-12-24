// The node process the native runner asks about one command's skill modules.
// Replies are marked with a nonce read before any module is imported; every
// other byte on stdout is the module's own output.
const { writeSync } = await import("node:fs");
const { readFile } = await import("node:fs/promises");

function write(text) {
  const bytes = Buffer.from(text);
  let written = 0;
  while (written < bytes.length) {
    try {
      written += writeSync(1, bytes, written);
    } catch (err) {
      if (err.code !== "EAGAIN") throw err;
    }
  }
}

// Read asynchronously, so a module's own callbacks run while this waits. Lines
// end at a newline only: U+2028 and U+2029 are ordinary text in JSON.
async function* lines() {
  let held = "";
  process.stdin.setEncoding("utf8");
  for await (const chunk of process.stdin) {
    const parts = (held + chunk).split("\n");
    held = parts.pop();
    yield* parts;
  }
}

const input = lines();
const line = async () => (await input.next()).value ?? null;

/** Lets what a module started while loading finish before it is asked. */
async function settle(path) {
  await readFile(path);
  await new Promise((done) => setImmediate(done));
  await new Promise((done) => setTimeout(done, 0));
}

/**
 * What the TypeScript runner's parser says about `text`, or null. The `yaml`
 * library is only the one the package names: a bare import would take whatever
 * the working directory holds.
 */
async function explain({ kind, text }) {
  let parse = JSON.parse;
  if (kind === "yaml") {
    if (!process.env.IX_FLOW_YAML) return null;
    const yaml = await import(process.env.IX_FLOW_YAML);
    parse = yaml.parse ?? yaml.default.parse;
  }
  try {
    parse(text);
    return null;
  } catch (err) {
    return String(err.message);
  }
}

const { nonce, binary } = JSON.parse(await line());
// Synchronous, so output is not lost when this process exits.
process.stdout.write = (chunk) => {
  write(chunk);
  return true;
};

const modules = [];
const paths = new Map();
for (let text = await line(); text !== null; text = await line()) {
  const request = JSON.parse(text);
  let reply;
  try {
    if (request.method === "load") {
      let module = paths.get(request.path);
      if (module === undefined) {
        module = modules.length;
        modules.push(await loadModule(request.path));
        paths.set(request.path, module);
        await settle(request.path);
      }
      reply = { ok: { module, names: Object.keys(modules[module]) } };
    } else if (request.method === "explain") {
      reply = { ok: await explain(request) };
    } else {
      const invariants = compose(binary, modules[request.module], {});
      reply = { ok: evaluate(invariants, request) };
    }
    reply = JSON.stringify(reply);
  } catch (err) {
    reply = JSON.stringify(failed(err));
  }
  write(`\x1e${nonce}${reply}\n`);
}
process.exit(0);
