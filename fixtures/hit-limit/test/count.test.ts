import { expect, test } from 'vitest';
import { count, countByStep } from '../src/subject';

test('counts up to the limit', () => {
  expect(count(3)).toBe(3);
});

test('counts up to the limit by a step', () => {
  expect(countByStep(3)).toBe(3);
});
