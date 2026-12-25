import { writeFileSync } from 'node:fs';
import { chromium } from 'playwright-core';

const SITE = 'http://front:3000', started = Date.now();
const browser = await chromium.connectOverCDP('http://127.0.0.1:9222');
const context = browser.contexts()[0];
const open = async () => {
  const page = await context.newPage();
  page.setDefaultTimeout(10000);
  page.on('pageerror', e => console.log('page error:', e.message));
  page.on('console', m => m.type() === 'error' && console.log('console:', m.text().slice(0, 200)));
  return page;
};
const host = await open(), guest = await open(), viewer = await open();
const check = async (name, promise) => {
  const ok = await promise.then(() => true, e => { console.log(e.message.split('\n')[0]); return false; });
  console.log(ok ? 'PASS' : 'FAIL', name, `[${((Date.now() - started) / 1000).toFixed(0)} s]`);
  if (ok) return;
  for (const [who, page] of Object.entries({ host, guest, viewer })) await page.screenshot({ path: `/out/show-fail-${who}.png` });
  process.exit(1);
};
const button = (page, name) => page.getByRole('button', { name, exact: true });
const confirm = (page, name) => page.getByRole('alertdialog').getByRole('button', { name }).click();
const shows = (page, text, seconds = 10) => page.getByText(text).first().waitFor({ timeout: seconds * 1000 });
// Waits until exactly this many people on stage have a moving picture
const pictures = (page, count) => page.waitForFunction(n => {
  const videos = [...document.querySelectorAll('[aria-label="台上的人"] video')];
  return videos.length === n && videos.every(v => v.videoWidth > 0 && v.currentTime > 0.5);
}, count);

for (let i = 0; i < 30; i++) { if ((await host.request.get(`${SITE}/api/rooms`).catch(() => null))?.status() === 401) break; await new Promise(r => setTimeout(r, 500)); }
await host.goto(`${SITE}/studio`);
await host.getByLabel('用户名').fill('admin');
await host.getByLabel('密码').fill('admin');
await button(host, '登录').click();
await button(host, '新建房间').click();
await host.getByLabel('房间名称').fill('show');
await host.getByRole('combobox').click();
await host.getByRole('option', { name: '连麦直播' }).click();
await button(host, '创建').click();
await check('co-host room created', host.waitForURL(/studio\/[0-9a-f-]{36}$/));
const room = host.url().split('/').pop();
await button(host, '开始直播').click();
await check('broadcast prepared', shows(host, '30 分钟内上台'));
await button(host, '打开摄像头上台').click();
await check('live through the composite', shows(host, '观众正在看你们的直播', 25));

await guest.goto(`${SITE}/rooms/${room}`);
await guest.getByLabel('你的昵称').fill('嘉宾');
await button(guest, '申请上台').click();
await check('guest waits', shows(guest, '等待主播同意'));
await button(host, '同意 嘉宾').click();
await check('guest joins after approval', button(guest, '下台').waitFor());
await check('streamer sees the guest', pictures(host, 2));
await check('guest sees the streamer', pictures(guest, 2));

await viewer.goto(`${SITE}/rooms/${room}`);
await check('viewer watches the composite', viewer.waitForFunction(() => {
  const v = document.querySelector('video');
  return v?.currentTime > 2 && v.videoWidth === 1920 && v.webkitAudioDecodedByteCount > 0;
}, undefined, { timeout: 15000 }));
await viewer.screenshot({ path: '/out/show-viewer.png' });
await host.screenshot({ path: '/out/show-host.png', fullPage: true });
await guest.screenshot({ path: '/out/show-guest.png' });
await button(host, '静音 嘉宾').click();
await check('streamer mutes the guest', button(guest, '打开麦克风').waitFor());

// The service restarts: chats reconnect on their own and catch up
const say = async (page, text) => { await page.getByLabel('消息', { exact: true }).fill(text); await button(page, '发送').click(); };
await say(host, 'before');
await check('chat reaches the viewer', shows(viewer, 'before'));
writeFileSync('/signal/api', '');
await check('chat notices the restart', shows(viewer, '正在重新连接'));
await check('service is back', (async () => { for (;;) { if ((await host.request.get(`${SITE}/api/rooms`).catch(() => null))?.status() === 401) return; await new Promise(r => setTimeout(r, 200)); } })());
await say(host, 'after');
await check('viewer gets the missed message', shows(viewer, 'after'));
await check('chat has each message once', viewer.waitForFunction(() => document.querySelectorAll('[aria-label="聊天"] li').length === 2));

await guest.reload();
await button(guest, '上台').click();
await check('guest returns after a reload', pictures(guest, 2));

writeFileSync('/signal/crash', '');
await check('composite crash interrupts', shows(host, '直播画面断开了', 15));
await check('composite restarts within the grace period', shows(host, '观众正在看你们的直播', 30));

await button(host, '下台').click();
await confirm(host, '下台');
await check('streamer leaving interrupts', shows(host, '直播画面断开了'));
await check('guest stays on stage', pictures(guest, 1));
await button(host, '打开摄像头上台').click();
await check('returning streamer resumes', shows(host, '观众正在看你们的直播', 12));

const ticket = await guest.evaluate(async id => {
  const seat = JSON.parse(sessionStorage.getItem('livec-seats')).state.seats[id];
  return (await fetch(`/api/seats/${seat.id}`, { headers: { Authorization: `Bearer ${seat.secret}` } })).json();
}, room);
await button(host, '请下台 嘉宾').click();
await check('guest is removed and told so', shows(guest, '主播已请你下台'));
await check('guest sees the broadcast again', button(guest, '申请上台').waitFor());
await guest.addScriptTag({ path: 'livekit-client.umd.js' });
await check('old token does not bring the guest back', guest.evaluate(async ({ url, token }) => {
  const stage = new LivekitClient.Room();
  await stage.connect(url, token).catch(() => {});
  await new Promise(r => setTimeout(r, 3000));
  if (stage.state === 'connected') throw new Error('still connected');
}, ticket));

await button(host, '结束直播').click();
await confirm(host, '结束直播');
await check('broadcast ends', shows(viewer, '直播已结束'));
process.exit(0);
