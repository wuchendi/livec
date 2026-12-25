import { chromium } from 'playwright-core';
import { AccessToken, EgressClient, EncodingOptions, StreamOutput, StreamProtocol, VideoCodec } from 'livekit-server-sdk';

const { LIVEKIT_API_KEY: key, LIVEKIT_API_SECRET: secret } = process.env;
const STAGE_LIMIT_MS = 500;
const sleep = ms => new Promise(r => setTimeout(r, ms));
const browser = await chromium.connectOverCDP('http://127.0.0.1:9222');
const context = browser.contexts()[0];
let failed = false;
const report = (ok, name, data) => { failed ||= !ok; console.log(ok ? 'PASS' : 'FAIL', name, JSON.stringify(data)); };

const join = async identity => {
  const token = new AccessToken(key, secret, { identity, ttl: '10m' });
  token.addGrant({ roomJoin: true, room: 'stage' });
  const page = await context.newPage();
  page.on('pageerror', e => console.log(identity, 'page error:', e.message));
  await page.goto('http://srs:19850/test/cohost.html');
  await page.fill('#url', 'ws://livekit:7880');
  await page.fill('#token', await token.toJwt());
  await page.evaluate(() => join('clock'));
  return page;
};

const host = await join('host');
const guest = await join('guest1');

const egress = new EgressClient('http://livekit:7880', key, secret);
const info = await egress.startRoomCompositeEgress('stage',
  { stream: new StreamOutput({ protocol: StreamProtocol.RTMP, urls: ['rtmp://srs/live/stage'] }) },
  { layout: 'grid', encodingOptions: new EncodingOptions({
    width: 1920, height: 1080, framerate: 30, videoCodec: VideoCodec.H264_MAIN, videoBitrate: 4000, keyFrameInterval: 2,
    audioBitrate: 128, audioFrequency: 48000,
  }) });

await sleep(4000);
await join('guest2');
await sleep(6000);

for (const [name, page, from] of [['host to guest', guest, 'host'], ['guest to host', host, 'guest1'], ['RTMP ingress to guest', guest, 'obs']]) {
  const r = await page.evaluate(async from => {
    const video = document.querySelector(`video[data-identity="${from}"]`), delays = [];
    if (!video) return { error: 'no video' };
    for (let i = 0; i < 20; i++) { delays.push(readDelay(video)); await new Promise(r => setTimeout(r, 150)); }
    delays.sort((a, b) => a - b);
    const track = [...room.remoteParticipants.get(from).audioTrackPublications.values()][0]?.track;
    return { median: delays[10], max: delays[19], size: `${video.videoWidth}x${video.videoHeight}`, audioBytes: (await track?.getReceiverStats())?.bytesReceived };
  }, from);
  report(r.audioBytes > 0 && (from === 'obs' || r.median < STAGE_LIMIT_MS), name, r);
}
report(await host.evaluate(() => !document.querySelector('[data-identity="host"]')), 'host does not receive own media', {});

const [result] = await egress.listEgress({ egressId: info.egressId });
report(result.status === 1, 'composite active', { status: result.status, error: result.error });
await Promise.all(['flv', 'hls'].map(async kind => {
  const page = await context.newPage();
  await page.goto('http://srs:19850/test/');
  await page.fill('#stream', 'stage');
  await page.evaluate(k => play(k), kind);
  await page.waitForFunction(() => $('video').currentTime > 0, null, { timeout: 12000 }).catch(() => {});
  await sleep(4000);
  const r = await page.evaluate(async () => {
    const video = $('video'), delays = [];
    for (let i = 0; i < 20; i++) { delays.push(readDelay(video, 0.5)); await new Promise(r => setTimeout(r, 150)); }
    delays.sort((a, b) => a - b);
    return {
      played: video.currentTime, size: `${video.videoWidth}x${video.videoHeight}`, median: delays[10], max: delays[19],
      audioBytes: video.webkitAudioDecodedByteCount, status: $('status').textContent,
    };
  });
  report(r.played > 2 && r.audioBytes > 0, `composite ${kind}`, r);
  await page.locator('#video').screenshot({ path: `/out/${kind}.png` });
}));
process.exit(failed ? 1 : 0);
