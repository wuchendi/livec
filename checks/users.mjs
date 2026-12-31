import { button, call, check, confirm, createRoom, fillSignIn, gone, link, open, picture, row, say, shows, signIn, SITE } from './browser.mjs';

const RUN = `check-${Date.now()}`, STREAMER = `${RUN}-s`, VIEWER = `${RUN}-v`, PASSWORD = 'rain on a tin roof', LOCKED = `${RUN}-locked`, WORD = `${RUN}-blocked`;
const addUser = async (page, name, role) => {
  await button(page, '新建用户').click();
  await page.getByLabel('用户名').fill(name);
  await page.getByLabel('密码', { exact: true }).fill(PASSWORD);
  await page.getByRole('combobox').click();
  await page.getByRole('option', { name: role }).click();
  await button(page, '创建').click();
  await row(page, name).waitFor();
};
const admin = await open('admin', true), streamer = await open('streamer', true), viewer = await open('viewer', true);
await signIn(admin, '/users');

try {
  await check('admin creates users', addUser(admin, STREAMER, '主播').then(() => addUser(admin, VIEWER, '观众')));
  await picture(admin, 'users');

  await signIn(streamer, '/studio', STREAMER, PASSWORD);
  await check('streamer has no pages for admins', Promise.all(['用户', '房间管理', '内容审核', '操作记录', '通知'].map(name => gone(link(streamer, name)))));
  await check('streamer sees no rooms of others', shows(streamer, '还没有房间'));
  const room = await createRoom(streamer, RUN);
  await call(streamer, 'PATCH', `/rooms/${room}`, { description: '每周五晚上八点' });
  await button(streamer, '开始直播').click();
  await check('streamer starts the own room', button(streamer, '结束直播').waitFor());

  await link(streamer, '主播台').click();
  const second = await createRoom(streamer, RUN);
  await button(streamer, '开始直播').click();
  await check('streamer cannot start a second broadcast', shows(streamer, '主播的另一个房间还在直播'));
  await call(streamer, 'DELETE', `/rooms/${second}`);
  await streamer.goto(`${SITE}/studio/${room}`);

  await signIn(viewer, `/rooms/${room}`, VIEWER, PASSWORD);
  await check('viewer opens the room', shows(viewer, '主播正在准备'));
  await check('viewer reads the description', shows(viewer, '每周五晚上八点'));
  await check('the streamer sees somebody arrive', shows(streamer, '1 人在线'));
  await check('viewer has no studio', gone(link(viewer, '主播台')));
  await picture(viewer, 'users-viewer');
  const manage = async item => { await streamer.getByLabel(`管理 ${VIEWER} 的消息`).first().click(); await streamer.getByRole('menuitem', { name: item }).click(); };
  await say(viewer, '主播好');
  const sent = Date.now();
  await check('message reaches the streamer', shows(streamer, '主播好'));
  console.log('chat delay below', Date.now() - sent, 'ms');
  await say(streamer, '大家好');
  await check('answer reaches the viewer', shows(viewer, '大家好'));
  await picture(viewer, 'users-chat');
  await viewer.goto('about:blank');
  await say(streamer, '离开时发的');
  await shows(streamer, '离开时发的');
  await viewer.goto(`${SITE}/rooms/${room}`);
  await check('viewer gets what was written while away', shows(viewer, '离开时发的'));
  await say(viewer, '打错了');
  await shows(streamer, '打错了');
  await viewer.getByLabel(`管理 ${VIEWER} 的消息`).last().click();
  await viewer.getByRole('menuitem', { name: '撤回消息' }).click();
  await check('viewer takes back a message', gone(streamer.getByText('打错了', { exact: true })));
  await button(streamer, '慢速模式').click();
  await streamer.getByRole('menuitemradio', { name: '1 分钟' }).click();
  await check('viewer learns about the pause', shows(viewer, '慢速模式：每 1 分钟可发一条'));
  await say(viewer, '第一条');
  await shows(streamer, '第一条');
  await say(viewer, '第二条');
  await check('viewer has to wait', shows(viewer, '房间开了慢速模式'));
  await picture(streamer, 'users-pause');
  await picture(viewer, 'users-pause-viewer');
  await call(streamer, 'PATCH', `/rooms/${room}`, { chat_pause_seconds: 0 });

  await viewer.getByLabel(`管理 ${STREAMER} 的消息`).first().click();
  await viewer.getByRole('menuitem', { name: '举报消息' }).click();
  await viewer.getByLabel('举报原因').fill(`${RUN} 广告`);
  await button(viewer, '提交举报').click();
  await check('viewer reports a message', shows(viewer, '举报已提交'));
  await link(admin, '内容审核').click();
  const report = admin.getByRole('listitem').filter({ hasText: `${RUN} 广告` });
  await check('admin sees the report', report.getByText(STREAMER).waitFor());
  await picture(admin, 'users-moderation');
  await button(report, '已处理').click();
  await check('a settled report leaves the list', gone(report));
  const words = admin.getByLabel('屏蔽词', { exact: true });
  await words.fill(`${await words.inputValue()}\n${WORD}`);
  await button(admin, '保存').click();
  await check('admin blocks a word', shows(admin, '屏蔽词已保存'));
  await say(viewer, `a ${WORD.toUpperCase().split('').join(' ')} b`);
  await check('a blocked word is refused', shows(viewer, '内容包含屏蔽词'));
  await link(admin, '用户').click();

  await manage(`禁言 ${VIEWER}`);
  await streamer.getByLabel(`解除禁言 ${VIEWER}`).waitFor();
  await say(viewer, '还能说吗');
  await check('muted viewer cannot write', shows(viewer, '你在这个房间被禁言了'));
  await picture(streamer, 'users-studio-chat');
  await manage('删除消息');
  await check('deleted message disappears for the viewer', gone(viewer.getByText('主播好', { exact: true })));

  const lockedRoom = await streamer.goto(`${SITE}/studio`).then(() => createRoom(streamer, LOCKED));
  const protect = async (access, password) => {
    await streamer.goto(`${SITE}/studio`);
    await button(streamer, `编辑 ${LOCKED}`).click();
    await streamer.getByRole('combobox', { name: '访问权限' }).click();
    await streamer.getByRole('option', { name: access }).click();
    if (password) await streamer.getByLabel('房间密码', { exact: true }).fill(password);
    await button(streamer, '保存').click();
    await gone(streamer.getByRole('dialog'));
  };
  const enter = async password => { await viewer.getByLabel('房间密码', { exact: true }).fill(password); await button(viewer, '进入').click(); };
  const cards = text => viewer.getByRole('list', { name: '房间', exact: true }).getByRole('listitem').filter({ hasText: text });
  const listed = async () => { await viewer.goto(SITE); await cards(RUN).first().waitFor(); return cards(LOCKED); };
  await protect('密码', 'rain');
  await viewer.goto(`${SITE}/rooms/${lockedRoom}`);
  await check('a room asks for its password', shows(viewer, '这个房间需要密码'));
  await picture(viewer, 'users-room-password');
  await enter('snow');
  await check('a wrong room password is refused', shows(viewer, '房间密码不正确'));
  await enter('rain');
  await check('the right password opens the room', shows(viewer, '还没有开播'));
  await viewer.reload();
  await check('the room stays open after a reload', shows(viewer, '还没有开播'));
  await protect('私密');
  await check('a room that becomes private closes at once', shows(viewer, '只有受邀的用户可以进入'));
  await check('a private room is missing in the list', listed().then(gone));
  await button(streamer, `邀请 ${LOCKED}`).click();
  await streamer.getByLabel('用户名').fill(VIEWER);
  await button(streamer, '邀请').click();
  await button(streamer, `取消邀请 ${VIEWER}`).waitFor();
  await picture(streamer, 'users-invitations');
  await check('an invited viewer sees the private room', listed().then(room => room.getByRole('img', { name: '私密房间' }).waitFor()));
  await viewer.goto(`${SITE}/rooms/${lockedRoom}`);
  await check('an invited viewer enters', shows(viewer, '还没有开播'));
  await button(streamer, `取消邀请 ${VIEWER}`).click();
  await check('the room closes without the invitation', shows(viewer, '只有受邀的用户可以进入'));
  await check('the list hides the room again', listed().then(gone));
  await call(streamer, 'DELETE', `/rooms/${lockedRoom}`);
  await streamer.goto(`${SITE}/studio/${room}`);

  await viewer.goto(`${SITE}/studio/${room}`);
  await check('viewer cannot open the studio', shows(viewer, '没有权限'));

  await button(viewer, '我的账号').click();
  await viewer.getByRole('menuitem', { name: '修改密码' }).click();
  await viewer.getByLabel('当前密码').fill(PASSWORD);
  await viewer.getByLabel('新密码').fill(`${PASSWORD} 2`);
  await button(viewer, '保存').click();
  await check('viewer changes the password', shows(viewer, '密码已修改'));

  await button(admin, `编辑 ${VIEWER}`).click();
  await admin.getByRole('combobox').click();
  await admin.getByRole('option', { name: '主播' }).click();
  await button(admin, '保存').click();
  await gone(admin.getByRole('dialog'));
  await viewer.reload();
  await check('new role works in the same session', shows(viewer, '这是别人的房间'));

  await button(streamer, '摄像头').click();
  await check('streamer is live', shows(streamer, '观众正在看你的直播', 25));
  await link(admin, '房间管理').click();
  await check('admin sees the room with its owner', row(admin, RUN).filter({ hasText: STREAMER }).getByText('直播中').waitFor());
  await picture(admin, 'users-live');
  await button(admin, `停播 ${RUN}`).click();
  await confirm(admin, '停播');
  await check('streamer learns that an admin stopped it', shows(streamer, '被管理员停止了'));

  await button(streamer, '开始直播').click();
  await button(streamer, '结束直播').waitFor();
  await viewer.goto(`${SITE}/rooms/${room}`);
  await shows(viewer, '主播正在准备');
  await link(admin, '用户').click();
  await button(admin, `封禁 ${STREAMER}`).click();
  await confirm(admin, '封禁');
  await check('ban ends the broadcast', shows(viewer, '直播已结束'));
  await check('banned user is signed out', streamer.getByLabel('用户名').waitFor());
  await fillSignIn(streamer, STREAMER, PASSWORD);
  await check('banned user cannot sign in', shows(streamer, '这个账号已被封禁'));
  await picture(admin, 'users-banned');
  await button(admin, `解封 ${STREAMER}`).click();
  await button(admin, `封禁 ${STREAMER}`).waitFor();
  await fillSignIn(streamer, STREAMER, PASSWORD);
  await check('sign-in works after the ban', button(streamer, '我的账号').waitFor());
  await button(admin, `删除 ${STREAMER}`).click();
  await confirm(admin, '删除');
  await check('deleted user is signed out', streamer.getByLabel('用户名').waitFor());
  await link(admin, '操作记录').click();
  await check('user changes are recorded', row(admin, '删除用户').filter({ hasText: STREAMER }).waitFor());
  await picture(admin, 'users-audit');
}
catch (e) { console.log('stopped:', e.message.split('\n')[0]); process.exitCode = 1; }

// Removes only what this run created
for (const user of await call(admin, 'GET', '/users')) if (user.username.startsWith(RUN)) await call(admin, 'DELETE', `/users/${user.id}`);
for (const room of await call(admin, 'GET', '/rooms?scope=all')) {
  if (!room.name.startsWith(RUN)) continue;
  await call(admin, 'DELETE', `/rooms/${room.id}/broadcast`).catch(() => {});
  await call(admin, 'DELETE', `/rooms/${room.id}`);
}
const { words: blocked } = await call(admin, 'GET', '/blocked-words');
if (blocked.includes(WORD)) await call(admin, 'PUT', '/blocked-words', { words: blocked.filter(word => word !== WORD) });
await call(admin, 'DELETE', '/session');
process.exit();
