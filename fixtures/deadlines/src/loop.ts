export function countDown(from: number): number {
  let left = from;
  while (left !== 0) left = left - 1;
  return left;
}
