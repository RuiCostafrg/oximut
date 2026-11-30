import assert from 'node:assert/strict';
import test from 'node:test';

import { DEFAULT_MAX_SEMI_SPACE_MIB, semiSpaceArgs } from '../heap-flags.ts';

const flag = (mib) => `--max-semi-space-size=${mib}`;

test('the young generation is capped by default', () => {
  assert.deepEqual(semiSpaceArgs([], {}), [flag(DEFAULT_MAX_SEMI_SPACE_MIB)]);
  assert.deepEqual(semiSpaceArgs(['--require', 'x.cjs'], { NODE_OPTIONS: '--no-warnings' }), [
    flag(DEFAULT_MAX_SEMI_SPACE_MIB),
  ]);
});

test('OXIMUT_MAX_SEMI_SPACE_MIB sets the cap, and 0 or anything unusable leaves Node alone', () => {
  assert.deepEqual(semiSpaceArgs([], { OXIMUT_MAX_SEMI_SPACE_MIB: '4' }), [flag(4)]);
  assert.deepEqual(semiSpaceArgs([], { OXIMUT_MAX_SEMI_SPACE_MIB: '' }), [flag(8)]);
  for (const value of ['0', '-1', '1.5', 'many'])
    assert.deepEqual(semiSpaceArgs([], { OXIMUT_MAX_SEMI_SPACE_MIB: value }), [], value);
});

test("a user's own semi-space size is never overridden", () => {
  assert.deepEqual(semiSpaceArgs(['--max-semi-space-size=32'], {}), []);
  assert.deepEqual(semiSpaceArgs([], { NODE_OPTIONS: '--max-semi-space-size=2 --no-warnings' }), []);
  assert.deepEqual(semiSpaceArgs([], { NODE_OPTIONS: '--max-old-space-size=4096' }), [flag(8)]);
});
