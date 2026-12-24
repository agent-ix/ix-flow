import { spawn } from "node:child_process";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { nativeBinary } from "../binary.js";
import {
  InstanceNotFoundError,
  StateVersionConflictError,
  WorkflowCoreError,
} from "./errors.js";
import { type InstanceSummary, type WorkflowInstance } from "./instance.js";

export const DEFAULT_STATE_DIR = ".workflow";

export interface InstanceStore {
  create(instance: WorkflowInstance): Promise<void>;
  get(id: string): Promise<WorkflowInstance>;
  appendAndSave(
    id: string,
    events: WorkflowInstance["events"],
    newState: WorkflowInstance,
    expectedVersion: number,
  ): Promise<void>;
  list(): Promise<InstanceSummary[]>;
}

interface IndexFile {
  instances: InstanceSummary[];
}

export class JsonFileInstanceStore implements InstanceStore {
  constructor(private readonly rootDir: string = DEFAULT_STATE_DIR) {}

  // Writes go through the native runner, so both runners check the version and
  // write under one lock.
  async create(instance: WorkflowInstance): Promise<void> {
    await commit({ operation: "create", stateDir: this.rootDir, instance });
  }

  async get(id: string): Promise<WorkflowInstance> {
    const instance = await this.maybeGet(id);
    if (!instance) throw new InstanceNotFoundError(id);
    return instance;
  }

  async appendAndSave(
    id: string,
    events: WorkflowInstance["events"],
    newState: WorkflowInstance,
    expectedVersion: number,
  ): Promise<void> {
    await commit({
      operation: "append",
      stateDir: this.rootDir,
      id,
      events,
      state: newState,
      expectedVersion,
    });
  }

  async list(): Promise<InstanceSummary[]> {
    try {
      const raw = await readFile(this.indexPath(), "utf-8");
      return (JSON.parse(raw) as IndexFile).instances;
    } catch (err) {
      if (isNotFound(err)) return [];
      throw err;
    }
  }

  private async maybeGet(id: string): Promise<WorkflowInstance | undefined> {
    try {
      const raw = await readFile(this.instancePath(id), "utf-8");
      return JSON.parse(raw) as WorkflowInstance;
    } catch (err) {
      if (isNotFound(err)) return undefined;
      throw err;
    }
  }

  private instancePath(id: string): string {
    return join(this.rootDir, "instances", `${id}.json`);
  }

  private indexPath(): string {
    return join(this.rootDir, "index.json");
  }
}

interface CommitFailure {
  code: string;
  message: string;
  details: Record<string, unknown>;
}

async function commit(request: Record<string, unknown>): Promise<void> {
  const reply = await new Promise<string>((resolve, reject) => {
    const child = spawn(nativeBinary(), ["__commit"]);
    let out = "";
    let err = "";
    child.stdout.on("data", (chunk) => (out += chunk));
    child.stderr.on("data", (chunk) => (err += chunk));
    child.stdin.on("error", () => {});
    child.on("error", reject);
    child.on("close", (code) =>
      code === 0 ? resolve(out) : reject(new Error(`ix-flow write: ${err}`)),
    );
    child.stdin.end(JSON.stringify(request));
  });
  const { error } = JSON.parse(reply) as { error?: CommitFailure };
  if (!error) return;
  if (error.code === "state_version_mismatch") {
    throw new StateVersionConflictError(
      String(error.details.id),
      Number(error.details.expectedVersion),
      Number(error.details.actualVersion),
    );
  }
  throw new WorkflowCoreError(error.code, error.message, error.details);
}

function isNotFound(err: unknown): boolean {
  return (
    typeof err === "object" &&
    err !== null &&
    "code" in err &&
    err.code === "ENOENT"
  );
}
