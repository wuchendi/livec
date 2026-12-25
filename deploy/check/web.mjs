import { chromium } from 'playwright-core';

const SITE = process.env.SITE, ORIGINAL = `check ${Date.now()}`, NAME = `${ORIGINAL} renamed`, started = Date.now();
const browser = await chromium.connectOverCDP('http://127.0.0.1:9222');
const context = browser.contexts()[0];
const check = async (name, promise) => {
  const ok = await promise.then(() => true, e => { console.log(e.message.split('\n')[0]); return false; });
  console.log(ok ? 'PASS' : 'FAIL', name, `[${((Date.now() - started) / 1000).toFixed(0)} s]`);
  if (ok) return;
  await streamer.screenshot({ path: '/out/web-fail-streamer.png' });
  await viewer.screenshot({ path: '/out/web-fail-viewer.png' });
  process.exitCode = 1;
  throw new Error(name);
};
const open = async () => {
  const page = await context.newPage();
  page.setDefaultTimeout(20000);
  page.on('pageerror', e => console.log('page error:', e.message));
  page.on('console', m => ['error', 'warning'].includes(m.type()) && console.log('console:', m.text().slice(0, 200)));
  return page;
};
const streamer = await open(), viewer = await open();
const button = (page, name) => page.getByRole('button', { name, exact: true });
const confirm = (page, name) => page.getByRole('alertdialog').getByRole('button', { name }).click();
const picture = page => page.waitForFunction(() => { const v = document.querySelector('video'); return v?.videoWidth > 0 && v.currentTime > 1; });
const shows = (page, text) => page.getByText(text).first().waitFor();
const end = async () => { await button(streamer, '结束直播').click(); await confirm(streamer, '结束直播'); };

try {
  await streamer.goto(`${SITE}/studio`);
  await streamer.getByLabel('用户名').fill(process.env.LIVEC_ADMIN_USERNAME);
  await streamer.getByLabel('密码').fill(process.env.LIVEC_ADMIN_PASSWORD);
  await button(streamer, '登录').click();
  await button(streamer, '新建房间').click();
  await streamer.getByLabel('房间名称').fill(ORIGINAL);
  await button(streamer, '创建').click();
  await streamer.waitForURL(/studio\/[0-9a-f-]{36}$/);
  const room = streamer.url().split('/').pop();
  await check('room created', button(streamer, '开始直播').waitFor());

  await viewer.goto(`${SITE}/rooms/${room}`);
  await check('viewer sees no broadcast', shows(viewer, '还没有开播'));
  await button(streamer, '开始直播').click();
  await check('viewer sees preparation', shows(viewer, '主播正在准备'));
  await button(streamer, '摄像头').click();
  await check('streamer is live', shows(streamer, '观众正在看你的直播'));
  await check('viewer plays over FLV', picture(viewer));
  await streamer.screenshot({ path: '/out/web-studio.png' });
  await viewer.screenshot({ path: '/out/web-watch.png' });

  await button(streamer, '停止推流').click();
  await check('viewer sees the interruption', shows(viewer, '主播暂时离开，恢复后'));
  await button(streamer, '摄像头').click();
  await check('viewer resumes without action', picture(viewer));

  let signed = 0;
  viewer.on('request', r => { if (r.url().includes('.m3u8?exp=') || r.url().includes('.flv?')) signed++; });
  await viewer.route(/\.flv\?/, route => route.abort());
  await viewer.reload();
  await check('viewer falls back to HLS', picture(viewer).then(() => { if (signed < 3) throw new Error(`only ${signed} connections`); }));

  await end();
  await check('viewer sees the end', shows(viewer, '直播已结束'));
  await viewer.getByRole('link', { name: /\d:\d\d/ }).click({ timeout: 40000 });
  await check('viewer watches the replay', picture(viewer));
  await check('replay continues in the part after the interruption', viewer.evaluate(async () => {
    const video = document.querySelector('video');
    video.currentTime = video.duration - 3;
    await new Promise((resolve, reject) => { video.onended = resolve; setTimeout(reject, 15000, new Error(`stuck at ${video.currentTime} of ${video.duration}`)); });
  }));
  await viewer.screenshot({ path: '/out/web-replay.png' });

  await streamer.getByRole('navigation').getByRole('link', { name: '主播台' }).click();
  await streamer.getByRole('row').filter({ hasText: ORIGINAL }).getByRole('button', { name: /编辑/ }).click();
  await streamer.getByLabel('房间名称').fill(NAME);
  await streamer.getByRole('combobox').click();
  await streamer.getByRole('option', { name: '连麦直播' }).click();
  await button(streamer, '保存').click();
  await check('room renamed and switched to co-hosting', streamer.getByRole('row').filter({ hasText: NAME }).getByText('连麦直播').waitFor());
  await streamer.getByRole('row').filter({ hasText: NAME }).getByRole('button', { name: /删除/ }).click();
  await confirm(streamer, '删除');
  await check('room deleted', streamer.getByText(NAME).first().waitFor({ state: 'detached' }));
  await streamer.getByRole('link', { name: '操作记录' }).click();
  await check('actions are recorded', streamer.getByRole('row').filter({ hasText: NAME }).filter({ hasText: '删除房间' }).waitFor());
  // Chrome may never finish a screenshot of a tab behind another one
  await streamer.bringToFront();
  await streamer.screenshot({ path: '/out/web-audit.png' });
  await viewer.goto(`${SITE}/rooms/${room}`);
  await check('deleted room is gone for viewers', shows(viewer, '房间不存在或已删除'));
  await button(streamer, '我的账号').click();
  await streamer.getByRole('menuitem', { name: '退出登录' }).click();
  await check('signed out', streamer.getByLabel('用户名').waitFor());
  await check('other tabs need a new sign-in', viewer.getByLabel('用户名').waitFor());
}
catch (e) { console.log('stopped:', e.message.split('\n')[0]); process.exitCode = 1; }
process.exit();
