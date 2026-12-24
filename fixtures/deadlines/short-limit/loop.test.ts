import { expect, it } from 'vitest';
import { countDown } from '../src/loop.js';

// Takes milliseconds, unless a mutant keeps the loop from ending.
it('counts down', () => {
  expect(countDown(3)).toBe(0);
});
