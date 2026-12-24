// Loading and calling JavaScript invariants. Used by the node host the native
// runner starts, and by the `./host` export. Everything else is Rust.
import { spawnSync } from "node:child_process";
import { pathToFileURL } from "node:url";

const CORE = ["acyclic", "no_open_questions", "interview.complete"];

class ScriptError extends Error {
  constructor(code, message, details) {
    super(message);
    this.code = code;
    this.details = details;
  }
}

/** The `invariants` export of a skill's `scripts/invariants.js`. */
export async function loadModule(path) {
  let mod;
  try {
    mod = await import(pathToFileURL(path).href);
  } catch (err) {
    throw new ScriptError(
      "skill_script_load_failed",
      `Failed to load ${path}: ${err?.message}`,
      { path },
    );
  }
  const exported = mod.invariants;
  if (!exported || typeof exported !== "object" || Array.isArray(exported)) {
    throw new ScriptError(
      "skill_script_invalid_shape",
      `${path} must export an 'invariants' object mapping names to InvariantEvaluator functions.`,
      { path },
    );
  }
  for (const [key, value] of Object.entries(exported)) {
    if (typeof value !== "function") {
      throw new ScriptError(
        "skill_script_invalid_shape",
        `${path}: entry '${key}' is not a function.`,
        { path, key },
      );
    }
  }
  return exported;
}

// A built-in condition, answered by the native runner. It never calls back: a
// delegation to a custom invariant is looked up here, in the caller's map.
function builtIn(binary, name) {
  return (context) => {
    const { definition, instance, arg, invariants } = context;
    const run = spawnSync(binary, ["__invariant"], {
      input: JSON.stringify({ name, arg, definition, instance }),
      encoding: "utf8",
      maxBuffer: 1 << 28,
    });
    if (run.status !== 0) {
      throw new Error(
        `built-in invariant '${name}' could not be evaluated: ${run.error?.message ?? run.stderr}`,
      );
    }
    const reply = JSON.parse(run.stdout);
    if (reply.delegate === undefined) return reply.result;
    if (!Object.hasOwn(invariants, reply.delegate)) {
      return {
        ok: false,
        code: "invariant_custom_unknown",
        details: { interviewId: arg, customInvariant: reply.delegate },
      };
    }
    return invariants[reply.delegate]({
      definition,
      instance,
      transition: { from: "", to: "", invariants: [], defaultGate: "auto" },
      arg,
      invariants,
    });
  };
}

/** Caller over core over skill. */
export function compose(binary, skill, caller) {
  const core = Object.fromEntries(
    CORE.map((name) => [name, builtIn(binary, name)]),
  );
  return { ...skill, ...core, ...caller };
}

function failureOf(result) {
  // A promise has no verdict yet, so the gate stays held.
  if (typeof result?.then === "function") {
    Promise.resolve(result).catch(() => {});
    throw new Error("an invariant returned a promise; it must return a result");
  }
  if (result === false) {
    return {
      code: "invariant_failed",
      message: "Invariant failed.",
      details: {},
    };
  }
  if (typeof result === "string") {
    return {
      code: "invariant_failed",
      message: result,
      details: { message: result },
    };
  }
  if (result && typeof result === "object" && result.ok === false) {
    const code = String(result.code);
    return { code, message: code, details: result.details ?? {} };
  }
  return null;
}

// The instance travels back only when an evaluator changed it.
function answering(instance, evaluate) {
  const before = JSON.stringify(instance);
  const answer = evaluate();
  if (JSON.stringify(instance) !== before) answer.instance = instance;
  return answer;
}

export function evaluate(invariants, request) {
  const { reference, definition, instance, transition, arg } = request;
  const name = reference.split(":")[0];
  const key = Object.hasOwn(invariants, reference) ? reference : name;
  return answering(instance, () => ({
    failure: failureOf(
      invariants[key]({ definition, instance, transition, arg, invariants }),
    ),
  }));
}

export function evaluateBatch(provider, invariants, request) {
  const { definition, instance, transition, evaluatedAt, references } = request;
  return answering(instance, () => {
    const results = provider.evaluate(
      { definition, instance, transition, invariants, evaluatedAt },
      references,
    );
    return {
      failures: references.map((reference) => {
        const result = results.get(reference);
        if (result === undefined) {
          throw new ScriptError(
            "invariant_provider_output_malformed",
            `External invariant provider omitted '${reference}'.`,
            { invariant: reference },
          );
        }
        return failureOf(result);
      }),
    };
  });
}

/** A reply frame's body: `ok` or the error a thrown value becomes. */
export function failed(err) {
  return {
    error: {
      code: err?.code ?? "workflow_command_failed",
      message: err?.message ?? String(err),
      details: err?.details ?? { pluginId: "workflow" },
    },
  };
}
