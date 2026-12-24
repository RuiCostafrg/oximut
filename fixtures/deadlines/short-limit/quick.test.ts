import { expect, it } from 'vitest';
import { isPositive } from '../src/quick.js';

// The first test kills the mutants at once; the file as a whole takes 8 s.
it('checks the boundary', () => {
  expect(isPositive(1)).toBe(true);
  expect(isPositive(0)).toBe(false);
});

it('takes its time', async () => {
  await new Promise((resolve) => setTimeout(resolve, 8000));
  expect(isPositive(1)).toBe(true);
});
