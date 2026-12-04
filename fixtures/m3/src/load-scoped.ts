// `LIMIT` is evaluated at module load and `table` only while a suite is collected;
// neither runs inside a test, and only load-scoped.test.ts imports this module.
export const LIMIT = 2 + 3;

export function table(): number[] {
  return [1, 1 + 1];
}

export function doubled(value: number): number {
  return value * 2;
}
