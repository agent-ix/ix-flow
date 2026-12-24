// The node process the native runner asks about one command's skill modules.
// Replies are marked with a nonce read before any module is imported; every
// other byte on stdout is the module's own output.
const { readSync, writeSync } = await import("node:fs");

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

let buffered = Buffer.alloc(0);
function line() {
  for (;;) {
    const end = buffered.indexOf(10);
    if (end >= 0) {
      const text = buffered.toString("utf8", 0, end);
      buffered = buffered.subarray(end + 1);
      return text;
    }
    const chunk = Buffer.alloc(65536);
    let read = 0;
    try {
      read = readSync(0, chunk, 0, chunk.length, null);
    } catch (err) {
      if (err.code === "EAGAIN") {
        Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 5);
        continue;
      }
      if (err.code !== "EOF") throw err;
    }
    if (!read) return null;
    buffered = Buffer.concat([buffered, chunk.subarray(0, read)]);
  }
}

const { nonce, binary } = JSON.parse(line());
// Synchronous, so output is not lost while this process blocks on stdin.
process.stdout.write = (chunk) => {
  write(chunk);
  return true;
};

const modules = [];
const paths = new Map();
for (let text = line(); text !== null; text = line()) {
  const request = JSON.parse(text);
  let reply;
  try {
    if (request.method === "load") {
      let module = paths.get(request.path);
      if (module === undefined) {
        module = modules.length;
        modules.push(await loadModule(request.path));
        paths.set(request.path, module);
      }
      reply = { ok: { module, names: Object.keys(modules[module]) } };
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
