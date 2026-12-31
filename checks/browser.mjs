// Shared by the checks that drive the web app in Chrome.
import { chromium } from 'playwright-core';

export const { SITE, LIVEC_ADMIN_USERNAME: ADMIN, LIVEC_ADMIN_PASSWORD: ADMIN_PASSWORD } = process.env;
const started = Date.now(), run = process.argv[1].split('/').pop().replace('.mjs', '');
export const connect = port => chromium.connectOverCDP(`http://127.0.0.1:${port}`);
const browser = await connect(9222);
const shared = browser.contexts()[0], pages = {};

// Addresses in messages can hold tokens that are still valid
const hidden = text => text.replace(/(token=)[^&\s'"]+/g, '$1...');

/** Opens a page, in a browser profile of its own when `isolated`, optionally with settings such as `userAgent`, and in another Chrome. */
export async function open(who, isolated = false, settings = {}, chrome = browser) {
  const page = await (isolated ? await chrome.newContext({ locale: 'zh-CN', ignoreHTTPSErrors: !!process.env.OWN_CERTIFICATE, ...settings }) : shared).newPage();
  pages[who] = page;
  page.setDefaultTimeout(15000);
  page.on('pageerror', e => console.log(`page error (${who}):`, hidden(e.message)));
  page.on('console', m => m.type() === 'error' && console.log(`console (${who}):`, hidden(m.text()).slice(0, 200)));
  return page;
}

export async function check(name, promise) {
  const error = await promise.then(() => null, e => e);
  console.log(error ? 'FAIL' : 'PASS', name, `[${((Date.now() - started) / 1000).toFixed(0)} s]`);
  if (!error) return;
  console.log(hidden(error.message).split('\n')[0]);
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

/** For `addInitScript`: the camera shows the wall clock. 16 cells in the top row hold the milliseconds modulo 65536, lowest bit first. */
export const showClock = () => {
  window.voices = [];
  navigator.mediaDevices.getUserMedia = async ({ video, audio }) => {
    const tracks = [];
    if (video) {
      const canvas = Object.assign(document.createElement('canvas'), { width: 1280, height: 720 }), g = canvas.getContext('2d');
      setInterval(() => {
        const now = Date.now();
        g.fillStyle = '#246'; g.fillRect(0, 0, 1280, 720);
        for (let i = 0; i < 16; i++) { g.fillStyle = Math.floor(now / 2 ** i) % 2 ? '#fff' : '#000'; g.fillRect(i * 80, 0, 80, 60); }
      }, 33);
      tracks.push(...canvas.captureStream(30).getTracks());
    }
    if (audio) {
      const context = new AudioContext(), tone = context.createOscillator(), voice = context.createGain(), out = context.createMediaStreamDestination();
      tone.connect(voice).connect(out); tone.start();
      window.voices.push(voice);
      tracks.push(...out.stream.getTracks());
    }
    return new MediaStream(tracks);
  };
};
/** Milliseconds from such a camera to this video. The median of 15 readings, because compression can blur a cell. The picture may seem slightly ahead, and the clock starts again every 65 s. */
export const delay = async (page, video = page.locator('video').first()) => {
  await page.bringToFront();
  return video.evaluate(async video => {
    const readings = [];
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
  // Rooms and meetings are open to guests
  if (/^\/(rooms|meetings)\/./.test(path)) await page.getByRole('link', { name: '登录', exact: true }).click();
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
