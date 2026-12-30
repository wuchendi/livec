import { readFileSync, writeFileSync } from 'node:fs';
import { button, call, check, confirm, createRoom, open, picture, plays, say, shows, signIn, SITE } from './browser.mjs';

const host = await open('host'), viewer = await open('viewer'), guest = await open('guest', true);
// Waits until exactly this many people on stage have a moving picture
const pictures = (page, count) => page.waitForFunction(n => {
  const videos = [...document.querySelectorAll('[aria-label="台上的人"] video')];
  return videos.length === n && videos.every(v => v.videoWidth > 0 && v.currentTime > 0.5);
}, count);

await signIn(host, '/studio');
await call(host, 'POST', '/users', { username: 'guest', password: 'rain on a tin roof', role: 'viewer' });
const room = await createRoom(host, 'show', '连麦直播');
await button(host, '开始直播').click();
await check('broadcast prepared', shows(host, '30 分钟内上台'));
await button(host, '打开摄像头上台').click();
await check('live through the composite', shows(host, '观众正在看你们的直播', 25));

await signIn(guest, `/rooms/${room}`, 'guest', 'rain on a tin roof');
await button(guest, '申请上台').click();
await check('guest waits', shows(guest, '等待主播同意'));
await button(host, '同意 guest').click();
await check('guest joins after approval', button(guest, '下台').waitFor());
await check('streamer sees the guest', pictures(host, 2));
await check('guest sees the streamer', pictures(guest, 2));

await viewer.goto(`${SITE}/rooms/${room}`);
await check('viewer watches the composite', viewer.waitForFunction(() => {
  const v = document.querySelector('video');
  return v?.currentTime > 2 && v.videoWidth === 1920 && v.webkitAudioDecodedByteCount > 0;
}));

// SRS and LiveKit both receive from browsers at the same time
const streamer = await open('streamer', true), audience = await open('audience', true);
await call(host, 'POST', '/users', { username: 'streamer', password: 'rain on a tin roof', role: 'streamer' });
await signIn(streamer, '/studio', 'streamer', 'rain on a tin roof');
const standard = await createRoom(streamer, 'solo');
await button(streamer, '开始直播').click();
await button(streamer, '摄像头').click();
await check('another streamer goes live from the browser', shows(streamer, '观众正在看你的直播', 20));
await audience.goto(`${SITE}/rooms/${standard}`);
await check('its viewer watches', plays(audience));
const before = await viewer.evaluate(() => document.querySelector('video').currentTime);
await check('the co-host show goes on', viewer.waitForFunction(before => document.querySelector('video').currentTime > before + 2, before).then(() => pictures(host, 2)));
await call(streamer, 'DELETE', `/rooms/${standard}/broadcast`);
await check('only the other broadcast ends', shows(audience, '直播已结束').then(() => shows(host, '观众正在看你们的直播')));
await streamer.close();
await audience.close();

await picture(viewer, 'show-viewer');
await picture(host, 'show-host');
await picture(guest, 'show-guest');
await button(host, '静音 guest').click();
await check('streamer mutes the guest', button(guest, '打开麦克风').waitFor());

// The service crashes: chats reconnect on their own and catch up
await say(host, 'before');
await check('chat reaches the viewer', shows(viewer, 'before'));
writeFileSync('/out/show-api', '');
await check('chat notices the restart', shows(viewer, '正在重新连接'));
await check('service is back', (async () => {
  for (let i = 0; i < 75; i++) {
    if (await call(host, 'GET', '/me').then(() => true, () => false)) return;
    await host.waitForTimeout(200);
  }
  throw new Error('no answer');
})());
// The front may refuse for up to 3 s more, until its search for the stopped service ends; the text then comes back
await check('streamer writes again', (async () => {
  for (let i = 0; i < 5; i++) {
    const answer = host.waitForResponse(r => r.request().method() === 'POST' && r.url().endsWith('/messages'));
    await say(host, 'after');
    if ((await answer).ok()) return;
  }
  throw new Error('refused');
})());
await check('viewer gets the missed message', shows(viewer, 'after'));
await check('chat has each message once', viewer.waitForFunction(() => [...document.querySelectorAll('[aria-label="聊天"] li')].map(li => li.textContent.split('：')[1]).filter(Boolean).join() === 'before,after'));

await guest.reload();
await button(guest, '上台').click();
await check('guest returns after a reload', pictures(guest, 2));

writeFileSync('/out/show-crash', '');
await check('composite crash interrupts', shows(host, '直播画面断开了'));
await check('composite restarts within the grace period', shows(host, '观众正在看你们的直播', 30));

await button(host, '下台').click();
await confirm(host, '下台');
await check('streamer leaving interrupts', shows(host, '直播画面断开了'));
await check('guest stays on stage', pictures(guest, 1));
await button(host, '打开摄像头上台').click();
await check('returning streamer resumes', shows(host, '观众正在看你们的直播'));

const ticket = await call(guest, 'GET', `/rooms/${room}/stage/seat`);
await button(host, '请下台 guest').click();
await check('guest is removed and told so', shows(guest, '主播已请你下台'));
await check('guest sees the broadcast again', button(guest, '申请上台').waitFor());
await guest.evaluate(readFileSync('/livekit.js', 'utf8'));
await check('old token does not bring the guest back', guest.evaluate(async ({ url, token }) => {
  const stage = new LivekitClient.Room();
  await stage.connect(url, token).catch(() => {});
  await new Promise(r => setTimeout(r, 3000));
  if (!token || stage.state === 'connected') throw new Error('still connected, or no token');
}, ticket));

await button(host, '结束直播').click();
await confirm(host, '结束直播');
await check('broadcast ends', shows(viewer, '直播已结束'));
process.exit();
