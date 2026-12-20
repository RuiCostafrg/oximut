export function count(limit: number): number {
  let total = 0;
  for (let index = 0; index < limit; index++) total++;
  return total;
}

// Flipped, the first update runs once and leaves a loop that never ends and never takes a
// mutated branch again.
export function countByStep(limit: number): number {
  let step = 0;
  step++;
  let total = 0;
  for (let index = 0; index < limit; index += step) total++;
  return total;
}
