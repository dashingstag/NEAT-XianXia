import test from 'node:test';
import assert from 'node:assert/strict';
import { createApp, resolveRoute } from './server.mjs';

test('resolveRoute maps root, trail, cover, and shared data paths', () => {
  assert.equal(resolveRoute('/'), 'index.html');
  assert.equal(resolveRoute('/index.html?x=1'), 'index.html');
  assert.equal(resolveRoute('/trail/'), '../trail-lab/index.html');
  assert.equal(resolveRoute('/trail/app.js'), '../trail-lab/app.js');
  assert.equal(resolveRoute('/cover/'), '../path-cover-lab/index.html');
  assert.equal(resolveRoute('/cover/app.js'), '../path-cover-lab/app.js');
  assert.equal(resolveRoute('/trail/data/world.json'), '../trail-lab/data/world.json');
  assert.equal(resolveRoute('/cover/data/world.json'), '../trail-lab/data/world.json');
  assert.equal(resolveRoute('/unknown'), null);
});

test('path-network-lab HTTP server integrates root, trail, cover, and 404 routes', async () => {
  const server = createApp();
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
  const { port } = server.address();
  const base = `http://127.0.0.1:${port}`;
  try {
    const rootRes = await fetch(`${base}/`);
    assert.equal(rootRes.status, 200);
    assert.match(rootRes.headers.get('content-type') ?? '', /text\/html/);

    const trailRes = await fetch(`${base}/trail/`);
    assert.equal(trailRes.status, 200);

    const coverRes = await fetch(`${base}/cover/`);
    assert.equal(coverRes.status, 200);

    const missingRes = await fetch(`${base}/does-not-exist`);
    assert.equal(missingRes.status, 404);
  } finally {
    await new Promise((resolve) => server.close(resolve));
  }
});
