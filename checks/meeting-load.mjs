import { readFileSync, writeFileSync } from 'node:fs';
import { button, call, check, connect, open, picture, signIn } from './browser.mjs';

const PASSWORD = 'rain on a tin roof', { SECONDS_LONG, CHROMES } = process.env;
const NAMES = Array.from({ length: 10 }, (_, i) => `guest${i}`);
const sleep = ms => new Promise(r => setTimeout(r, ms));

/** A camera whose picture moves and changes enough for the full bit rate at 20 pictures per second, with a clock: 16 cells hold the milliseconds, lowest bit first, and those below the opposite. */
const camera = () => {
  window.pcs = [];
  window.RTCPeerConnection = class extends RTCPeerConnection { constructor(...args) { super(...args); window.pcs.push(this); } };
  navigator.mediaDevices.getUserMedia = async ({ video, audio }) => {
    const tracks = [];
    if (video) {
      const view = Object.assign(document.createElement('canvas'), { width: 720, height: 400 }), v = view.getContext('2d');
      const color = light => `hsl(${Math.random() * 360} 40% ${light}%)`;
      for (let x = 0; x < 720; x += 40) for (let y = 0; y < 400; y += 40) { v.fillStyle = color(40 + Math.random() * 20); v.fillRect(x, y, 40, 40); }
      const canvas = Object.assign(document.createElement('canvas'), { width: 640, height: 360 }), g = canvas.getContext('2d');
      let n = 0;
      setInterval(() => {
        n++;
        g.drawImage(view, -40 - 40 * Math.sin(n / 40), -20 - 20 * Math.cos(n / 40));
        g.fillStyle = color(50); g.fillRect(Math.random() * 600, 80 + Math.random() * 250, 24, 24);
        const now = Date.now();
        for (let i = 0; i < 16; i++) for (const row of [0, 1]) { g.fillStyle = Math.floor(now / 2 ** i) % 2 !== row ? '#fff' : '#000'; g.fillRect(i * 40, row * 40, 40, 40); }
      }, 50);
      tracks.push(...canvas.captureStream(20).getTracks());
    }
    if (audio) {
      const context = new AudioContext(), tone = context.createOscillator(), out = context.createMediaStreamDestination();
      tone.connect(out); tone.start();
      tracks.push(...out.stream.getTracks());
    }
    return new MediaStream(tracks);
  };
};

/** Watches the others from now on, and reads the clock of one of them. */
const watch = ([others, target]) => {
  clearInterval(window.looking); clearInterval(window.listening); clearInterval(window.reading);
  const begin = Date.now(), last = {}, energy = new Map();
  const seen = { breaks: [], delays: [], unread: 0, longest: {}, late: 0, notices: 0, now: {} };
  const alive = (what, now) => {
    const gap = now - (last[what] ?? begin);
    if (gap > 2000) seen.breaks.push({ what, at: now, ms: gap });
    const kind = what === 'sound' ? what : 'picture';
    seen.longest[kind] = Math.max(seen.longest[kind] ?? 0, gap);
    last[what] = now;
  };
  const video = name => [...document.querySelectorAll('[aria-label="会议中的人"] li')].find(li => li.textContent.startsWith(name))?.querySelector('video');
  const frames = {};
  let looked = begin, isTold = false;
  window.looking = setInterval(() => {
    const now = Date.now();
    seen.late = Math.max(seen.late, now - looked - 100); looked = now;
    for (const name of others) {
      const count = video(name)?.getVideoPlaybackQuality().totalVideoFrames;
      if (count && count !== frames[name]) { frames[name] = count; alive(name, now); }
    }
    const isAway = document.body.textContent.includes('正在重新连接');
    if (isAway && !isTold) seen.notices++;
    isTold = isAway;
    seen.now = { pictures: others.filter(name => now - (last[name] ?? begin) <= 2000), sound: now - (last.sound ?? begin) <= 2000 };
  }, 100);
  // The sound of all at once: everybody sends a tone, so each one has to bring energy
  window.listening = setInterval(async () => {
    const sum = { video: 0, audio: 0, lost: 0, packets: 0, frames: 0, freezes: 0, frozen: 0, dropped: 0, concealed: 0, samples: 0, widths: [] };
    let heard = 0;
    for (const pc of window.pcs) if (pc.connectionState === 'connected') for (const s of (await pc.getStats()).values()) {
      if (s.type !== 'inbound-rtp') continue;
      sum[s.kind] += s.bytesReceived; sum.lost += s.packetsLost; sum.packets += s.packetsReceived;
      if (s.kind === 'video') { sum.frames += s.framesReceived; sum.freezes += s.freezeCount; sum.frozen += s.totalFreezesDuration; sum.dropped += s.framesDropped; sum.widths.push(s.frameWidth); }
      else {
        sum.concealed += s.concealedSamples - s.silentConcealedSamples; sum.samples += s.totalSamplesReceived;
        if (s.totalAudioEnergy > (energy.get(s.id) ?? 0) + 1e-4) heard++;
        energy.set(s.id, s.totalAudioEnergy);
      }
    }
    window.sum = sum;
    if (heard >= others.length) alive('sound', Date.now());
  }, 500);
  const g = Object.assign(document.createElement('canvas'), { width: 64, height: 36 }).getContext('2d', { willReadFrequently: true });
  window.reading = setInterval(() => {
    const picture = video(target), now = Date.now();
    if (!picture) return;
    g.drawImage(picture, 0, 0, 64, 36);
    const { data } = g.getImageData(0, 0, 64, 8), light = (i, y) => data[(y * 64 + i * 4 + 2) * 4];
    let clock = 0;
    for (let i = 0; i < 16; i++) {
      const difference = light(i, 2) - light(i, 6);
      if (Math.abs(difference) < 60) { seen.unread++; return; }
      if (difference > 0) clock += 2 ** i;
    }
    seen.delays.push((((now - clock) % 65536) + 65536) % 65536);
  // Not in step with the camera
  }, 233);
  /** What happened since the last question. */
  window.collect = isLast => {
    if (isLast) for (const what of [...others, 'sound']) if (Date.now() - (last[what] ?? begin) > 2000) alive(what, Date.now());
    const { breaks, delays, unread, longest, late } = seen;
    Object.assign(seen, { breaks: [], delays: [], unread: 0, longest: {}, late: 0 });
    return { breaks, delays, unread, longest, late, notices: seen.notices, now: seen.now, sum: window.sum, connections: window.pcs.length };
  };
};

const CONTAINERS = ['livekit-1', 'api-1', 'chrome', ...Array.from({ length: CHROMES - 1 }, (_, i) => `chrome-${i + 2}`)];
const usage = () => Object.fromEntries(CONTAINERS.map(name => [name, readFileSync(`/out/meeting-load-${name}.txt`, 'utf8').split('\n').at(-2).split(' ').map(Number)]));
/** Cores, MB and Mbps between two readings. */
const compare = (before, now) => {
  const of = names => names.reduce((sum, name) => {
    const [a, b] = [before[name], now[name]], seconds = b[0] - a[0];
    return { cores: sum.cores + (b[1] - a[1]) / 1e6 / seconds, mb: sum.mb + b[2] / 2 ** 20, in: sum.in + (b[3] - a[3]) * 8e-6 / seconds, out: sum.out + (b[4] - a[4]) * 8e-6 / seconds };
  }, { cores: 0, mb: 0, in: 0, out: 0 });
  const [a, b] = [before['livekit-1'], now['livekit-1']];
  return { livekit: of(['livekit-1']), service: of(['api-1']), browsers: of(CONTAINERS.slice(2)), host: (b[5] - a[5]) / (b[6] - a[6]) * 100 };
};
const spread = values => { const v = values.toSorted((a, b) => a - b); return v.length ? `${v[v.length >> 1]}/${v[Math.ceil(v.length * 0.95) - 1]}/${v.at(-1)}` : 'none'; };
const total = (answers, field) => answers.reduce((sum, { sum: s }) => sum + s[field], 0);

/** Prints a line every 10 s and gives all delays and breaks. */
async function measure(title, pages, seconds) {
  const names = NAMES.slice(0, pages.length);
  await Promise.all(pages.map((page, i) => page.evaluate(watch, [names.filter((_, k) => k !== i), names[(i + 1) % names.length]])));
  await sleep(2500);
  const begin = Date.now(), first = usage(), start = await Promise.all(pages.map(page => page.evaluate(() => window.collect())));
  const delays = [], breaks = [], rows = [];
  let before = first, old = start, unread = 0;
  console.log(`== ${title}, ${seconds} s. Delays are middle/95 %/highest in ms`);
  for (let at = 10; at <= seconds; at += 10) {
    await sleep(begin + at * 1000 - Date.now());
    const answers = await Promise.all(pages.map(page => page.evaluate(isLast => window.collect(isLast), at + 10 > seconds)));
    const now = usage(), used = compare(before, now), since = field => total(answers, field) - total(old, field);
    const seenByAll = names.filter((name, i) => answers.every(({ now }, k) => k === i || now.pictures.includes(name))).length;
    const found = answers.flatMap(({ breaks }, i) => breaks.map(b => ({ ...b, by: names[i], at: ((b.at - begin) / 1000).toFixed(1) })));
    const late = Math.max(...answers.map(({ late }) => late)), longest = kind => Math.max(...answers.map(a => a.longest[kind] ?? 0));
    const row = {
      at, seenByAll, hearAll: answers.filter(({ now }) => now.sound).length, delay: spread(answers.flatMap(({ delays }) => delays)),
      longestPicture: longest('picture'), longestSound: longest('sound'), late, notices: answers.reduce((n, a) => n + a.notices, 0),
      connections: answers.reduce((n, a) => n + a.connections, 0) - start.reduce((n, a) => n + a.connections, 0) + sockets - firstSockets,
      frames: +(since('frames') / 10 / pages.length / (pages.length - 1)).toFixed(1), freezes: since('freezes'), frozen: +since('frozen').toFixed(1), dropped: since('dropped'), lost: since('lost'),
      concealed: `${(since('concealed') / since('samples') * 100).toFixed(2)} %`, widths: [...new Set(answers.flatMap(({ sum }) => sum.widths))].join(), ...used,
    };
    rows.push(row);
    const { livekit, service, browsers, host } = used;
    console.log(`${at} s: ${seenByAll} seen by all, ${row.hearAll} hear all, delay ${row.delay}, longest gap ${row.longestPicture} picture ${row.longestSound} sound, page late ${late}, reconnected ${row.connections} told ${row.notices},`
      + ` ${row.frames} pictures/s of ${row.widths} px, frozen ${row.freezes} times ${row.frozen} s, dropped ${row.dropped}, lost ${row.lost} packets, concealed ${row.concealed};`
      + ` LiveKit ${livekit.cores.toFixed(2)} cores ${livekit.mb.toFixed(0)} MB in ${livekit.in.toFixed(1)} out ${livekit.out.toFixed(1)} Mbps, service ${service.cores.toFixed(2)} cores ${service.mb.toFixed(0)} MB,`
      + ` browsers ${browsers.cores.toFixed(1)} cores ${browsers.mb.toFixed(0)} MB, host ${host.toFixed(0)} % busy`);
    for (const b of found) console.log(`  break: ${b.by} without ${b.what} for ${b.ms} ms until ${b.at} s`);
    delays.push(...answers.flatMap(({ delays }) => delays)); breaks.push(...found);
    unread += answers.reduce((n, a) => n + a.unread, 0);
    before = now; old = answers;
  }
  const kbps = kind => (since(kind) * 8e-3 / seconds / pages.length / (pages.length - 1)).toFixed(0);
  const { livekit, service, browsers, host } = compare(first, before), since = field => total(old, field) - total(start, field);
  console.log(`all: delay ${spread(delays)} from ${delays.length} readings, ${unread} unreadable, ${delays.filter(ms => ms >= 300).length} of 300 ms or more; ${breaks.length} breaks; frozen ${since('freezes')} times ${since('frozen').toFixed(1)} s, lost ${since('lost')} of ${since('packets') + since('lost')} packets;`
    + ` LiveKit ${livekit.cores.toFixed(2)} cores, in ${livekit.in.toFixed(1)} out ${livekit.out.toFixed(1)} Mbps, each picture ${kbps('video')} and sound ${kbps('audio')} kbps; service ${service.cores.toFixed(2)} cores; browsers ${browsers.cores.toFixed(1)} cores; host ${host.toFixed(0)} % busy`);
  writeFileSync(`/out/meeting-load-${pages.length}.json`, JSON.stringify({ rows, delays, breaks }));
  return { delays, breaks };
}

const admin = await open('admin'), pages = [];
await signIn(admin, '/meetings');
let sockets = 0, firstSockets = 0;
for (const [i, username] of NAMES.entries()) {
  await call(admin, 'POST', '/users', { username, password: PASSWORD, role: 'viewer' });
  const n = i >> 1, page = await open(username, true, {}, n ? await connect(9222 + n) : undefined);
  await page.addInitScript(camera);
  // Every connection to LiveKit begins with one
  page.on('websocket', () => sockets++);
  pages.push(page);
}
const { id } = await call(admin, 'POST', '/meetings', { name: 'load', password: null });
await admin.close();
const join = async (page, i) => {
  await signIn(page, `/meetings/${id}`, NAMES[i], PASSWORD);
  await page.getByLabel('我的画面').waitFor();
  await button(page, '加入会议').click();
  await button(page, '离开').waitFor();
};
const together = count => Promise.all(pages.slice(0, count).map(page => page.waitForFunction(count => {
  const videos = [...document.querySelectorAll('[aria-label="会议中的人"] li')].map(li => li.querySelector('video'));
  return videos.length === count && videos.every(video => video?.getVideoPlaybackQuality().totalVideoFrames > 20);
}, count, { timeout: 40_000 })));

await check('2 people meet', Promise.all(pages.slice(0, 2).map(join)).then(() => together(2)));
firstSockets = sockets;
await measure('2 people', pages.slice(0, 2), 30);
await check('10 people meet', Promise.all(pages.slice(2).map((page, i) => join(page, i + 2))).then(() => together(10)));
firstSockets = sockets;
const { delays, breaks } = await measure('10 people', pages, +SECONDS_LONG);
await picture(pages[0], 'meeting-load');
const verdict = (name, isGood) => { console.log(isGood ? 'PASS' : 'FAIL', name); if (!isGood) process.exitCode = 1; };
verdict('nobody missed somebody for more than 2 s', breaks.length === 0);
verdict('95 % of the delays are below 300 ms', delays.length > 0 && delays.filter(ms => ms < 300).length >= delays.length * 0.95);
process.exit();
