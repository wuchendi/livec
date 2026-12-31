import { createHmac } from 'node:crypto';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { button, call, check, confirm, connect, createRoom, delay, gone, open, picture, say, showClock, shows, signIn, SITE } from './browser.mjs';

const PASSWORD = 'rain on a tin roof', NAME = '周会';
const sleep = ms => new Promise(r => setTimeout(r, ms));
/** Asks again until the answer is good, and tells the last one otherwise. */
const until = async (read, isGood, seconds = 15) => {
  const end = Date.now() + seconds * 1000;
  for (;;) {
    const answer = await read();
    if (isGood(answer)) return answer;
    if (Date.now() > end) throw new Error(`still ${JSON.stringify(answer)}`);
    await sleep(200);
  }
};
const fail = text => { throw new Error(text); };
/** Lets the script around this one cause a failure. */
const cause = async failure => {
  writeFileSync('/out/meeting-failure', failure);
  while (existsSync('/out/meeting-failure')) await sleep(50);
};

// What LiveKit itself knows
const part = data => Buffer.from(JSON.stringify(data)).toString('base64url');
async function livekit(method, body = {}) {
  const content = `${part({ alg: 'HS256' })}.${part({ iss: 'livec', exp: Math.floor(Date.now() / 1000) + 60, video: { roomList: true, roomAdmin: true, room: body.room } })}`;
  const token = `${content}.${createHmac('sha256', process.env.LIVEKIT_API_SECRET).update(content).digest('base64url')}`;
  const answer = await fetch(`http://livekit:7880/twirp/livekit.RoomService/${method}`, { method: 'POST', headers: { Authorization: `Bearer ${token}`, 'Content-Type': 'application/json' }, body: JSON.stringify(body) });
  return answer.ok ? answer.json() : fail(`${method}: ${answer.status}`);
}
const openMeetings = async () => ((await livekit('ListRooms')).rooms ?? []).map(({ name }) => name).filter(name => name.startsWith('meeting-'));
const connected = async room => ((await livekit('ListParticipants', { room })).participants ?? []).map(({ identity }) => identity);

/** Somebody without a browser. */
async function visitor(username) {
  const cookies = new Map();
  const ask = async (method, path, body) => {
    const answer = await fetch(`http://api:8080/api${path}`, {
      method, body: body && JSON.stringify(body),
      headers: { Origin: 'http://api:8080', 'Content-Type': 'application/json', Cookie: [...cookies].map(c => c.join('=')).join('; ') },
    });
    for (const cookie of answer.headers.getSetCookie()) { const [, name, value] = cookie.match(/^([^=]+)=([^;]*)/); cookies.set(name, value); }
    const text = await answer.text();
    return { ok: answer.ok, status: answer.status, text, data: answer.ok && text ? JSON.parse(text) : undefined };
  };
  const answer = await ask('POST', '/session', { username, password: PASSWORD });
  return answer.ok ? ask : fail(`sign-in of ${username}: ${answer.status}`);
}

// The connections for their statistics, and a moving screen with sound
const prepare = isPhone => {
  window.pcs = [];
  window.RTCPeerConnection = class extends RTCPeerConnection {
    constructor(...args) { super(...args); window.pcs.push(this); }
    close() { if (this.connectionState === 'connected') window.closedAt = Date.now(); super.close(); }
  };
  if (isPhone) { delete MediaDevices.prototype.getDisplayMedia; return; }
  navigator.mediaDevices.getDisplayMedia = async () => {
    const canvas = Object.assign(document.createElement('canvas'), { width: 1920, height: 1080 }), g = canvas.getContext('2d');
    let n = 0;
    setInterval(() => { g.fillStyle = '#fff'; g.fillRect(0, 0, 1920, 1080); g.fillStyle = '#000'; g.font = '80px sans-serif'; g.fillText(`screen ${n++}`, 40, 120); }, 100);
    const audio = new AudioContext(), tone = audio.createOscillator(), out = audio.createMediaStreamDestination();
    tone.connect(out); tone.start();
    return new MediaStream([...canvas.captureStream(15).getTracks(), ...out.stream.getTracks()]);
  };
};

/** How many pictures and sounds of others arrive during a second. */
const received = page => page.evaluate(async () => {
  const read = async () => {
    const all = new Map();
    for (const [i, pc] of window.pcs.entries()) if (pc.connectionState === 'connected')
      for (const s of (await pc.getStats()).values()) if (s.type === 'inbound-rtp') all.set(i + s.id, s);
    return all;
  };
  const before = await read();
  await new Promise(r => setTimeout(r, 1000));
  const now = [...await read()].map(([id, s]) => ({ kind: s.kind, pictures: s.framesReceived - (before.get(id)?.framesReceived ?? 0), sound: s.totalAudioEnergy - (before.get(id)?.totalAudioEnergy ?? 0) }));
  return { pictures: now.filter(s => s.kind === 'video' && s.pictures > 2).length, sounds: now.filter(s => s.kind === 'audio' && s.sound > 0.001).length };
});
const hears = (page, count) => until(() => received(page), ({ sounds }) => sounds === count);
let looks = 0;
/** Exactly these people are there, each with a picture that moves from now on; or so many. */
const sees = (page, people, seconds = 20) => page.waitForFunction(([people, look]) => {
  const tiles = [...document.querySelectorAll('[aria-label="会议中的人"] li')];
  if (tiles.length !== (people.length ?? people)) return false;
  if (people.length && !people.every(name => tiles.some(tile => tile.textContent.startsWith(name)))) return false;
  return tiles.every(tile => {
    const video = tile.querySelector('video'), pictures = video?.getVideoPlaybackQuality().totalVideoFrames;
    if (!pictures) return false;
    if (video.look !== look) { video.look = look; video.first = pictures; }
    return pictures > video.first + 5;
  });
}, [people, ++looks], { timeout: seconds * 1000 });
const tile = (page, name) => page.getByRole('list', { name: '会议中的人' }).getByRole('listitem').filter({ hasText: name });
const marked = (page, name, mark) => tile(page, name).getByLabel(mark).waitFor();
const hosts = (page, name) => marked(page, name, '主持人');
const join = async page => { await page.getByLabel('我的画面').waitFor(); await button(page, '加入会议').click(); await button(page, '离开').waitFor(); };
const settled = (page, seconds = 15) => page.getByText('正在重新连接').first().waitFor({ state: 'detached', timeout: seconds * 1000 });
const panel = (page, name) => page.getByRole('button', { name: new RegExp(`^${name}`) });

const phone = { viewport: { width: 360, height: 740 }, isMobile: true, hasTouch: true };
const admin = await open('admin'), audience = await open('audience', true);
const host = await open('host', true, { permissions: ['clipboard-read', 'clipboard-write'] }), hong = await open('hong', true);
const ming = await open('ming', true, phone, await connect(9223)), late = await open('late', true);
for (const page of [host, hong, ming, late]) { await page.addInitScript(prepare, page === ming); await page.addInitScript(showClock); }

await signIn(admin, '/studio');
const ids = {};
await Promise.all(['host', 'ming', 'hong', 'late', ...Array.from({ length: 9 }, (_, i) => `guest${i}`)].map(async username => {
  ids[username] = (await call(admin, 'POST', '/users', { username, password: PASSWORD, role: username === 'host' ? 'streamer' : 'viewer' })).id;
}));

// A show with a stage and its audience, from before the meeting until after its first session
const show = (async () => {
  const room = await createRoom(admin, 'show', '连麦直播');
  await button(admin, '开始直播').click();
  await button(admin, '打开摄像头上台').click();
  await check('a show is live on a stage', shows(admin, '观众正在看你们的直播', 40));
  await audience.goto(`${SITE}/rooms/${room}`);
  await check('its audience watches', audience.waitForFunction(() => { const v = document.querySelector('video'); return v?.currentTime > 1 && v.videoWidth === 1920; }));
  await audience.evaluate(() => {
    let pictures = 0, at = performance.now();
    window.longest = 0;
    setInterval(() => {
      const total = document.querySelector('video')?.getVideoPlaybackQuality().totalVideoFrames ?? 0, now = performance.now();
      window.longest = Math.max(window.longest, now - at);
      if (total !== pictures) { pictures = total; at = now; }
    }, 100);
  });
  return room;
})();
/** The audience had a picture all the time since the last question. */
const goesOn = async () => {
  await show;
  const longest = await audience.evaluate(() => { const { longest } = window; window.longest = 0; return Math.round(longest); });
  console.log('longest stop of the show', longest, 'ms');
  if (longest > 5000) fail('the show stopped');
};

await signIn(host, '/meetings', 'host', PASSWORD);
await button(host, '新建会议').click();
await host.getByLabel('会议名称').fill(NAME);
await host.getByRole('checkbox', { name: '加入时需要密码' }).click();
await host.getByLabel('会议密码').fill('tiger');
await button(host, '创建').click();
await host.bringToFront();
await button(host, `复制 ${NAME} 的链接`).click();
await shows(host, '链接已复制');
const link = await host.evaluate(() => navigator.clipboard.readText()), path = new URL(link).pathname, id = path.split('/').pop();
await host.goto(link);
await check('a streamer creates a meeting and joins with its link', join(host));
const enter = async page => { await page.getByLabel('会议密码').fill('tiger'); await button(page, '下一步').click(); };
await signIn(ming, path, 'ming', PASSWORD);
await ming.getByLabel('会议密码').fill('lion');
await button(ming, '下一步').click();
await check('a wrong password is refused', shows(ming, '会议密码不正确'));
await enter(ming);
await check('the right one leads into the meeting', join(ming));
await signIn(hong, path, 'hong', PASSWORD);
await enter(hong);
await join(hong);
const all = [host, ming, hong], three = ['host', 'ming', 'hong'];
await check('everybody sees everybody', Promise.all(all.map(page => sees(page, three))));
await check('and hears the others', Promise.all(all.map(page => hears(page, 2))));
await check('a phone offers no screen and fits', Promise.all([
  button(ming, '共享屏幕').count().then(n => n && fail('it offers one')),
  ming.evaluate(() => { if (document.documentElement.scrollWidth > innerWidth) throw new Error('it is too wide'); }),
]));
const [session] = await openMeetings();
await show;
await check('the delay between two people is below 300 ms', (async () => {
  for (const [page, name] of [[host, 'ming'], [ming, 'host']]) {
    // The larger pictures come after some seconds
    const ms = await until(() => delay(page, tile(page, name).locator('video')), ms => ms < 300, 10);
    console.log('delay from', name, ms, 'ms');
  }
})());

const speaks = (page, volume) => page.evaluate(volume => { for (const voice of window.voices) voice.gain.value = volume; }, volume);
await Promise.all([speaks(host, 0), speaks(ming, 0)]);
const onlySpeaker = (page, name) => page.waitForFunction(name => {
  const marks = [...document.querySelectorAll('[aria-label="会议中的人"] [aria-label="正在说话"]')];
  return marks.length === 1 && marks[0].closest('li').textContent.startsWith(name);
}, name);
await check('the speaker is marked', Promise.all(all.map(page => onlySpeaker(page, 'hong'))));
await Promise.all([speaks(hong, 0), speaks(ming, 1)]);
await check('and then the next one', Promise.all(all.map(page => onlySpeaker(page, 'ming'))));
await Promise.all([host, hong].map(page => speaks(page, 1)));

await button(hong, '共享屏幕').click();
await check('everybody sees the screen large', Promise.all(all.map(page => page.waitForFunction(() => {
  const video = document.querySelector('figure video'), small = document.querySelector('[aria-label="会议中的人"] li');
  const width = video?.getBoundingClientRect().width;
  return video?.videoWidth >= width && width > 2.5 * small.getBoundingClientRect().width;
}))));
await picture(host, 'meeting-screen');
await picture(ming, 'meeting-screen-phone');
await button(host, '共享屏幕').click();
await check('a second screen is refused', shows(host, 'hong 正在共享屏幕'));
await button(hong, '停止共享').click();
await check('the screen ends', Promise.all(all.map(page => gone(page.locator('figure')))));
await button(host, '共享屏幕').click();
await check('and the next one follows', Promise.all([ming, hong].map(page => shows(page, 'host 的屏幕'))));
await button(host, '停止共享').click();
await gone(ming.locator('figure'));

await panel(host, '聊天').click();
await say(host, '第一句');
await check('a closed chat counts messages', ming.getByRole('button', { name: '聊天 1 条未读' }).waitFor());
await panel(ming, '聊天').tap();
await shows(ming, '第一句');
await check('under the chat of a phone only the sound goes on', until(() => received(ming), ({ pictures, sounds }) => pictures === 0 && sounds === 2));
await say(ming, '收到');
await check('the answer arrives', shows(host, '收到'));
await button(ming, '关闭聊天').tap();

const report = async (title, reason) => { await ming.getByLabel('举报原因').fill(reason); await button(ming, '提交举报').tap(); await gone(ming.getByRole('dialog', { name: title })); };
await button(ming, '举报会议').tap();
await report('举报会议', '骚扰');
await panel(ming, '参会者').tap();
await button(ming, '举报 hong').tap();
await report('举报用户', '骂人');
await button(ming, '关闭参会者').tap();
await check('reports reach the admin', (async () => {
  const page = await admin.context().newPage();
  await page.goto(`${SITE}/moderation`);
  for (const reason of ['骚扰', '骂人']) await shows(page, reason);
  await page.close();
})());

await panel(host, '参会者').click();
await button(host, '静音 ming').click();
await check('the host mutes', button(ming, '打开麦克风').waitFor());
await marked(host, 'ming', '已静音');
await button(ming, '打开麦克风').tap();
await check('and the person speaks again', hears(host, 2));

// The others keep the picture of the person who is away for a moment
await cause('cut');
await check('a lost network is told', shows(ming, '正在重新连接', 40));
await panel(host, '聊天').click();
await say(host, '你错过的');
await tile(hong, 'ming').waitFor();
await cause('join');
const back = Date.now();
await check('it heals by itself', settled(ming).then(() => Promise.all(all.map(page => sees(page, three, 30)))));
console.log('back after', Date.now() - back, 'ms');
await panel(ming, '聊天').tap();
await check('and brings the missed message', shows(ming, '你错过的'));
await button(ming, '关闭聊天').tap();
await check('with the sound', Promise.all(all.map(page => hears(page, 2))));

const limits = (async () => {
  await signIn(late, path, 'late', PASSWORD);
  await enter(late);
  await late.getByLabel('我的画面').waitFor();
})();
const guests = [];
for (let i = 0; i < 9; i++) guests.push(await visitor(`guest${i}`));
await Promise.all(guests.map(ask => ask('POST', `/meetings/${id}/enter`, { password: 'tiger' })));
const answers = await Promise.all(guests.map(ask => ask('POST', `/meetings/${id}/stay`)));
await check('of 9 at once 7 get in', (async () => {
  const refused = answers.filter(({ ok }) => !ok);
  if (refused.length !== 2 || !refused.every(({ text }) => text.includes('meeting_full'))) fail(refused.map(({ status, text }) => `${status} ${text}`).join());
})());
const crowd = await open('crowd', true);
await crowd.goto(SITE);
await crowd.evaluate(readFileSync('/livekit.js', 'utf8'));
await crowd.evaluate(tickets => Promise.all(tickets.map(async ({ url, token }, i) => {
  const canvas = Object.assign(document.createElement('canvas'), { width: 320, height: 180 }), g = canvas.getContext('2d');
  let n = 0;
  setInterval(() => { g.fillStyle = `hsl(${i * 50} 60% 50%)`; g.fillRect(0, 0, 320, 180); g.fillStyle = '#fff'; g.fillRect(n++ * 7 % 320, 50, 30, 30); }, 66);
  const audio = new AudioContext(), tone = audio.createOscillator(), out = audio.createMediaStreamDestination();
  tone.connect(out); tone.start();
  const room = new LivekitClient.Room();
  addEventListener('leave', () => room.disconnect());
  // They only send, which saves the work for 63 pictures
  await room.connect(url, token, { autoSubscribe: false });
  await room.localParticipant.publishTrack(canvas.captureStream(15).getVideoTracks()[0], { source: 'camera', simulcast: false });
  await room.localParticipant.publishTrack(out.stream.getAudioTracks()[0], { source: 'microphone' });
})), answers.filter(({ ok }) => ok).map(({ data }) => data));
await check('LiveKit has 10 people', until(() => connected(session), people => people.length === 10));
await check('10 people on a computer', sees(host, 10));
await check('with the sound of all', hears(host, 9));
await limits;
await button(late, '加入会议').click();
await check('nobody else gets in', shows(late, '会议最多 10 人'));
await picture(host, 'meeting-ten');
/** How many others can be seen in the list. */
const inView = page => page.getByRole('list', { name: '会议中的人' }).evaluate(list => {
  const { top, bottom } = list.getBoundingClientRect();
  return [...list.children].slice(1).filter(tile => { const r = tile.getBoundingClientRect(); return r.bottom > top + 1 && r.top < bottom - 1; }).length;
});
const getsOnlyVisible = async () => {
  const count = await inView(ming);
  console.log(count, 'of 9 others in view');
  if (count > 8) fail('all are in view');
  await until(() => received(ming), ({ pictures, sounds }) => pictures === count && sounds === 9);
};
await ming.setViewportSize({ width: 740, height: 360 });
await check('a phone gets no pictures out of view', getsOnlyVisible());
await ming.getByRole('list', { name: '会议中的人' }).evaluate(list => { list.scrollTop = list.scrollHeight; });
await check('nor after scrolling', getsOnlyVisible());
await picture(ming, 'meeting-ten-phone');
await ming.setViewportSize(phone.viewport);
await crowd.evaluate(() => { dispatchEvent(new Event('leave')); });
await Promise.all(guests.map(ask => ask('DELETE', `/meetings/${id}/stay`)));
await check('the guests leave', Promise.all(all.map(page => sees(page, three))));
await crowd.close();

await panel(host, '参会者').click();
await button(host, '锁定会议').click();
await check('everybody sees the lock', shows(ming, '已锁定'));
await button(late, '加入会议').click();
await check('a locked meeting lets nobody in', shows(late, '主持人锁定了会议'));
await late.close();
await check('a reload returns within 10 s', (async () => {
  const start = Date.now(), lap = name => console.log('reload:', name, Date.now() - start, 'ms');
  await hong.reload(); lap('page');
  await hong.getByLabel('我的画面').waitFor(); lap('own picture');
  await join(hong); lap('joined');
  await sees(hong, three); lap('sees the others');
  await sees(host, three); lap('is seen');
  if (Date.now() - start > 10_000) fail('too slow');
})());
const second = await hong.context().newPage();
await second.addInitScript(prepare, false);
await second.addInitScript(showClock);
await second.goto(link);
await join(second);
await check('a second tab replaces the first', shows(hong, '会议已在另一个页面打开'));
await button(hong, '在这里继续').click();
await check('which can take over again', Promise.all([shows(second, '会议已在另一个页面打开'), sees(hong, three)]));
await second.close();
await button(host, '解除锁定').click();
await gone(ming.getByText('已锁定'));
await check('the show went on', goesOn());

await cause('crash');
await check('the service is back', until(() => call(host, 'GET', `/meetings/${id}/session`).then(({ people }) => people.map(({ name }) => name).join(), () => ''), people => people === three.join()));
await check('nobody lost the meeting', Promise.all([...all.map(page => sees(page, three)), openMeetings().then(names => names.join() === session || fail(names.join()))]));

await button(host, '让 hong 主持').click();
await confirm(host, '移交');
await check('the role is handed over', hosts(ming, 'hong'));
await panel(hong, '参会者').click();
await check('but the creator cannot be removed', button(hong, '移出 ming').waitFor().then(() => button(hong, '移出 host').count()).then(n => n && fail('it is offered')));
const leave = async () => { await button(host, '离开').click(); await shows(host, '你已离开会议'); };
/** The host gets a question first. */
const asked = async question => { await button(host, '离开').click(); await host.getByRole('alertdialog').getByText(question).waitFor(); };
const comeBack = async () => { await button(host, '重新加入').click(); await join(host); };
await leave();
await check('the meeting goes on without the creator', sees(ming, ['ming', 'hong']));
await comeBack();
await check('who gets the role back on return', hosts(ming, 'host'));
await asked('离开后，ming 会成为主持人');
await confirm(host, '离开');
await check('without a host the first one gets the role', hosts(hong, 'ming'));
await comeBack();
await hosts(hong, 'host');

const ticket = await call(hong, 'POST', `/meetings/${id}/stay`);
await panel(host, '参会者').click();
await button(host, '移出 hong').click();
await confirm(host, '移出');
await check('a removed person is told', shows(hong, '你被移出了会议'));
await hong.evaluate(readFileSync('/livekit.js', 'utf8'));
await check('an old token does not bring them back', hong.evaluate(({ url, token }) => new Promise((resolve, reject) => {
  const room = new LivekitClient.Room();
  room.on('disconnected', resolve);
  setTimeout(() => reject(new Error(`still ${room.state}`)), 10_000);
  room.connect(url, token).catch(resolve);
}), ticket).then(() => until(() => connected(session), people => people.length === 2)));
await hong.goto(link);
await hong.getByLabel('我的画面').waitFor();
await button(hong, '加入会议').click();
await check('nor does the link', shows(hong, '主持人把你移出了这次会议'));

await button(host, '结束会议').click();
await confirm(host, '结束会议');
await check('the end is told', Promise.all([host, ming].map(page => shows(page, '会议已结束'))));
await check('LiveKit closes the room', until(openMeetings, names => names.length === 0));
await comeBack();
await button(ming, '重新加入').tap();
await join(ming);
await join(hong);
await check('the link works again, also for who was removed', Promise.all(all.map(page => sees(page, three))));
const [next] = await openMeetings();
await check('in a new session', (async () => next && next !== session || fail(next))());
await check('the show outlived the first one', goesOn());
await call(admin, 'DELETE', `/rooms/${await show}/broadcast`);
await check('the end of the show', shows(audience, '直播已结束'));
await check('does not touch the meeting', Promise.all(all.map(page => sees(page, three))));

await cause('stop-livekit');
await check('without LiveKit the pages wait', Promise.all(all.map(page => shows(page, '正在重新连接'))));
// Longer than the 30 s after which somebody absent loses the place
await sleep(35_000);
await cause('start-livekit');
const restarted = Date.now();
// The client of LiveKit has to give up its old connection first, with pauses of some seconds
await check('then everybody is back', Promise.all(all.map(page => settled(page, 60))).then(() => Promise.all(all.map(page => sees(page, three)))));
console.log('back after', Date.now() - restarted, 'ms');
await check('in the same session', until(openMeetings, names => names.join() === next));

const banned = Date.now();
await call(admin, 'PUT', `/users/${ids.hong}/ban`);
await check('a banned person is told', shows(hong, '这个账号已被封禁'));
await check('and was disconnected within 1 s', hong.evaluate(() => window.closedAt).then(at => {
  console.log('from the ban to the end of the connection', at - banned, 'ms');
  if (!(at - banned < 1000)) fail('too slow');
}));
await check('the others go on', Promise.all([host, ming].map(page => sees(page, ['host', 'ming']))));

const log = [];
for (let page = 1; page === 1 || log.length % 20 === 0; page++) {
  const { items } = await call(admin, 'GET', `/audit?kind=meeting&page=${page}`);
  if (!items.length) break;
  log.push(...items);
}
const entries = log.reverse().map(({ action, actor, detail }) => `${action.split('.')[1]} ${detail?.user ?? actor}`);
await check('the log has every stay once, so no failure ended one', (async () => {
  const count = (action, name) => entries.filter(entry => entry === `${action} ${name}`).length;
  const found = Object.fromEntries(['create host', 'end host', 'remove hong', ...three.flatMap(name => [`join ${name}`, `leave ${name}`])].map(entry => [entry, count(...entry.split(' '))]));
  found.guests = entries.filter(entry => /^(join|leave) guest/.test(entry)).length;
  const expected = { 'create host': 1, 'end host': 1, 'remove hong': 1, 'join host': 4, 'leave host': 3, 'join ming': 2, 'leave ming': 1, 'join hong': 2, 'leave hong': 1, guests: 14 };
  if (JSON.stringify(found) !== JSON.stringify(expected)) fail(JSON.stringify(found));
})());

const li = await open('li', true), GUEST = '访客 小李';
await li.addInitScript(prepare, false);
await li.addInitScript(showClock);
await li.goto(link);
await li.getByLabel('你的姓名').fill('小李');
await button(li, '下一步').click();
await enter(li);
await join(li);
const withGuest = ['host', 'ming', GUEST];
await check('a guest joins with a name', Promise.all([host, ming, li].map(page => sees(page, withGuest))));
await check('and is heard', Promise.all([hears(host, 2), hears(li, 2)]));
await panel(li, '聊天').click();
await say(li, '大家好');
await panel(host, '聊天').click();
await check('and writes', shows(host, '大家好'));
await picture(li, 'meeting-guest');
const guestId = async () => (await call(host, 'GET', `/meetings/${id}/session`)).people.find(({ name }) => name === GUEST)?.id;
const before = await guestId();
await li.reload();
await join(li);
await check('a reload keeps the same guest', Promise.all([sees(host, withGuest), guestId().then(now => now === before || fail(`${before} ${now}`))]));
const elsewhere = await li.context().newPage();
await elsewhere.goto(SITE);
await check('who sees nothing else of the site', elsewhere.getByLabel('用户名').waitFor());
await elsewhere.close();
await button(ming, '离开').tap();
await check('others leave without a question', shows(ming, '你已离开会议'));
await sees(host, ['host', GUEST]);
await asked(`离开后，${GUEST} 会成为主持人`);
await picture(host, 'meeting-leave');
await confirm(host, '离开，让他们继续');
await check('a guest can go on alone as host', hosts(li, GUEST));
await comeBack();
await hosts(li, 'host');
await button(li, '离开').click();
await shows(li, '你已离开会议');
await sees(host, ['host']);
await asked('会议里没有其他人了，要结束会议吗？');
await confirm(host, '结束会议');
await check('a host who is alone ends the meeting on leaving', Promise.all([shows(host, '会议已结束'), until(openMeetings, names => names.length === 0)]));
process.exit();
