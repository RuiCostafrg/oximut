/**
 * The V8 young generation Oximut's long-lived Node processes run with.
 *
 * Node sizes the young generation (two semi-spaces) for throughput: it grows to 31 MiB per
 * semi-space on a busy process and keeps every page it ever touched, whether or not anything
 * lives there. Measured on the shared controller after a forced collection, the young
 * generation was 62 MiB committed with nothing in it, out of 350 to 440 MiB resident, and
 * every template, zygote and lane forked from one inherits the same configuration. A cap of
 * 8 MiB per semi-space cut tslog's peak aggregate Pss by 15% with no change in wall or CPU time.
 *
 * `OXIMUT_MAX_SEMI_SPACE_MIB` overrides the cap (0 leaves Node's default); a user's own
 * `--max-semi-space-size`, on the process or in `NODE_OPTIONS`, is never overridden.
 */
export const DEFAULT_MAX_SEMI_SPACE_MIB = 8;

export function semiSpaceArgs(
  existing: readonly string[] = [],
  env: Record<string, string | undefined> = process.env,
): string[] {
  const raw = env.OXIMUT_MAX_SEMI_SPACE_MIB;
  const mib = raw === undefined || raw === '' ? DEFAULT_MAX_SEMI_SPACE_MIB : Number(raw);
  if (!Number.isInteger(mib) || mib < 1) return [];
  const own = [...existing, ...(env.NODE_OPTIONS ?? '').split(/\s+/)];
  if (own.some((argument) => argument.startsWith('--max-semi-space-size'))) return [];
  return [`--max-semi-space-size=${mib}`];
}
