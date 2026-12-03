import test from 'node:test';
import assert from 'node:assert/strict';

import { compareVersions } from './semver.mjs';

test('orders the versions the release guard cares about', () => {
  // The bug this guards against: a normal bump (0.1.0 -> 0.1.1) is not a
  // reason to refuse publishing.
  assert.ok(compareVersions('0.1.1', '0.1.0') > 0);
  assert.ok(compareVersions('0.1.0', '0.1.1') < 0);
  assert.equal(compareVersions('0.1.1', '0.1.1'), 0);

  assert.ok(compareVersions('0.2.0', '0.1.9') > 0);
  assert.ok(compareVersions('1.0.0', '0.99.99') > 0);
  assert.ok(compareVersions('10.0.0', '9.9.9') > 0, 'numeric, not lexical');
});

test('prereleases sort below their release', () => {
  assert.ok(compareVersions('1.0.0-beta', '1.0.0') < 0);
  assert.ok(compareVersions('1.0.0', '1.0.0-rc.1') > 0);
  assert.ok(compareVersions('1.0.0-alpha', '1.0.0-beta') < 0);
});

test('tolerates the shapes the registry returns', () => {
  assert.equal(compareVersions('0.1', '0.1.0'), 0);
  assert.ok(compareVersions('0.1.1', '0.1') > 0);
});
