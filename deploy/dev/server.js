// Development front: serves the built web app and forwards requests to the livec service and SRS.
const { API_URL: API = 'http://livec-api-1:8080', SRS_URL: SRS = 'http://livec-srs-1:19850', LIVEKIT_URL: LIVEKIT = 'http://livec-livekit-1:7880', REPLAY_URL: REPLAY = 'http://livec-replay-1:8080' } = process.env;
const APP = `${import.meta.dir}/../../web/dist`;

function target(method, path) {
  if (/^\/api\/(rooms|seats|session|me|users|audit)(\/|$)/.test(path)) return API;
  if (method === 'GET' && /^\/live\/[\w-]+\.(flv|m3u8|ts)$/.test(path)) return SRS;
  if (method === 'GET' && path.startsWith('/replay/')) return REPLAY;
  if (['POST', 'DELETE'].includes(method) && /^\/rtc\/v1\/(whip|whep)\/$/.test(path)) return SRS;
}

Bun.serve({
  port: process.env.PORT,
  idleTimeout: 60,
  // Passes LiveKit signalling through; media uses WebRTC directly
  websocket: {
    open(client) {
      const upstream = client.data.upstream = new WebSocket(client.data.url);
      upstream.binaryType = 'arraybuffer';
      upstream.onopen = () => client.data.queue.splice(0).forEach(m => upstream.send(m));
      upstream.onmessage = e => client.send(typeof e.data === 'string' ? e.data : new Uint8Array(e.data));
      upstream.onclose = () => client.close();
    },
    message({ data }, message) {
      if (data.upstream.readyState === WebSocket.OPEN) data.upstream.send(message);
      else data.queue.push(message);
    },
    close: client => client.data.upstream.close(),
  },
  async fetch(req, server) {
    const { pathname, search } = new URL(req.url);
    if (req.method === 'GET' && pathname.startsWith('/livekit/rtc')) {
      const url = LIVEKIT + pathname.slice('/livekit'.length) + search;
      if (server.upgrade(req, { data: { url: url.replace('http', 'ws'), queue: [] } })) return;
      return fetch(url).catch(() => new Response('Service unavailable', { status: 502 }));
    }
    const base = target(req.method, pathname);
    if (base) {
      const headers = {};
      for (const name of ['Content-Type', 'Authorization']) if (req.headers.has(name)) headers[name] = req.headers.get(name);
      return fetch(base + pathname + search, {
        method: req.method, headers, signal: req.signal, body: req.method === 'GET' ? undefined : await req.text(),
      }).catch(() => new Response('Service unavailable', { status: 502 }));
    }
    // URL parsing already removed any `..`; unknown paths belong to the app's own router
    if (req.method === 'GET') {
      const file = Bun.file(APP + pathname);
      return new Response(pathname !== '/' && (await file.exists()) ? file : Bun.file(`${APP}/index.html`));
    }
    return new Response('Not found', { status: 404 });
  },
});
