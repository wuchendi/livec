import { chromium } from 'playwright-core';

const { SITE, LIVEC_ADMIN_USERNAME: ADMIN, LIVEC_ADMIN_PASSWORD: ADMIN_PASSWORD } = process.env;
const RUN = `check-${Date.now()}`, STREAMER = `${RUN}-s`, VIEWER = `${RUN}-v`, PASSWORD = 'check password', started = Date.now();
const browser = await chromium.connectOverCDP('http://127.0.0.1:9222');
const pages = {};
const check = async (name, promise) => {
  const ok = await promise.then(() => true, e => { console.log(e.message.split('\n')[0]); return false; });
  console.log(ok ? 'PASS' : 'FAIL', name, `[${((Date.now() - started) / 1000).toFixed(0)} s]`);
  if (ok) return;
  for (const [who, page] of Object.entries(pages)) { await page.bringToFront(); await page.screenshot({ path: `/out/users-fail-${who}.png` }); }
  throw new Error(name);
};
const button = (page, name) => page.getByRole('button', { name, exact: true });
const confirm = (page, name) => page.getByRole('alertdialog').getByRole('button', { name }).click();
const link = (page, name) => page.getByRole('navigation').getByRole('link', { name });
const gone = locator => locator.waitFor({ state: 'detached' });
const signIn = async (who, username, password, path = '/') => {
  const page = pages[who] ??= await (await browser.newContext({ locale: 'zh-CN' })).newPage();
  page.setDefaultTimeout(15000);
  page.on('pageerror', e => console.log('page error:', e.message));
  await page.goto(SITE + path);
  await page.getByLabel('用户名').fill(username);
  await page.getByLabel('密码').fill(password);
  await button(page, '登录').click();
  await button(page, '我的账号').waitFor();
  return page;
};
const addUser = async (page, name, role) => {
  await button(page, '新建用户').click();
  await page.getByLabel('用户名').fill(name);
  await page.getByLabel('密码').fill(PASSWORD);
  await page.getByRole('combobox').click();
  await page.getByRole('option', { name: role }).click();
  await button(page, '创建').click();
  await page.getByRole('row').filter({ hasText: name }).waitFor();
};

try {
  const admin = await signIn('admin', ADMIN, ADMIN_PASSWORD, '/users');
  await check('admin creates users', addUser(admin, STREAMER, '主播').then(() => addUser(admin, VIEWER, '观众')));
  await admin.screenshot({ path: '/out/users.png' });

  const streamer = await signIn('streamer', STREAMER, PASSWORD, '/studio');
  await check('streamer has no user page', gone(link(streamer, '用户')));
  await check('streamer sees no rooms of others', streamer.getByText('还没有房间').waitFor());
  await button(streamer, '新建房间').click();
  await streamer.getByLabel('房间名称').fill(RUN);
  await button(streamer, '创建').click();
  await streamer.waitForURL(/studio\/[0-9a-f-]{36}$/);
  await button(streamer, '开始直播').click();
  await check('streamer starts the own room', button(streamer, '结束直播').waitFor());
  const room = streamer.url().split('/').pop();

  const viewer = await signIn('viewer', VIEWER, PASSWORD, `/rooms/${room}`);
  await check('viewer opens the room', viewer.getByText('主播正在准备').waitFor());
  await check('viewer has no studio', gone(link(viewer, '主播台')));
  await viewer.screenshot({ path: '/out/users-viewer.png' });
  const say = async (page, text) => { await page.getByLabel('消息', { exact: true }).fill(text); await button(page, '发送').click(); };
  const manage = async item => { await streamer.getByLabel(`管理 ${VIEWER} 的消息`).first().click(); await streamer.getByRole('menuitem', { name: item }).click(); };
  await say(viewer, '主播好');
  const sent = Date.now();
  await check('message reaches the streamer', streamer.getByText('主播好').waitFor());
  console.log('chat delay below', Date.now() - sent, 'ms');
  await say(streamer, '大家好');
  await check('answer reaches the viewer', viewer.getByText('大家好').waitFor());
  await viewer.screenshot({ path: '/out/users-chat.png' });
  await viewer.goto('about:blank');
  await say(streamer, '离开时发的');
  await streamer.getByText('离开时发的').waitFor();
  await viewer.goto(`${SITE}/rooms/${room}`);
  await check('viewer gets what was written while away', viewer.getByText('离开时发的').waitFor());
  await manage(`禁言 ${VIEWER}`);
  await streamer.getByLabel(`解除禁言 ${VIEWER}`).waitFor();
  await say(viewer, '还能说吗');
  await check('muted viewer cannot write', viewer.getByText('你在这个房间被禁言了').waitFor());
  await streamer.screenshot({ path: '/out/users-studio-chat.png', fullPage: true });
  await manage('删除消息');
  await check('deleted message disappears for the viewer', gone(viewer.getByText('主播好', { exact: true })));

  await viewer.goto(`${SITE}/studio/${room}`);
  await check('viewer cannot open the studio', viewer.getByText('没有权限').waitFor());

  await button(viewer, '我的账号').click();
  await viewer.getByRole('menuitem', { name: '修改密码' }).click();
  await viewer.getByLabel('当前密码').fill(PASSWORD);
  await viewer.getByLabel('新密码').fill(`${PASSWORD} 2`);
  await button(viewer, '保存').click();
  await check('viewer changes the password', viewer.getByText('密码已修改').waitFor());

  await button(admin, `编辑 ${VIEWER}`).click();
  await admin.getByRole('combobox').click();
  await admin.getByRole('option', { name: '主播' }).click();
  await button(admin, '保存').click();
  await gone(admin.getByRole('dialog'));
  await viewer.reload();
  await check('new role works in the same session', viewer.getByText('这是别人的房间').waitFor());

  await link(admin, '主播台').click();
  await check('admin sees the owner', admin.getByRole('row').filter({ hasText: RUN }).getByText(STREAMER).waitFor());
  await button(streamer, '摄像头').click();
  await check('streamer is live', streamer.getByText('观众正在看你的直播').waitFor({ timeout: 25000 }));
  await link(admin, '直播管理').click();
  await admin.getByRole('row').filter({ hasText: STREAMER }).getByText('直播中').waitFor();
  await admin.screenshot({ path: '/out/users-live.png' });
  await button(admin, `停播 ${RUN}`).click();
  await confirm(admin, '停播');
  await check('streamer learns that an admin stopped it', streamer.getByText('被管理员停止了').waitFor());

  await button(streamer, '开始直播').click();
  await button(streamer, '结束直播').waitFor();
  await viewer.goto(`${SITE}/rooms/${room}`);
  await viewer.getByText('主播正在准备').waitFor();
  await link(admin, '用户').click();
  await button(admin, `封禁 ${STREAMER}`).click();
  await confirm(admin, '封禁');
  await check('ban ends the broadcast', viewer.getByText('直播已结束').waitFor());
  await check('banned user is signed out', streamer.getByLabel('用户名').waitFor());
  const login = async () => {
    await streamer.getByLabel('用户名').fill(STREAMER);
    await streamer.getByLabel('密码').fill(PASSWORD);
    await button(streamer, '登录').click();
  };
  await login();
  await check('banned user cannot sign in', streamer.getByText('这个账号已被封禁').waitFor());
  await admin.screenshot({ path: '/out/users-banned.png' });
  await button(admin, `解封 ${STREAMER}`).click();
  await button(admin, `封禁 ${STREAMER}`).waitFor();
  await login();
  await check('sign-in works after the ban', button(streamer, '我的账号').waitFor());
  await button(admin, `删除 ${STREAMER}`).click();
  await confirm(admin, '删除');
  await check('deleted user is signed out', streamer.getByLabel('用户名').waitFor());
  await link(admin, '操作记录').click();
  await check('user changes are recorded', admin.getByRole('row').filter({ hasText: '删除用户' }).filter({ hasText: STREAMER }).waitFor());
  await admin.screenshot({ path: '/out/users-audit.png' });
}
catch (e) { console.log('stopped:', e.message.split('\n')[0]); process.exitCode = 1; }
finally {
  // Removes only what this run created
  const left = await pages.admin.evaluate(async run => {
    const { token } = JSON.parse(localStorage.getItem('livec-session')).state;
    const call = async (method, path) => { const r = await fetch(`/api${path}`, { method, headers: { Authorization: `Bearer ${token}` } }); return method === 'GET' ? r.json() : r.status; };
    for (const user of await call('GET', '/users')) if (user.username.startsWith(run)) await call('DELETE', `/users/${user.id}`);
    for (const room of await call('GET', '/rooms')) if (room.name === run) { await call('DELETE', `/rooms/${room.id}/broadcast`); await call('DELETE', `/rooms/${room.id}`); }
    const rest = [...(await call('GET', '/users')).map(u => u.username), ...(await call('GET', '/rooms')).map(r => r.name)].filter(name => name.startsWith(run));
    await call('DELETE', '/session');
    return rest;
  }, RUN).catch(e => [e.message]);
  if (left.length) { console.log('FAIL cleanup:', left); process.exitCode = 1; }
}
process.exit();
