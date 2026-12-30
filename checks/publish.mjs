import { button, call, check, confirm, createRoom, open, picture, plays, shows, signIn, SITE } from './browser.mjs';

const phone = await open('phone', true, {
  userAgent: 'Mozilla/5.0 (Linux; Android 15; Pixel 9) AppleWebKit/537.36 Chrome/140.0.0.0 Mobile Safari/537.36',
  viewport: { width: 412, height: 915 }, isMobile: true, hasTouch: true,
});
const computer = await open('computer'), viewer = await open('viewer');

// Chrome's test camera has one side only. Here the front camera is red and the back camera blue; tones tell the sounds apart
const devices = () => {
  const media = (color, tone) => {
    const tracks = [];
    if (color) {
      const canvas = Object.assign(document.createElement('canvas'), { width: 1280, height: 720 }), g = canvas.getContext('2d');
      let n = 0;
      setInterval(() => { g.fillStyle = color; g.fillRect(0, 0, 1280, 720); g.fillStyle = '#fff'; g.fillRect(n++ % 1280, 600, 40, 40); }, 33);
      tracks.push(...canvas.captureStream(30).getTracks());
    }
    if (tone) {
      const audio = new AudioContext(), source = audio.createOscillator(), out = audio.createMediaStreamDestination();
      source.frequency.value = tone; source.connect(out); source.start();
      tracks.push(...out.stream.getTracks());
    }
    return new MediaStream(tracks);
  };
  navigator.mediaDevices.getUserMedia = async ({ video, audio }) =>
    media(video && ((video.facingMode?.exact ?? video.facingMode) === 'environment' ? '#00f' : '#f00'), audio && 1500);
  navigator.mediaDevices.getDisplayMedia = async () => media('#0f0', 440);
};
await phone.addInitScript(devices);
await computer.addInitScript(devices);

const hide = isHidden => phone.evaluate(hidden => {
  Object.defineProperty(document, 'hidden', { value: hidden, configurable: true });
  document.dispatchEvent(new Event('visibilitychange'));
}, isHidden);
// Waits until the viewer sees this color: 0 red, 1 green, 2 blue
const sees = channel => viewer.waitForFunction(channel => {
  const video = document.querySelector('video');
  if (!video?.videoWidth) return false;
  const g = Object.assign(document.createElement('canvas'), { width: 4, height: 4 }).getContext('2d');
  g.drawImage(video, 0, 0, 4, 4);
  const color = [...g.getImageData(1, 1, 1, 1).data].slice(0, 3);
  return color[channel] > 150 && color.every((value, i) => i === channel || value < 100);
}, channel);
/** Loudness of the two tones for the viewer, in dB. */
const hears = () => viewer.evaluate(async () => {
  const audio = new AudioContext(), analyser = audio.createAnalyser(), bins = new Float32Array(1024);
  analyser.fftSize = 2048;
  audio.createMediaStreamSource(document.querySelector('video').captureStream()).connect(analyser);
  await new Promise(r => setTimeout(r, 2000));
  analyser.getFloatFrequencyData(bins);
  return [440, 1500, 5000].map(tone => Math.round(bins[Math.round(tone / (audio.sampleRate / 2048))]));
});

await signIn(phone, '/studio');
const room = await createRoom(phone, `check ${Date.now()}`);
try {
  await button(phone, '开始直播').click();
  await button(phone, '摄像头').waitFor();
  await check('a phone offers no screen', button(phone, '屏幕').waitFor({ state: 'detached' }));
  await button(phone, '摄像头').click();
  await check('phone is live', shows(phone, '观众正在看你的直播', 20));
  await check('statistics appear', shows(phone, /\d+×\d+ · \d+ 帧\/秒 · \d+\.\d Mbps/));
  await signIn(viewer, `/rooms/${room}`);
  await check('viewer sees the front camera', plays(viewer).then(() => sees(0)));

  let connections = 0;
  viewer.on('request', r => { if (/\/whep\/|\.flv|\.m3u8/.test(r.url())) connections++; });
  await button(phone, '切换摄像头').click();
  await check('viewer sees the back camera', sees(2));
  await check('viewer stayed connected', Promise.resolve().then(() => { if (connections) throw new Error(`${connections} new connections`); }));
  await picture(phone, 'publish-phone');

  await hide(true);
  await check('leaving the page interrupts', shows(viewer, '主播暂时离开'));
  await hide(false);
  await check('returning continues with the same camera', shows(phone, '观众正在看你的直播').then(() => plays(viewer)).then(() => sees(2)));
  await button(phone, '停止推流').click();
  await check('stopping interrupts', shows(viewer, '主播暂时离开'));

  // Shares the session of the viewer
  await computer.goto(`${SITE}/studio/${room}`);
  await button(computer, '屏幕').click();
  await check('viewer sees the shared screen', sees(1));
  const [screen, microphone, nothing] = await hears();
  console.log(`screen ${screen} dB, microphone ${microphone} dB, background ${nothing} dB`);
  await check('viewer hears screen and microphone', (async () => {
    if (Math.min(screen, microphone) < nothing + 30) throw new Error('a sound is missing');
  })());
  await picture(computer, 'publish-screen');
  await button(computer, '结束直播').click();
  await confirm(computer, '结束直播');
  await check('broadcast ends', shows(viewer, '直播已结束'));
}
catch (e) { console.log('stopped:', e.message.split('\n')[0]); process.exitCode = 1; }
await call(phone, 'DELETE', `/rooms/${room}/broadcast`).catch(() => {});
await call(phone, 'DELETE', `/rooms/${room}`);
await call(phone, 'DELETE', '/session');
process.exit();
