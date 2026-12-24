/**
 * Host integration surface over the native runner. Each call runs one native
 * process, which asks back here only for what is a JavaScript value: a custom
 * store, the clock and ids, and evaluator functions.
 */
import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { resolve } from "node:path";
import type { Readable } from "node:stream";

import {
  compose,
  evaluate,
  evaluateBatch,
  failed,
  loadModule,
  type Invariants,
} from "../rust/js/invariants.mjs";
import { nativeBinary, nativeEnv } from "./binary.js";
import type { WorkflowEvent } from "./workflow-core/event.js";
import type { WorkflowInstance } from "./workflow-core/instance.js";
import type { InvariantBatchProvider } from "./workflow-core/transition.js";
import {
  buildWorkflowRegistry,
  getRegisteredWorkflowPlugins,
} from "./workflow-runner/registry.js";
import type { WorkflowResultEnvelope } from "./workflow-runner/result.js";
import type {
  AddItemInput,
  CreateWorkflowInput,
  WorkflowRunnerOptions,
} from "./workflow-runner/runner.js";

export { main } from "./native-cli.js";
export type {
  AddItemInput,
  CreateWorkflowInput,
  WorkflowRunnerOptions,
} from "./workflow-runner/runner.js";
export type { Actor } from "./workflow-core/event.js";
export type { WorkflowInstance } from "./workflow-core/instance.js";
export type { WorkflowResultEnvelope } from "./workflow-runner/result.js";

type Run = Promise<WorkflowResultEnvelope<WorkflowInstance>>;
type Params = Record<string, never>;

/**
 * The lines of a stream, ended by a newline only: U+2028 and U+2029 are
 * ordinary text inside the JSON the native runner sends.
 */
async function* lines(stream: Readable): AsyncGenerator<string> {
  stream.setEncoding("utf8");
  let held = "";
  for await (const chunk of stream) {
    const parts = (held + chunk).split("\n");
    held = parts.pop()!;
    yield* parts;
  }
}

export class WorkflowCommandRunner {
  private readonly modules: Invariants[] = [];
  private readonly loaded = new Map<string, number>();
  private readonly providers: InvariantBatchProvider[] = [];
  private readonly plugins: unknown[];

  constructor(private readonly options: WorkflowRunnerOptions = {}) {
    const plugins = options.plugins ?? getRegisteredWorkflowPlugins();
    // Refuses a duplicate workflow name here, as construction always has.
    buildWorkflowRegistry(plugins);
    this.plugins = plugins.map((entry, index) => {
      const { source, plugin } =
        "plugin" in entry && "source" in entry
          ? entry
          : { source: `plugin#${index}`, plugin: entry };
      return {
        source,
        workflows: plugin.workflows.map((workflow) => ({
          definition: workflow.def,
          module: this.modules.push(workflow.invariants as Invariants) - 1,
          names: Object.keys(workflow.invariants),
          provider: workflow.invariantProvider
            ? this.providers.push(workflow.invariantProvider) - 1
            : null,
        })),
      };
    });
  }

  create(input: CreateWorkflowInput = {}): Run {
    return this.call("create", input);
  }

  status(id: string): Run {
    return this.call("status", { id });
  }

  progress(id: string): Run {
    return this.call("progress", { id });
  }

  ack(input: {
    id: string;
    token: string;
    kind?: string;
    reviewer?: string;
    note?: string;
  }): Run {
    return this.call("ack", input);
  }

  recordAnswers(input: {
    id: string;
    interviewId: string;
    answers: Record<string, unknown>;
    merge?: boolean;
  }): Run {
    return this.call("recordAnswers", input);
  }

  runRecipe(input: { id: string; name: string }): Run {
    return this.call("runRecipe", input);
  }

  advance(input: { id: string; to: string }): Run {
    return this.call("advance", input);
  }

  addItem(input: AddItemInput): Run {
    return this.call("addItem", input);
  }

  seedSystemOwnedItem(input: AddItemInput): Run {
    return this.call("seedSystemOwnedItem", input);
  }

  updateItem(input: {
    id: string;
    type: string;
    itemId: string;
    patch: unknown;
  }): Run {
    return this.call("updateItem", input);
  }

  linkItems(input: { id: string; link: unknown }): Run {
    return this.call("linkItems", input);
  }

  history(id: string): Promise<WorkflowResultEnvelope<WorkflowEvent[]>> {
    return this.call("history", { id });
  }

  verifyChain(id: string): Promise<WorkflowResultEnvelope> {
    return this.call("verifyChain", { id });
  }

  private request(method: string, input: unknown): string {
    const { options } = this;
    const config = { stateDir: ".workflow", ...options.config };
    return JSON.stringify({
      method,
      input,
      options: {
        cwd: process.cwd(),
        stateDir: resolve(options.cwd ?? process.cwd(), config.stateDir),
        actor: options.actor ?? { kind: "agent", id: "ix-cli" },
        store: Boolean(options.store),
        sources: Boolean(options.now || options.idFactory),
        callers: Object.keys(options.invariants ?? {}),
        plugins: this.plugins,
      },
    });
  }

  /** What one `{call}` line from the native runner asks for. */
  private async answer(method: string, params: Params): Promise<unknown> {
    const { options } = this;
    const request = params as Record<string, unknown>;
    const composed = () =>
      compose(
        nativeBinary(),
        this.modules[request.module as number] ?? {},
        (options.invariants ?? {}) as Invariants,
      );
    switch (method) {
      case "now":
        return (options.now?.() ?? new Date()).toISOString();
      case "uuid":
        return options.idFactory?.() ?? randomUUID();
      case "load": {
        const path = request.path as string;
        let module = this.loaded.get(path);
        if (module === undefined) {
          module = this.modules.push(await loadModule(path)) - 1;
          this.loaded.set(path, module);
        }
        return { module, names: Object.keys(this.modules[module]) };
      }
      case "evaluate":
        return evaluate(composed(), request);
      case "batch":
        return evaluateBatch(
          this.providers[request.provider as number],
          composed(),
          request,
        );
      case "owns":
        return this.providers[request.provider as number].owns(
          request.reference as string,
        );
      case "store.create":
        await options.store!.create(params["instance"]);
        return null;
      case "store.get":
        // Under a key, so that `undefined` stays apart from `null`.
        return { run: await options.store!.get(params["id"]) };
      case "store.appendAndSave":
        await options.store!.appendAndSave(
          params["id"],
          params["events"],
          params["state"],
          params["expectedVersion"],
        );
        return null;
      default:
        throw new Error(`unknown call ${method}`);
    }
  }

  private async call<T>(
    command: string,
    input: unknown,
  ): Promise<WorkflowResultEnvelope<T>> {
    try {
      return (await this.exchange(
        this.request(command, input),
      )) as WorkflowResultEnvelope<T>;
    } catch (err) {
      const { error } = failed(err) as {
        error: WorkflowResultEnvelope["error"];
      };
      return {
        ok: false,
        command,
        state: "error",
        error,
        events: [],
        next_actions: [],
        nextActions: [],
      };
    }
  }

  private async exchange(request: string): Promise<unknown> {
    const child = spawn(nativeBinary(), ["__host"], {
      stdio: ["pipe", "pipe", "inherit"],
      env: nativeEnv(),
    });
    let spawnError: Error | undefined;
    child.on("error", (err) => (spawnError = err));
    child.stdin.on("error", () => {});
    child.stdin.write(`${request}\n`);
    try {
      for await (const line of lines(child.stdout)) {
        const message = JSON.parse(line);
        if ("result" in message) return message.result;
        if ("failure" in message) {
          throw Object.assign(
            new Error(message.failure.message),
            message.failure,
          );
        }
        let reply: string;
        try {
          const value = await this.answer(message.call, message as Params);
          reply = JSON.stringify({ ok: value ?? null });
        } catch (err) {
          reply = JSON.stringify(failed(err));
        }
        child.stdin.write(`${reply}\n`);
      }
      throw spawnError ?? new Error("the native runner ended without a result");
    } finally {
      child.stdin.end();
    }
  }
}
