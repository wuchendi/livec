import { button, call, check, createRoom, open, picture, shows, signIn, SITE } from './browser.mjs';

const WAIT = 60; // s; without a graphics card the first pictures take long
/** Where the camera shows the face and the shutters behind the person, as parts of the picture: x, y, width, height. */
const FACE = [0.5, 0.42, 0.08, 0.16], ROOM = [0.05, 0.35, 0.2, 0.5];
const EFFECT_FILES = /\/assets\/(worker|engine|clock|vision_|selfie_)/, SEGMENTER_FILES = /\/assets\/(vision_|selfie_)/;

const streamer = await open('streamer'), viewer = await open('viewer', true);
const requests = [], violations = [];
streamer.on('request', r => requests.push(r.url()));
streamer.on('console', m => m.text().startsWith('violation') && violations.push(m.text()));
await streamer.addInitScript(() => {
  document.addEventListener('securitypolicyviolation', e => console.log('violation', e.violatedDirective, e.blockedURI));
  // Every track that keeps a device open
  window.tracks = [];
  const devices = navigator.mediaDevices, { getUserMedia } = devices, { clone } = MediaStreamTrack.prototype;
  devices.getUserMedia = async constraints => {
    const stream = await getUserMedia.call(devices, constraints);
    window.tracks.push(...stream.getTracks());
    return stream;
  };
  MediaStreamTrack.prototype.clone = function () { const copy = clone.call(this); window.tracks.push(copy); return copy; };
});
streamer.on('worker', worker => worker.evaluate(() => {
  self.addEventListener('securitypolicyviolation', e => console.log('violation', e.violatedDirective, e.blockedURI));
  self.contexts = new Set();
  const { getContext } = OffscreenCanvas.prototype;
  OffscreenCanvas.prototype.getContext = function (type, options) {
    const context = getContext.call(this, type, options);
    if (type === 'webgl2' && context) self.contexts.add(context);
    return context;
  };
}).catch(() => {}));

const sleep = seconds => new Promise(r => setTimeout(r, seconds * 1000));
const expect = (isTrue, text) => { if (!isTrue) throw new Error(text); };
/** Repeats `read` until `isGood` accepts its result, which it returns. */
async function until(read, isGood, seconds = WAIT) {
  const end = Date.now() + seconds * 1000;
  for (;;) {
    const value = await read();
    if (value && isGood(value)) return value;
    if (Date.now() > end) throw new Error(`last: ${JSON.stringify(value)}`);
    await sleep(0.5);
  }
}
/** Mean colour, its distance from grey, and fineness of the face and the room in the video with this label. */
const look = (page, label) => page.evaluate(([label, ...places]) => {
  const video = document.querySelector(`video[aria-label="${label}"]`);
  if (!video?.videoWidth) return;
  const canvas = Object.assign(document.createElement('canvas'), { width: 640, height: 360 }), pen = canvas.getContext('2d');
  pen.drawImage(video, 0, 0, 640, 360);
  const [face, room] = places.map(([x, y, w, h]) => {
    const { data, width, height } = pen.getImageData(x * 640, y * 360, w * 640, h * 360), mean = [0, 0, 0];
    let detail = 0;
    for (let i = 0; i < data.length; i += 4) for (let c = 0; c < 3; c++) mean[c] += data[i + c] / (width * height);
    for (let i = 0; i < data.length - 4 * width; i += 4)
      detail += (Math.abs(data[i + 1] - data[i + 5]) + Math.abs(data[i + 1] - data[i + 1 + 4 * width])) / (width * height);
    return { mean: mean.map(Math.round), colour: Math.round(Math.max(...mean) - Math.min(...mean)), detail: +detail.toFixed(1) };
  });
  return { face, room };
}, [label, FACE, ROOM]);
const dialog = streamer.getByRole('dialog');
const previews = isGood => until(() => look(streamer, '特效预览'), isGood);
const watches = (isGood, page = viewer) => until(() => look(page, '直播画面'), isGood);
const status = async (page = streamer, id = room) => (await call(page, 'GET', `/rooms/${id}`)).room.status;
const openDialog = () => button(streamer, '美颜与声音').click();
const closeDialog = async () => { await streamer.keyboard.press('Escape'); await dialog.waitFor({ state: 'detached' }); };
const choose = async (list, option) => {
  await dialog.getByRole('combobox', { name: list }).click();
  await streamer.getByRole('option', { name: option }).click();
};
const slide = async (name, ...keys) => { for (const key of keys) await dialog.getByRole('slider', { name }).press(key); };
const released = () => until(async () => ({
  open: await streamer.evaluate(() => window.tracks.filter(t => t.readyState === 'live').length),
  opened: await streamer.evaluate(() => window.tracks.length), workers: streamer.workers().length,
}), ({ open, opened, workers }) => opened && !open && !workers, 15);
/** Loudness of the tone of the microphone for the viewer, in dB. */
const loudness = () => viewer.evaluate(async () => {
  const audio = new AudioContext(), analyser = new AnalyserNode(audio, { fftSize: 2048, smoothingTimeConstant: 0 }), bins = new Float32Array(1024);
  audio.createMediaStreamSource(document.querySelector('video').captureStream()).connect(analyser);
  let power = 0;
  for (let i = 0; i < 20; i++) {
    await new Promise(r => setTimeout(r, 100));
    analyser.getFloatFrequencyData(bins);
    power += 10 ** (bins[Math.round(1000 / (audio.sampleRate / 2048))] / 10) / 20;
  }
  await audio.close();
  return Math.round(10 * Math.log10(power));
});

/** The same once it is steady, because the browser amplifies a microphone too much at first. */
async function hears() {
  let last = await loudness();
  return until(async () => { const former = last; last = await loudness(); return { former, last }; }, ({ former, last }) => Math.abs(former - last) < 1).then(({ last }) => last);
}

await signIn(streamer, '/studio');
const room = await createRoom(streamer, 'effects');
await viewer.goto(`${SITE}/rooms/${room}`);
await button(streamer, '开始直播').click();

// The dialog before going live
await openDialog();
let plain;
await check('the dialog shows the plain camera', previews(({ face, room }) => face.colour > 20 && room.detail > 1).then(seen => { plain = seen; }));
console.log('plain', JSON.stringify(plain));
await check('no file of the effects is loaded before their use', (async () => expect(!requests.some(url => EFFECT_FILES.test(url)), requests.join(' ')))());
await slide('磨皮', 'End');
await check('smoothing changes the face', previews(({ face }) => face.detail < plain.face.detail * 0.8));
await check('smoothing loads nothing that finds people', (async () =>
  expect(requests.some(url => EFFECT_FILES.test(url)) && !requests.some(url => SEGMENTER_FILES.test(url)), requests.join(' ')))());
await slide('磨皮', 'Home');
await choose('风格', '黑白');
await slide('强度', 'End');
await check('a filter takes the colours away', previews(({ face }) => face.colour < 5));
await choose('风格', '原色');
const isSharpFace = face => face.detail > plain.face.detail * 0.7 && face.colour > 15;
await choose('模式', '虚化');
await check('the background is blurred and the person is not', previews(({ face, room }) => room.detail < plain.room.detail / 2 && isSharpFace(face)));
await picture(streamer, 'effects-blur');
await choose('模式', '渐变');
await check('a gradient hides the room', previews(({ face, room }) => room.detail < 1 && Math.min(...room.mean) > 190 && isSharpFace(face)));
await choose('模式', '我的图片');
const green = await streamer.evaluate(() => {
  const canvas = Object.assign(document.createElement('canvas'), { width: 640, height: 360 }), pen = canvas.getContext('2d');
  pen.fillStyle = '#0c0'; pen.fillRect(0, 0, 640, 360);
  return canvas.toDataURL('image/png').split(',')[1];
});
await streamer.getByLabel('背景图片').setInputFiles({ name: 'green.png', mimeType: 'image/png', buffer: Buffer.from(green, 'base64') });
await check('an own picture hides the room', previews(({ face, room: { mean } }) => mean[1] > 170 && mean[0] < 60 && mean[2] < 60 && isSharpFace(face)));
await picture(streamer, 'effects-image');
await choose('风格', '黑白');
await slide('磨皮', 'End');
await slide('音量', 'Home', ...Array(5).fill('ArrowRight'));
// It would take the tone for noise
await dialog.getByRole('checkbox', { name: '降噪' }).click();
await closeDialog();
await check('closing the dialog releases the devices', released());

await streamer.reload();
await openDialog();
await check('the choices survive a reload', (async () => {
  await button(dialog, '更换图片').waitFor();
  const seen = await Promise.all([
    dialog.getByRole('slider', { name: '磨皮' }).getAttribute('aria-valuenow'),
    dialog.getByRole('slider', { name: '音量' }).getAttribute('aria-valuenow'),
    dialog.getByRole('combobox', { name: '风格' }).innerText(), dialog.getByRole('combobox', { name: '模式' }).innerText(),
    dialog.getByRole('checkbox', { name: '降噪' }).isChecked(),
  ]);
  expect(seen.join() === '100,25,黑白,我的图片,false', seen.join());
})());
const isGreyPicture = ({ face, room }) => face.colour < 12 && room.colour < 12 && room.detail < plain.room.detail / 3;
await check('the own picture is back', previews(isGreyPicture));
await closeDialog();

// A background that does not load, before going live
await streamer.route('**/*.wasm', route => route.abort());
await streamer.reload();
await button(streamer, '摄像头').click();
await check('a background that does not load asks first', shows(streamer, '背景没有加载成功', WAIT));
const whips = () => requests.filter(url => url.endsWith('/whip')).length;
await sleep(5);
await check('nothing is published without consent', (async () => expect(!whips() && await status() === 'ready', `${whips()} ${await status()}`))());
await button(streamer, '不用特效继续').click();
await check('live after the consent', shows(streamer, '观众正在看你的直播', WAIT));
const isPlain = ({ face, room }) => face.colour > 15 && room.detail > plain.room.detail / 2;
await check('the viewer sees the plain camera', watches(isPlain));
await check('the streamer knows it', shows(streamer, '现在画面里能看到你的房间'));
const quiet = await hears();

// A change tries again
await streamer.unroute('**/*.wasm');
await openDialog();
await slide('磨皮', 'ArrowLeft');
await slide('音量', ...Array(15).fill('ArrowRight'));
await closeDialog();
await check('the viewer sees the filter and the own picture', watches(isGreyPicture));
const began = Date.now();
await picture(viewer, 'effects-viewer');
const loud = await hears();
console.log(`volume 25%: ${quiet} dB, 100%: ${loud} dB`);
await check('the viewer hears the changed volume', (async () => expect(Math.abs(loud - quiet - 12) <= 2, 'expected 12 dB more'))());

// A tab that is really in the background. Playwright makes its pages believe that they are in front, so this uses the protocol of Chrome itself.
// Meanwhile the first page keeps its effects. A user can have one broadcast, so this needs a second user, who also watches
await call(streamer, 'POST', '/users', { username: 'second', password: 'rain on a tin roof', role: 'streamer' });
const second = await open('second', true);
await signIn(second, '/studio', 'second', 'rain on a tin roof');
const { webSocketDebuggerUrl } = await (await fetch('http://127.0.0.1:9223/json/version')).json();
const socket = new WebSocket(webSocketDebuggerUrl), answers = new Map();
await new Promise((resolve, reject) => { socket.onopen = resolve; socket.onerror = reject; });
socket.onmessage = ({ data }) => { const { id, result, error } = JSON.parse(data); answers.get(id)?.(error ? Promise.reject(new Error(error.message)) : result); };
let lastId = 0;
const send = (method, params = {}, sessionId) => new Promise(resolve => {
  answers.set(++lastId, resolve);
  socket.send(JSON.stringify({ id: lastId, method, params, sessionId }));
});
const session = (await second.context().cookies()).find(({ name }) => name === '__Host-livec');
const settings = { picture: { smooth: 1, background: 'blur' } };
const isBlurred = ({ face, room }) => room.detail < plain.room.detail / 2 && face.colour > 15;
const isBlack = ({ face, room }) => [face, room].every(({ mean, detail }) => Math.max(...mean) < 16 && detail < 1);
const programs = { worker: /\/worker-/, fallback: /\/clock-/ };

/** Counts for 21 s how often the box moved for the viewer, and the longest time without. */
const movement = () => second.evaluate(async () => {
  const pen = Object.assign(document.createElement('canvas'), { width: 32, height: 1 }).getContext('2d', { willReadFrequently: true });
  let place, moves = 0, last = performance.now(), longest = 0;
  for (const end = last + 21_000; performance.now() < end;) {
    const video = document.querySelector('video'), now = performance.now();
    if (video?.videoWidth) {
      pen.drawImage(video, 0, 0, video.videoWidth, video.videoHeight * 0.1, 0, 0, 32, 1);
      const { data } = pen.getImageData(0, 0, 32, 1);
      const magenta = Array.from({ length: 32 }, (_, i) => data[4 * i] + data[4 * i + 2] - 2 * data[4 * i + 1]), next = magenta.indexOf(Math.max(...magenta));
      if (next !== place) { place = next; moves++; last = now; }
    }
    longest = Math.max(longest, now - last);
    await new Promise(r => setTimeout(r, 50));
  }
  return { moves, longest: Math.round(longest) };
});

for (const way of ['worker', 'fallback']) {
  // A room of its own, because SRS may still hold the stream of the former tab for some seconds
  const { id: other } = await call(second, 'POST', '/rooms', { name: way, mode: 'standard' });
  await second.goto(`${SITE}/rooms/${other}`);
  const { targetId } = await send('Target.createTarget', { url: 'about:blank' });
  const { sessionId } = await send('Target.attachToTarget', { targetId, flatten: true });
  const run = async expression => (await send('Runtime.evaluate', { expression, userGesture: true, awaitPromise: true, returnByValue: true }, sessionId)).result.value;
  await call(second, 'POST', `/rooms/${other}/broadcast`);
  await send('Page.enable', {}, sessionId);
  await send('Network.setCookie', { name: session.name, value: session.value, url: SITE, path: '/', secure: true, httpOnly: true }, sessionId);
  await send('Page.addScriptToEvaluateOnNewDocument', {
    source: `localStorage.setItem('effects', ${JSON.stringify(JSON.stringify(settings))});${way === 'fallback' ? 'delete globalThis.MediaStreamTrackProcessor;' : ''}`,
  }, sessionId);
  await send('Page.navigate', { url: `${SITE}/studio/${other}` }, sessionId);
  await until(() => run(`(() => { const start = [...document.querySelectorAll('button')].find(b => b.textContent.trim() === '摄像头'); start?.click(); return !!start; })()`), Boolean);
  await check(`${way}: live`, until(() => status(second, other), now => now === 'live'));
  await check(`${way}: the viewer sees a blurred background`, watches(isBlurred, second));
  const front = await send('Target.createTarget', { url: 'about:blank' });
  await check(`${way}: the tab is in the background`, until(() => run('document.hidden'), Boolean, 15));
  // Until the viewer sees what is made there
  await sleep(5);
  const seen = await movement();
  console.log(way, JSON.stringify(seen));
  await check(`${way}: the picture goes on in the background`, (async () => expect(seen.moves > 10 && seen.longest < 5000, 'the picture stands still'))());
  await check(`${way}: the effects do too`, watches(isBlurred, second));
  const files = await run(`document.hidden && performance.getEntriesByType('resource').map(e => e.name).join(' ')`);
  await check(`${way}: this way was used all the time`, (async () => expect(
    files && programs[way].test(files) && (way === 'fallback' || !programs.fallback.test(files)) && !await run(`document.body.textContent.includes('特效已停止')`), String(files)))());
  if (way === 'fallback') {
    await run(`WebGL2RenderingContext.prototype.drawArrays = () => { throw new Error('broken by the check'); }`);
    await check('a failure in the background hides the room', watches(isBlack, second));
    const count = () => second.evaluate(() => document.querySelector('video').getVideoPlaybackQuality().totalVideoFrames), before = await count();
    await sleep(5);
    const more = await count() - before;
    await check('the black picture goes on there', (async () => expect(more > 25 && await run('document.hidden'), `${more} pictures in 5 s`))());
  }
  await call(second, 'DELETE', `/rooms/${other}/broadcast`);
  for (const id of [targetId, front.targetId]) await send('Target.closeTarget', { targetId: id });
}

// The library that finds people would send its statistics by now
await sleep(Math.max(0, 65 - (Date.now() - began) / 1000));
await check('the picture still has its effects', watches(isGreyPicture));
await check('all requests go to the own site', (async () => {
  const others = requests.filter(url => !/^(blob:|data:)/.test(url) && new URL(url).origin !== SITE);
  expect(requests.some(url => url.endsWith('.wasm')) && !others.length, others.join(' '));
})());
await check('the policy of the front is not violated', (async () => expect(!violations.length, violations.join('; ')))());
const [worker] = streamer.workers();
await worker.evaluate(() => fetch('https://elsewhere.internal/').catch(() => {}));
await check('a violation in the worker would show', until(() => violations.length, Boolean, 15));

await worker.evaluate(() => { for (const context of self.contexts) context.getExtension('WEBGL_lose_context')?.loseContext(); });
/** Black takes the place of the last picture with effects, and the room never shows. */
const hides = () => until(() => look(viewer, '直播画面').then(seen => {
  expect(!seen || isGreyPicture(seen) || isBlack(seen), JSON.stringify(seen));
  return seen;
}), isBlack);
await check('after a lost WebGL context the viewer sees black and never the room', hides());
await check('the sound goes on', hears().then(now => expect(Math.abs(now - loud) <= 2, `${now} dB instead of ${loud}`)));
await check('the streamer is told so', shows(streamer, '背景特效已停止'));
await check('the broadcast goes on', (async () => expect(whips() === 1 && await status() === 'live', `${whips()} ${await status()}`))());

// Chrome can lose track of a picture on its way through the graphics card; then it takes no more of them
await openDialog();
await slide('磨皮', 'ArrowLeft');
await closeDialog();
await check('a change brings the effects back', watches(isGreyPicture));
await streamer.getByText('背景特效已停止').waitFor({ state: 'detached' });
await streamer.workers().at(-1).evaluate(() => { WritableStreamDefaultWriter.prototype.write = () => new Promise(() => {}); });
const frames = () => viewer.evaluate(() => document.querySelector('video').getVideoPlaybackQuality().totalVideoFrames);
const counts = [];
await check('when the browser takes no more pictures, others follow and never show the room', until(async () => {
  const seen = await look(viewer, '直播画面');
  // The player may connect again meanwhile and then has no picture
  expect(!seen || isGreyPicture(seen), JSON.stringify(seen));
  counts.push(await frames());
  return counts;
}, () => streamer.workers().some(w => programs.fallback.test(w.url())) && counts.at(-1) - counts.at(-7) > 20));
console.log('frames for the viewer, twice per second:', counts.join(' '));
await check('the streamer is told of no failure', (async () => expect(!await streamer.getByText('背景特效已停止').count(), 'told'))());
await streamer.workers().find(w => programs.fallback.test(w.url())).evaluate(() => { self.postMessage = () => {}; });
await check('when the page has no pictures either, the viewer sees black and never the room', hides());
await check('the streamer is told so again', shows(streamer, '背景特效已停止'));
await check('the broadcast still goes on', (async () => expect(whips() === 1 && await status() === 'live', `${whips()} ${await status()}`))());
await button(streamer, '停止推流').click();
await check('stopping releases the devices', released());
await call(streamer, 'DELETE', `/rooms/${room}/broadcast`);

process.exit();
