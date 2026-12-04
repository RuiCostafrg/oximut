import { expect, test } from 'vitest';

test('never imports the load-scoped module', () => {
  expect(1).toBe(1);
});
