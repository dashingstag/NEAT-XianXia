import http from 'node:http';
import { readFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';

// One entry point for both labs. /trail/* serves trail-lab, /cover/*
// serves path-cover-lab; both labs' relative data/ fetches resolve to
// the shared trail-lab generator output.
const roots = {
  '/trail/': '../trail-lab/',
  '/cover/': '../path-cover-lab/',
};
const types = {
  '.html': 'text/html', '.css': 'text/css', '.js': 'text/javascript',
  '.mjs': 'text/javascript', '.json': 'application/json',
  '.bin': 'application/octet-stream',
};

export function resolveRoute(rawUrl) {
  const url = rawUrl?.split('?')[0] ?? '/';
  if (url === '/' || url === '/index.html') return 'index.html';
  for (const [prefix, root] of Object.entries(roots)) {
    if (!url.startsWith(prefix)) continue;
    const rel = url.slice(prefix.length) || 'index.html';
    if (rel.startsWith('data/')) {
      return `../trail-lab/data/${rel.slice(5)}`;
    }
    return root + rel;
  }
  return null;
}

async function serve(rel, res) {
  try {
    const data = await readFile(new URL(rel, import.meta.url));
    res.setHeader('Content-Type',
      types[rel.slice(rel.lastIndexOf('.'))] ?? 'application/octet-stream');
    res.end(data);
  } catch {
    res.writeHead(500);
    res.end('Unable to read file — run the trail_lab generator first');
  }
}

export function createApp() {
  return http.createServer(async (req, res) => {
    const target = resolveRoute(req.url);
    if (target) return serve(target, res);
    res.writeHead(404);
    res.end('Not found');
  });
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  createApp().listen(4177, '127.0.0.1', () => console.log('Local: http://127.0.0.1:4177'));
}
