import { button, call, check, confirm, createRoom, link, open, picture, plays, row, say, shows, signIn, SITE } from './browser.mjs';

const ORIGINAL = `check ${Date.now()}`, NAME = `${ORIGINAL} renamed`;
const streamer = await open('streamer'), viewer = await open('viewer'), guest = await open('guest', true);

// The camera shows the wall clock: 16 cells in the top row hold the milliseconds modulo 65536, lowest bit first
await streamer.addInitScript(() => {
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
// Median of 15 readings, because compression can blur a cell
const delay = page => page.evaluate(async () => {
  const video = document.querySelector('video'), readings = [];
  const g = Object.assign(document.createElement('canvas'), { width: 128, height: 96 }).getContext('2d', { willReadFrequently: true });
  for (let n = 0; n < 15; n++) {
    g.drawImage(video, 0, 0, 128, 96);
    let clock = 0;
    for (let i = 0; i < 16; i++) if (g.getImageData(i * 8 + 4, 4, 1, 1).data[0] > 127) clock += 2 ** i;
    readings.push((Date.now() - clock) % 65536);
    await new Promise(r => setTimeout(r, 200));
  }
  return readings.sort((a, b) => a - b)[7];
});

await signIn(streamer, '/studio');
const room = await createRoom(streamer, ORIGINAL);
await check('room created', button(streamer, '开始直播').waitFor());

await viewer.goto(`${SITE}/rooms/${room}`);
await check('viewer sees no broadcast', shows(viewer, '还没有开播'));
await say(viewer, '几点开始');
await check('people chat before the broadcast', shows(streamer, '几点开始'));
await button(streamer, '开始直播').click();
await check('viewer sees preparation', shows(viewer, '主播正在准备'));
await button(streamer, '摄像头').click();
await check('streamer is live', shows(streamer, '观众正在看你的直播', 20));
await check('viewer plays over FLV', plays(viewer));
await guest.goto(`${SITE}/rooms/${room}`);
await check('a guest watches without signing in', plays(guest));
await check('a guest reads the chat and counts', Promise.all([shows(guest, '几点开始'), shows(streamer, '1 人在线')]));
await check('a guest sees nothing else', Promise.all([guest.getByRole('navigation'), guest.getByLabel('消息', { exact: true })].map(async l => { if (await l.count()) throw new Error(`${l}`); })));
await picture(guest, 'web-guest');
await check('the chat goes on and marks the start', Promise.all([shows(viewer, '几点开始'), shows(viewer, /^直播开始 /)]));
await button(viewer, '打开声音').waitFor();
await picture(viewer, 'web-sound');
await check('sound is off until the viewer turns it on', button(viewer, '打开声音').click().then(() => viewer.waitForFunction(() => !document.querySelector('video').muted)));
await viewer.waitForTimeout(4000);
await check('delay is below 3 s', delay(viewer).then(ms => { console.log(`delay ${ms} ms`); if (ms >= 3000) throw new Error('too slow'); }));
await picture(streamer, 'web-studio');
await picture(viewer, 'web-watch');

const report = viewer.waitForRequest(/\/playback$/);
await button(streamer, '停止推流').click();
await check('viewer sees the interruption', shows(viewer, '主播暂时离开，恢复后'));
await check('the player reports the quality', report.then(r => console.log(r.postData())));
await button(streamer, '摄像头').click();
await check('viewer resumes without action', plays(viewer));
await check('the sound stays on', viewer.waitForFunction(() => !document.querySelector('video').muted));

await viewer.route(/\.flv\?/, route => route.abort());
const playlist = viewer.waitForRequest(/\/live\/[^?]*\/index\.m3u8$/);
await viewer.reload();
await check('viewer falls back to HLS', Promise.all([playlist, plays(viewer)]));

await button(streamer, '结束直播').click();
await confirm(streamer, '结束直播');
await check('viewer sees the end', Promise.all([shows(viewer, '直播已结束'), shows(viewer, /^直播结束 /)]));
await viewer.getByRole('link', { name: /\d:\d\d/ }).click({ timeout: 40000 });
await check('viewer watches the replay', plays(viewer));
await check('replay continues in the part after the interruption', viewer.evaluate(async () => {
  const video = document.querySelector('video');
  video.currentTime = video.duration - 3;
  await new Promise((resolve, reject) => { video.onended = resolve; setTimeout(() => reject(new Error(`stuck at ${video.currentTime} of ${video.duration}`)), 15000); });
}));
await picture(viewer, 'web-replay');

await link(streamer, '主播台').click();
await row(streamer, ORIGINAL).getByRole('button', { name: /编辑/ }).click();
await streamer.getByLabel('房间名称').fill(NAME);
await streamer.getByRole('combobox').click();
const { cohost } = await call(streamer, 'GET', '/me'), mode = cohost ? '连麦直播' : '单人直播';
await streamer.getByRole('option', { name: mode }).waitFor();
if (!cohost) await check('co-hosting cannot be chosen', streamer.getByRole('option', { name: '连麦直播' }).count().then(n => { if (n) throw new Error('it is offered'); }));
await streamer.getByRole('option', { name: mode }).click();
await button(streamer, '保存').click();
await check(cohost ? 'room renamed and switched to co-hosting' : 'room renamed', row(streamer, NAME).getByText(mode).waitFor());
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
