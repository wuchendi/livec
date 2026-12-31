import { writeFileSync } from 'node:fs';
import { button, call, check, confirm, createRoom, link, open, picture, plays, row, say, shows, signIn, SITE } from './browser.mjs';

const RUN = `check ${Date.now()}`, ORIGINAL = `${RUN} with a name that is too long for the header of a phone`, NAME = `${RUN} renamed`;
const streamer = await open('streamer'), viewer = await open('viewer'), guest = await open('guest', true);

// Statistics tell what arrives over WHEP, also in a tab behind another one
for (const page of [viewer, guest]) await page.addInitScript(() => {
  window.peers = [];
  window.RTCPeerConnection = class extends RTCPeerConnection { constructor(...args) { super(...args); window.peers.push(this); } };
  const videoBuffers = [], { addSourceBuffer } = MediaSource.prototype, { appendBuffer } = SourceBuffer.prototype;
  let frozen = [];
  MediaSource.prototype.addSourceBuffer = function (type) {
    const buffer = addSourceBuffer.call(this, type);
    if (type.startsWith('video')) videoBuffers.push(buffer);
    return buffer;
  };
  SourceBuffer.prototype.appendBuffer = function (data) { appendBuffer.call(this, frozen.includes(this) ? new Uint8Array() : data); };
  /** The current connection gets no more pictures, while its sound goes on. */
  window.freeze = () => { frozen = [...videoBuffers]; };
  /** The longest time without a new picture during so many seconds, in ms. Fails when none comes at the end. */
  window.longestStop = async seconds => {
    const start = performance.now();
    let pictures = 0, at = start, longest = 0;
    while (performance.now() - start < seconds * 1000) {
      const total = document.querySelector('video')?.getVideoPlaybackQuality().totalVideoFrames ?? 0, now = performance.now();
      longest = Math.max(longest, now - at);
      if (total && total !== pictures) { pictures = total; at = now; }
      await new Promise(r => setTimeout(r, 50));
    }
    if (performance.now() - at > 1000) throw new Error(`no new picture for ${(performance.now() - at).toFixed(0)} ms`);
    return Math.round(longest);
  };
  window.received = async kind => [...(await window.peers.at(-1).getStats()).values()].find(s => s.type === 'inbound-rtp' && s.kind === kind);
});
// The camera shows the wall clock: 16 cells in the top row hold the milliseconds modulo 65536, lowest bit first
await streamer.addInitScript(() => {
  window.RTCPeerConnection = class extends RTCPeerConnection { constructor(...args) { super(...args); window.publisher = this; } };
  const camera = navigator.mediaDevices.getUserMedia.bind(navigator.mediaDevices);
  /** Changes to Chrome's test camera and back, each time after a moment without pictures, as when a device opens. */
  window.changeTracks = async () => {
    const sender = window.publisher.getSenders().find(s => s.track?.kind === 'video'), clock = sender.track;
    const [other] = (await camera({ video: { width: 1280, height: 720 } })).getVideoTracks();
    for (const next of [other, clock]) {
      await sender.replaceTrack(null);
      await new Promise(r => setTimeout(r, 1500));
      await sender.replaceTrack(next);
      await new Promise(r => setTimeout(r, 4000));
    }
    other.stop();
  };
  navigator.mediaDevices.getUserMedia = async () => {
    const canvas = Object.assign(document.createElement('canvas'), { width: 1280, height: 720 }), g = canvas.getContext('2d');
    setInterval(() => {
      const now = Date.now();
      g.fillStyle = '#246'; g.fillRect(0, 0, 1280, 720);
      for (let i = 0; i < 16; i++) { g.fillStyle = Math.floor(now / 2 ** i) % 2 ? '#fff' : '#000'; g.fillRect(i * 80, 0, 80, 60); }
    }, 33);
    const audio = new AudioContext(), tone = audio.createOscillator(), out = audio.createMediaStreamDestination();
    tone.connect(out); tone.start();
    return new MediaStream([...canvas.captureStream(30).getTracks(), ...out.stream.getTracks()]);
  };
});
// Median of 15 readings, because compression can blur a cell. The picture may seem slightly ahead, and the clock starts again every 65 s
const delay = async page => {
  await page.bringToFront();
  return page.evaluate(async () => {
    const video = document.querySelector('video'), readings = [];
    const g = Object.assign(document.createElement('canvas'), { width: 128, height: 96 }).getContext('2d', { willReadFrequently: true });
    for (let n = 0; n < 15; n++) {
      const now = Date.now();
      g.drawImage(video, 0, 0, 128, 96);
      let clock = 0;
      for (let i = 0; i < 16; i++) if (g.getImageData(i * 8 + 4, 4, 1, 1).data[0] > 127) clock += 2 ** i;
      const passed = (now - clock) % 65536;
      readings.push(passed > 60000 ? passed - 65536 : passed);
      await new Promise(r => setTimeout(r, 200));
    }
    return readings.sort((a, b) => a - b)[7];
  });
};
const delayBelow = (page, format, limit, seconds = 4) => check(`delay over ${format} is below ${limit} ms`, page.waitForTimeout(seconds * 1000).then(() => delay(page)).then(ms => {
  console.log(`delay ${format} ${ms} ms`);
  if (ms >= limit) throw new Error('too slow');
}));

const PATHS = { WHEP: /\/rtc\/v1\/whep\//, FLV: /\.flv\?/, HLS: /\/live\/[^?]*\/index\.m3u8$/ };
const latest = new Map();
for (const page of [viewer, guest]) page.on('request', r => { for (const [format, path] of Object.entries(PATHS)) if (path.test(r.url())) latest.set(page, format); });
/** The picture moves, and comes over this format. */
const playsOver = async (page, format, seconds = 15) => {
  await page.waitForFunction(isStream => { const v = document.querySelector('video'); return v?.videoWidth > 0 && v.currentTime > 1 && !!v.srcObject === isStream; }, format === 'WHEP', { timeout: seconds * 1000 });
  if (latest.get(page) !== format) throw new Error(`it plays over ${latest.get(page)}`);
};

const menu = page => page.getByRole('button', { name: /^清晰度：/ });
const saysQuality = (page, text, seconds = 15) => page.getByRole('button', { name: `清晰度：${text}`, exact: true }).waitFor({ timeout: seconds * 1000 });
const showsLines = (page, lines, seconds = 20) => page.waitForFunction(lines => document.querySelector('video')?.videoHeight === lines, lines, { timeout: seconds * 1000 });
const choose = async (page, name) => { await menu(page).click(); await page.getByRole('menuitemradio', { name, exact: true }).click(); };

/** Both widths, high enough for the whole page. The page stays wide. */
const pictures = async (page, name, height = 1200) => {
  for (const width of [360, 1280]) {
    await page.setViewportSize({ width, height });
    await picture(page, `${name}-${width}`);
    if (await page.evaluate(() => document.documentElement.scrollWidth > innerWidth)) throw new Error(`${name} is wider than ${width} px`);
    // What is hidden for the eye can make the page scroll twice
    if (await page.locator('[data-slot=page-header]').evaluate(e => { let n = 0; while ((e = e.parentElement)) n += e.scrollHeight > e.clientHeight + 1 && /auto|scroll/.test(getComputedStyle(e).overflowY); return n > 1; })) throw new Error(`${name} scrolls twice`);
  }
};
/** On a phone, the header has one line with all of its parts inside, and cuts off the name. */
const headerFits = async page => {
  await page.setViewportSize({ width: 360, height: 1200 });
  const wrong = await page.locator('[data-slot=page-header]').evaluate(header => {
    const box = header.getBoundingClientRect(), name = header.querySelector('h1 span'), online = header.querySelector('[title^=房间里的人数]');
    return Object.entries({
      'is higher': box.height > 48.5,
      'breaks the count': online.getBoundingClientRect().height > 24,
      'is too wide': header.scrollWidth > header.clientWidth || [...header.querySelectorAll('*')].some(e => e.getBoundingClientRect().right > box.right + 0.5),
      'has parts over each other': header.querySelector('h1').getBoundingClientRect().right > header.querySelector('h1').nextElementSibling.getBoundingClientRect().left + 0.5,
      'has no room for the name': name.clientWidth < 40,
      'does not cut off the name': name.scrollWidth <= name.clientWidth,
    }).filter(([, is]) => is).map(([text]) => text);
  });
  if (wrong.length) throw new Error(`the header ${wrong}`);
};

await signIn(streamer, '/studio');
const room = await createRoom(streamer, ORIGINAL);
await check('room created', button(streamer, '开始直播').waitFor());

await viewer.goto(`${SITE}/rooms/${room}`);
await check('viewer sees no broadcast', shows(viewer, '还没有开播'));
await button(streamer, '预告直播').click();
// Near enough for the first picture to end it
const announced = await streamer.evaluate(() => {
  const at = new Date(Date.now() + 40 * 60000);
  return new Date(at - at.getTimezoneOffset() * 60000).toISOString().slice(0, 16);
});
await streamer.getByLabel('开播时间').fill(announced);
await streamer.getByLabel('内容（选填）').fill('新年特别节目，'.repeat(14));
await button(streamer, '保存').click();
await check('a broadcast is announced', button(streamer, '取消预告').waitFor());
const timer = viewer.getByRole('timer');
// The announced time is cut to full minutes
await check('the room page counts down', timer.waitFor().then(async () => {
  const first = await timer.textContent();
  if (!/^00:(38|39|40):\d\d$/.test(first)) throw new Error(`it shows ${first}`);
  await viewer.waitForFunction(first => document.querySelector('[role=timer]').textContent !== first, first, { timeout: 2000 });
}));
await check('both headers stay on one line', Promise.all([headerFits(streamer), headerFits(viewer)]));
await check('the pages of an announced broadcast fit', pictures(viewer, 'web-countdown').then(() => pictures(streamer, 'web-announced')));
await link(streamer, '主播台').click();
await check('the table of rooms has the time', row(streamer, ORIGINAL).getByText(announced.slice(11)).waitFor());
await row(streamer, ORIGINAL).getByRole('button', { name: /编辑/ }).click();
// As large as from a phone
const photo = await streamer.evaluate(() => {
  const canvas = Object.assign(document.createElement('canvas'), { width: 4000, height: 3000 }), g = canvas.getContext('2d');
  const colors = g.createLinearGradient(0, 0, 4000, 3000);
  colors.addColorStop(0, '#e63'); colors.addColorStop(1, '#36c');
  g.fillStyle = colors; g.fillRect(0, 0, 4000, 3000);
  g.fillStyle = '#fff'; g.font = '600px sans-serif'; g.fillText('COVER', 900, 1700);
  return canvas.toDataURL('image/png').split(',')[1];
});
await streamer.getByLabel('封面图片').setInputFiles({ name: 'photo.png', mimeType: 'image/png', buffer: Buffer.from(photo, 'base64') });
/** The picture has arrived, in the size that the browser made of it. */
const showsCover = image => image.waitFor().then(() => image.evaluate(async image => { await image.decode(); return `${image.naturalWidth}x${image.naturalHeight}`; })).then(size => {
  if (size !== '960x720') throw new Error(`it has ${size}`);
});
await check('a large photo becomes the cover', showsCover(streamer.getByRole('img', { name: '现在的封面' })));
await pictures(streamer, 'web-cover', 640);
await streamer.setViewportSize({ width: 360, height: 640 });
await check('a small phone reaches the end of the form', button(streamer, '保存').scrollIntoViewIfNeeded().then(() => button(streamer, '保存').evaluate(e => { const { top, bottom } = e.getBoundingClientRect(); if (top < 0 || bottom > innerHeight) throw new Error(`the button is at ${top}`); })));
await streamer.setViewportSize({ width: 1280, height: 1200 });
await viewer.goto(SITE);
const card = viewer.getByRole('list', { name: '房间', exact: true }).getByRole('listitem').filter({ hasText: ORIGINAL });
await check('the start page shows the cover and the time', Promise.all([showsCover(card.locator('img[src]')), card.getByText(announced.slice(11)).waitFor()]));
await check('the start page fits', pictures(viewer, 'web-rooms'));
await card.getByRole('link').focus();
await viewer.keyboard.press('Enter');
await check('a card opens with the keyboard', timer.waitFor());
await streamer.goto(`${SITE}/studio/${room}`);
await say(viewer, '几点开始');
await check('people chat before the broadcast', shows(streamer, '几点开始'));
await button(streamer, '开始直播').click();
await check('viewer sees preparation', shows(viewer, '主播正在准备'));
await button(streamer, '摄像头').click();
await check('streamer is live', shows(streamer, '观众正在看你的直播', 20));
await check('viewer plays over WHEP', playsOver(viewer, 'WHEP'));
// Like a network without UDP: the server answers, but its media goes nowhere
await guest.route(PATHS.WHEP, async route => {
  const response = await route.fetch();
  await route.fulfill({ response, body: (await response.text()).replace(/ \d+ typ host/g, ' 9 typ host') });
});
await guest.goto(`${SITE}/rooms/${room}`);
await check('a guest without UDP watches over FLV, without signing in', playsOver(guest, 'FLV'));
await check('a guest reads the chat and counts', Promise.all([shows(guest, '几点开始'), shows(streamer, '1 人在线')]));
await check('a guest sees nothing else', Promise.all([guest.getByRole('navigation'), guest.getByLabel('消息', { exact: true })].map(async l => { if (await l.count()) throw new Error(`${l}`); })));
await picture(guest, 'web-guest');
await check('the chat goes on and marks the start', Promise.all([shows(viewer, '几点开始'), shows(viewer, /^直播开始 /)]));

await delayBelow(viewer, 'WHEP', 500);
await viewer.route(PATHS.WHEP, route => route.abort());
await viewer.reload();
await check('viewer falls back to FLV', playsOver(viewer, 'FLV'));
// A late viewer catches up in the first 6 s
await delayBelow(viewer, 'FLV', 1000, 6);
// After the delays, which a changed track could influence
const stops = (name, seconds, limit, stop) => check(name, Promise.all([guest.evaluate(s => window.longestStop(s), seconds), stop()]).then(([ms]) => {
  console.log(`longest time without a new picture ${ms} ms`);
  if (ms >= limit) throw new Error('too long');
}));
await stops('the picture over FLV goes on when the streamer changes the track', 11, 3500, () => streamer.evaluate(() => window.changeTracks()));
await stops('a picture over FLV that stands still moves again', 11, 10000, () => guest.evaluate(() => window.freeze()));
await playsOver(guest, 'FLV');
await delayBelow(guest, 'FLV', 1000, 6);
await guest.unroute(PATHS.WHEP);
await viewer.route(PATHS.FLV, route => route.abort());
await viewer.reload();
await check('viewer falls back to HLS', playsOver(viewer, 'HLS', 30));
await delayBelow(viewer, 'HLS', 12000);
await check('the guest returns to WHEP without action', playsOver(guest, 'WHEP', 75));
await delayBelow(guest, 'WHEP', 500);

const setPassword = password => call(streamer, 'PATCH', `/rooms/${room}`, { access: 'password', password });
const enter = async password => { await guest.getByLabel('房间密码', { exact: true }).fill(password); await button(guest, '进入').click(); };
await setPassword('first pass');
await check('a password keeps the guest out', shows(guest, '这个房间需要密码', 10).then(() => enter('first pass')));
await check('the password brings the picture', playsOver(guest, 'WHEP'));
// The page learns nothing from the service meanwhile, so only the server can end the media
const held = [], detail = `**/api/rooms/${room}`;
await guest.route(detail, route => { held.push(route); });
await setPassword('second pass');
await check('a new password ends the media at the server', guest.evaluate(async () => {
  const start = performance.now();
  let bytes = 0, at = start;
  while (performance.now() - at < 2000) {
    const now = (await window.received('video'))?.bytesReceived ?? bytes;
    if (now !== bytes) { bytes = now; at = performance.now(); }
    if (at - start > 10000) throw new Error('it still sends');
    await new Promise(r => setTimeout(r, 100));
  }
  return at - start;
}).then(ms => console.log(`media ended after ${ms.toFixed(0)} ms`)));
await guest.unroute(detail);
for (const route of held) await route.continue().catch(() => {});
await check('the page asks for the new password', shows(guest, '这个房间需要密码', 10).then(() => enter('second pass')));
await check('the new password brings the picture back over WHEP', playsOver(guest, 'WHEP'));
await call(streamer, 'PATCH', `/rooms/${room}`, { access: 'open' });

await viewer.unrouteAll();
await viewer.reload();
await check('viewer plays over WHEP again', playsOver(viewer, 'WHEP'));
await button(viewer, '打开声音').waitFor();
await picture(viewer, 'web-sound');
await check('sound is off until the viewer turns it on', button(viewer, '打开声音').click().then(() => viewer.waitForFunction(() => !document.querySelector('video').muted)));

const { qualities } = await call(viewer, 'GET', `/rooms/${room}`), isPrivate = SITE === 'https://site.internal';
// A running site may be at its limit, and nothing there may crash
const hasLower = isPrivate || qualities.length > 0;
if (hasLower) {
  await menu(viewer).focus();
  await viewer.keyboard.press('Enter');
  await check('the menu offers what the source allows', viewer.getByRole('menuitemradio', { name: '480p' }).waitFor().then(() => viewer.getByRole('menuitemradio').allTextContents()).then(names => {
    if (`${names}` !== '自动,原画,480p') throw new Error(`it offers ${names}`);
  }));
  await picture(viewer, 'web-menu');
  // From 自动 to 480p
  for (const key of ['ArrowDown', 'ArrowDown', 'Enter']) await viewer.keyboard.press(key);
  await check('480p plays over WHEP', Promise.all([showsLines(viewer, 480), saysQuality(viewer, '480p')]).then(() => playsOver(viewer, 'WHEP')));
  await check('480p has picture and sound', viewer.evaluate(async () => {
    const [video, audio] = [await window.received('video'), await window.received('audio')];
    await new Promise(r => setTimeout(r, 2000));
    const frames = (await window.received('video')).framesDecoded - video.framesDecoded, energy = (await window.received('audio')).totalAudioEnergy - audio.totalAudioEnergy;
    if (frames < 30 || !(energy > 0)) throw new Error(`${frames} pictures, sound energy ${energy}`);
    return `480p in 2 s: ${frames} pictures, sound energy ${energy.toFixed(3)}`;
  }).then(console.log));
  await delayBelow(viewer, 'WHEP in 480p', 2000);
}
if (isPrivate) {
  // The longest time without a new picture for a viewer of the original
  await guest.evaluate(() => {
    let frames = 0, at = performance.now();
    window.watched = { peers: window.peers.length, gap: 0 };
    setInterval(async () => {
      const { framesDecoded } = await window.received('video'), now = performance.now();
      window.watched.gap = Math.max(window.watched.gap, now - at);
      if (framesDecoded !== frames) { frames = framesDecoded; at = now; }
    }, 100);
  });
  writeFileSync('/out/web-crash', '');
  await check('without its FFmpeg the viewer returns to the original', Promise.all([shows(viewer, '这个清晰度中断了，已切回原画', 20), saysQuality(viewer, '原画'), showsLines(viewer, 720)]));
  await check('another viewer of the original sees no break', guest.evaluate(() => ({ ...window.watched, now: window.peers.length })).then(({ peers, gap, now }) => {
    console.log(`longest gap of the original ${gap.toFixed(0)} ms`);
    if (gap > 1000 || now !== peers) throw new Error(`${now - peers} new connections`);
  }));
  await choose(viewer, '480p');
  await check('480p can be chosen again', showsLines(viewer, 480));
}
await picture(streamer, 'web-studio');
await picture(viewer, 'web-watch');

const report = viewer.waitForRequest(/\/playback$/);
await button(streamer, '停止推流').click();
await check('viewer sees the interruption', shows(viewer, '主播暂时离开，恢复后'));
await check('the player reports the quality', report.then(r => console.log(r.postData())));
await button(streamer, '摄像头').click();
await check('viewer resumes without action', playsOver(viewer, 'WHEP'));
await check('the sound stays on', viewer.waitForFunction(() => !document.querySelector('video').muted));
if (isPrivate) {
  await check('the chosen quality stays', Promise.all([showsLines(viewer, 480), saysQuality(viewer, '480p')]));
  await guest.route(PATHS.WHEP, route => route.abort());
  await guest.reload();
  await guest.bringToFront();
  await check('the guest plays the original over FLV', playsOver(guest, 'FLV').then(() => saysQuality(guest, '自动（原画）')));
  const network = await guest.context().newCDPSession(guest);
  let bytes = 0;
  network.on('Network.dataReceived', data => { bytes += data.dataLength; });
  await network.send('Network.enable');
  // Longer than the start of a connection, which may stall
  await guest.waitForTimeout(6000);
  const downloadThroughput = bytes / 6 * 0.6;
  console.log(`the original takes ${(bytes / 6 / 125).toFixed(0)} kbit/s; the network gets 60 % of it`);
  // Chrome slows down only new connections, so the player changes to 480p before and returns to the original afterwards
  await choose(guest, '480p');
  await showsLines(guest, 480);
  await network.send('Network.emulateNetworkConditions', { offline: false, latency: 0, uploadThroughput: -1, downloadThroughput });
  await choose(guest, '自动');
  await check('the guest returns to the original', saysQuality(guest, '自动（原画）'));
  await check('a slow network brings the guest to 480p', saysQuality(guest, '自动（480p）', 50));
  await network.send('Network.emulateNetworkConditions', { offline: false, latency: 0, uploadThroughput: -1, downloadThroughput: -1 });
  await check('480p plays over FLV', showsLines(guest, 480).then(() => playsOver(guest, 'FLV')));
  await guest.setViewportSize({ width: 390, height: 844 });
  await menu(guest).click();
  await picture(guest, 'web-menu-phone');
}

await button(streamer, '结束直播').click();
await confirm(streamer, '结束直播');
const figures = streamer.getByRole('table', { name: '以往的直播' });
await check('viewer sees the end', Promise.all([shows(viewer, '直播已结束'), shows(viewer, /^直播结束 /)]));
// Everything about the room itself is done while the replay is prepared
const replay = check('the replay is offered', viewer.getByRole('link', { name: /\d:\d\d/ }).click({ timeout: 40000 }));
await check('the studio has figures of the broadcast', figures.getByRole('cell', { name: '1 人' }).waitFor().then(() => figures.getByRole('button').click()).then(() => streamer.getByRole('img', { name: /每分钟的在线人数，最高 1 人/ }).waitFor()));
await streamer.getByText('每分钟的数字').click();
await check('the page of the figures fits', pictures(streamer, 'web-figures', 1600));
await streamer.emulateMedia({ colorScheme: 'dark' });
await figures.scrollIntoViewIfNeeded();
await picture(streamer, 'web-figures-dark');
await streamer.emulateMedia({ colorScheme: null });
await link(streamer, '主播台').click();
await row(streamer, ORIGINAL).getByRole('button', { name: /编辑/ }).click();
await streamer.getByLabel('房间名称').fill(NAME);
await streamer.getByRole('combobox', { name: '直播模式' }).click();
const { cohost } = await call(streamer, 'GET', '/me'), mode = cohost ? '连麦直播' : '单人直播';
await streamer.getByRole('option', { name: mode }).waitFor();
if (!cohost) await check('co-hosting cannot be chosen', streamer.getByRole('option', { name: '连麦直播' }).count().then(n => { if (n) throw new Error('it is offered'); }));
await streamer.getByRole('option', { name: mode }).click();
await button(streamer, '保存').click();
await check(cohost ? 'room renamed and switched to co-hosting' : 'room renamed', row(streamer, NAME).getByText(mode).waitFor());
await replay;
await check('viewer watches the replay', plays(viewer));
await check('replay continues in the part after the interruption', viewer.evaluate(async () => {
  const video = document.querySelector('video');
  video.currentTime = video.duration - 3;
  await new Promise((resolve, reject) => { video.onended = resolve; setTimeout(() => reject(new Error(`stuck at ${video.currentTime} of ${video.duration}`)), 15000); });
}));
await picture(viewer, 'web-replay');

const CLIP = `clip ${RUN}`, seek = seconds => viewer.evaluate(seconds => { const v = document.querySelector('video'); v.pause(); v.currentTime = seconds; }, seconds);
await seek(2);
await button(viewer, '用当前位置作为开始').click();
await seek(8);
await button(viewer, '用当前位置作为结束').click();
await viewer.getByLabel('片段名称').fill(CLIP);
await button(viewer, '剪辑').click();
const clip = viewer.getByRole('link', { name: CLIP });
await check('a clip is cut from the replay', clip.waitFor({ timeout: 30000 }));
// The longest texts of the page
const replayFile = '**/recordings/*/file', clipFile = '**/clips/*/file';
await viewer.route(replayFile, route => route.fulfill({ json: { state: 'preparing' } }));
await viewer.route(clipFile, route => route.fulfill({ json: { state: 'failed', code: 'disk_full' } }));
await viewer.reload();
await check('files are prepared or have failed', Promise.all([shows(viewer, '正在准备 MP4'), shows(viewer, '服务器的磁盘空间不够')]));
await check('the page of a replay fits', pictures(viewer, 'web-clips'));
await viewer.unroute(replayFile);
await viewer.unroute(clipFile);
await viewer.reload();
await clip.click();
await viewer.waitForURL(/\/clips\/[0-9a-f-]{36}$/);
const clipId = viewer.url().split('/').pop();
await check('the clip plays at its own address', plays(viewer));
await button(viewer, `重命名 ${CLIP}`).click();
await viewer.getByLabel('片段名称').fill(`${CLIP} new`);
await button(viewer, '保存').click();
await check('clip renamed', viewer.getByRole('heading', { name: `${CLIP} new` }).waitFor());
const downloads = await viewer.context().browser().newBrowserCDPSession();
await downloads.send('Browser.setDownloadBehavior', { behavior: 'allow', downloadPath: '/tmp', eventsEnabled: true });
const named = new Promise(resolve => downloads.on('Browser.downloadWillBegin', resolve));
const loaded = new Promise((resolve, reject) => {
  downloads.on('Browser.downloadProgress', d => { if (d.state === 'completed') resolve(d.receivedBytes); if (d.state === 'canceled') reject(new Error('canceled')); });
  setTimeout(() => reject(new Error('no complete download')), 30000);
});
await button(viewer, `下载 ${CLIP} new`).click();
await check('the MP4 file is downloaded with its name and size', loaded.then(async size => {
  const { suggestedFilename } = await named, { bytes } = await call(viewer, 'GET', `/rooms/${room}/clips/${clipId}/file`);
  console.log(`${suggestedFilename}: ${size} bytes`);
  if (size !== bytes || !/^clip check \d+ new \d{4}-\d\d-\d\d \d\d-\d\d\.mp4$/.test(suggestedFilename)) throw new Error(`the service tells ${bytes} bytes`);
}));
await check('the page of a clip fits', pictures(viewer, 'web-clip'));
await button(viewer, `删除 ${CLIP} new`).click();
await confirm(viewer, '删除');
await check('a deleted clip is gone', shows(viewer, '片段不存在或已删除'));

await row(streamer, NAME).getByRole('button', { name: /删除/ }).click();
await confirm(streamer, '删除');
await check('room deleted', streamer.getByText(NAME).first().waitFor({ state: 'detached' }));
await link(streamer, '操作记录').click();
await check('actions are recorded', row(streamer, NAME).filter({ hasText: '删除房间' }).waitFor());
await picture(streamer, 'web-audit');
await row(streamer, NAME).filter({ hasText: '删除房间' }).click();
await check('an entry shows where it came from', streamer.getByRole('dialog').getByText(/^Chrome \d+ · /).waitFor());
await picture(streamer, 'web-audit-entry');
await streamer.keyboard.press('Escape');
await viewer.goto(`${SITE}/rooms/${room}`);
await check('deleted room is gone for viewers', shows(viewer, '房间不存在或已删除'));
await button(streamer, '我的账号').click();
await streamer.getByRole('menuitem', { name: '退出登录' }).click();
await check('signed out', streamer.getByLabel('用户名').waitFor());
await check('other tabs notice it', viewer.getByRole('navigation').first().waitFor({ state: 'detached', timeout: 70000 }));
process.exit();
