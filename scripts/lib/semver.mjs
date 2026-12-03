// Minimal semver comparison for the release guard. Versions produced by
// changesets are always `x.y.z` (optionally `-prerelease`), so a numeric
// compare of the core triple plus the prerelease rule is enough — and avoids
// a dependency in the release path.
export function compareVersions(a, b) {
  const core = (v) => v.split('-')[0].split('.').map((n) => Number.parseInt(n, 10) || 0);
  const pa = core(a);
  const pb = core(b);
  for (let i = 0; i < 3; i += 1) {
    const d = (pa[i] ?? 0) - (pb[i] ?? 0);
    if (d !== 0) return d;
  }
  const pre = (v) => v.includes('-');
  if (pre(a) !== pre(b)) return pre(a) ? -1 : 1;
  // Same core, no prerelease: `0.1` and `0.1.0` are the same version.
  if (!pre(a)) return 0;
  // Same core, both prereleases: lexical order is good enough here.
  return a.localeCompare(b);
}
