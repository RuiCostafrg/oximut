import { expect, test } from 'vitest';
import { count } from '../src/subject';

test('counts up to the limit', () => {
  expect(count(3)).toBe(3);
});
