// Shared by the checks that drive the web app in Chrome.
import { chromium } from 'playwright-core';

export const { SITE, LIVEC_ADMIN_USERNAME: ADMIN, LIVEC_ADMIN_PASSWORD: ADMIN_PASSWORD } = process.env;
const started = Date.now(), run = process.argv[1].split('/').pop().replace('.mjs', '');
const browser = await chromium.connectOverCDP('http://127.0.0.1:9222');
const shared = browser.contexts()[0], pages = {};

/** Opens a page, in a browser profile of its own when `isolated`, optionally with settings such as `userAgent`. */
export async function open(who, isolated = false, settings = {}) {
  const page = await (isolated ? await browser.newContext({ locale: 'zh-CN', ignoreHTTPSErrors: !!process.env.OWN_CERTIFICATE, ...settings }) : shared).newPage();
  pages[who] = page;
  page.setDefaultTimeout(15000);
  page.on('pageerror', e => console.log(`page error (${who}):`, e.message));
  page.on('console', m => m.type() === 'error' && console.log(`console (${who}):`, m.text().slice(0, 200)));
  return page;
}

export async function check(name, promise) {
  const error = await promise.then(() => null, e => e);
  console.log(error ? 'FAIL' : 'PASS', name, `[${((Date.now() - started) / 1000).toFixed(0)} s]`);
  if (!error) return;
  console.log(error.message.split('\n')[0]);
  for (const [who, page] of Object.entries(pages)) await picture(page, `${run}-fail-${who}`).catch(() => {});
  throw new Error(name);
}
// Chrome may never finish a screenshot of a tab behind another one
export const picture = async (page, name) => { await page.bringToFront(); await page.screenshot({ path: `/out/${name}.png`, timeout: 5000 }); };
export const button = (page, name) => page.getByRole('button', { name, exact: true });
export const link = (page, name) => page.getByRole('navigation').getByRole('link', { name });
export const row = (page, text) => page.getByRole('row').filter({ hasText: text });
export const confirm = (page, name) => page.getByRole('alertdialog').getByRole('button', { name }).click();
export const shows = (page, text, seconds = 15) => page.getByText(text).first().waitFor({ timeout: seconds * 1000 });
export const gone = locator => locator.waitFor({ state: 'detached' });
export const say = async (page, text) => { await page.getByLabel('消息', { exact: true }).fill(text); await button(page, '发送').click(); };
export const plays = page => page.waitForFunction(() => { const v = document.querySelector('video'); return v?.videoWidth > 0 && v.currentTime > 1; });

/** Sends a request to the service with the page's session. */
export const call = (page, method, path, body) => page.evaluate(async ([method, path, body]) => {
  const response = await fetch(`/api${path}`, { method, headers: { 'Content-Type': 'application/json' }, body: body && JSON.stringify(body) });
  const text = await response.text();
  if (!response.ok) throw new Error(`${method} ${path}: ${response.status} ${text}`);
  return text && JSON.parse(text);
}, [method, path, body]);

export async function fillSignIn(page, username, password) {
  await page.getByLabel('用户名').fill(username);
  await page.getByLabel('密码', { exact: true }).fill(password);
  await button(page, '登录').click();
}
export async function signIn(page, path, username = ADMIN, password = ADMIN_PASSWORD) {
  await page.goto(SITE + path);
  // Rooms are open to guests
  if (path.startsWith('/rooms/')) await page.getByRole('link', { name: '登录', exact: true }).click();
  await fillSignIn(page, username, password);
  // Phones have the account button in a menu
  await gone(page.getByLabel('用户名'));
}
/** Creates a room on the open studio page and returns its id. */
export async function createRoom(page, name, mode) {
  await button(page, '新建房间').click();
  await page.getByLabel('房间名称').fill(name);
  if (mode) {
    await page.getByRole('combobox', { name: '直播模式' }).click();
    await page.getByRole('option', { name: mode }).click();
  }
  await button(page, '创建').click();
  await page.waitForURL(/studio\/[0-9a-f-]{36}$/);
  return page.url().split('/').pop();
}
