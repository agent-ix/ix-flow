export type Invariants = Record<string, unknown>;
export function loadModule(path: string): Promise<Invariants>;
export function compose(
  binary: string,
  skill: Invariants,
  caller: Invariants,
): Invariants;
export function evaluate(
  invariants: Invariants,
  request: unknown,
): Record<string, unknown>;
export function evaluateBatch(
  provider: unknown,
  invariants: Invariants,
  request: unknown,
): Record<string, unknown>;
export function failed(err: unknown): { error: unknown };
