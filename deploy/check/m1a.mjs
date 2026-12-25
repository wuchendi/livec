import { chromium } from 'playwright-core';

const FLV_LIMIT_MS = 3000;
const sleep = ms => new Promise(r => setTimeout(r, ms));

const browser = await chromium.connectOverCDP('http://127.0.0.1:9222');
const context = browser.contexts()[0];
const open = async stream => {
  const page = await context.newPage();
  page.on('pageerror', e => console.log('page error:', e.message));
  await page.goto('http://srs:19850/test/');
  await page.fill('#stream', stream);
  await page.fill('#name', stream);
  return page;
};

const publisher = await open('whip');
await publisher.evaluate(() => publish('clock'));
await sleep(4000);

// HLS viewers who join right after the start must get audio from the first segment on.
const early = await open('whip');
await early.evaluate(() => play('hls'));
await sleep(8000);
const joined = await early.evaluate(() => ({
  played: $('video').currentTime, audioBytes: $('video').webkitAudioDecodedByteCount, status: $('status').textContent,
}));
let failed = !(joined.played > 2 && joined.audioBytes > 0);
console.log(failed ? 'FAIL' : 'PASS', 'whip hls early join', JSON.stringify(joined));
await early.close();

await Promise.all(['rtmp', 'whip'].map(async stream => {
  for (const kind of ['flv', 'hls', 'whep']) {
    const page = await open(stream);
    await page.evaluate(k => play(k), kind).catch(e => console.log(e.message));
    await page.waitForFunction(() => $('video').currentTime > 0, null, { timeout: 10000 }).catch(() => {});
    await sleep(3000);
    const r = await page.evaluate(async () => {
      const video = $('video'), start = video.currentTime, delays = [];
      for (let i = 0; i < 20; i++) {
        delays.push(readDelay(video));
        await new Promise(r => setTimeout(r, 250));
      }
      let audioBytes = video.webkitAudioDecodedByteCount;
      if (player.pc) for (const s of (await player.pc.getStats()).values())
        if (s.type === 'inbound-rtp' && s.kind === 'audio') audioBytes = s.bytesReceived;
      delays.sort((a, b) => a - b);
      return {
        played: video.currentTime - start, size: `${video.videoWidth}x${video.videoHeight}`,
        median: delays[10], max: delays[19],
        audioBytes, flv: player.mediaInfo && { audio: player.mediaInfo.hasAudio, codec: player.mediaInfo.audioCodec }, status: $('status').textContent,
      };
    });
    const ok = r.played > 4 && r.audioBytes > 0 && (kind !== 'flv' || r.median <= FLV_LIMIT_MS);
    failed ||= !ok;
    console.log(ok ? 'PASS' : 'FAIL', stream, kind, JSON.stringify(r));
    await page.close();
  }
}));
console.log('publisher:', await publisher.textContent('#status'));
await browser.close();
process.exit(failed ? 1 : 0);
