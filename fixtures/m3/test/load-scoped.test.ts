import { describe, expect, test } from 'vitest';
import { LIMIT, doubled, table } from '../src/load-scoped';

test('reads the load-time constant', () => {
  expect(LIMIT).toBe(5);
});

describe('collected rows', () => {
  const rows = table();
  test('reads what collection computed', () => {
    expect(rows).toEqual([1, 2]);
  });
});

test('doubles', () => {
  expect(doubled(2)).toBe(4);
});
