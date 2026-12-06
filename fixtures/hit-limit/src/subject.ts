export function count(limit: number): number {
  let total = 0;
  for (let index = 0; index < limit; index++) total++;
  return total;
}
