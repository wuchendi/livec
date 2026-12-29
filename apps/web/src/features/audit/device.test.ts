import { expect, test } from 'vitest'
import { deviceText } from './device'

const WEBKIT = 'AppleWebKit/537.36 (KHTML, like Gecko)'

test.each([
  [
    `Mozilla/5.0 (Windows NT 10.0; Win64; x64) ${WEBKIT} Chrome/158.0.0.0 Safari/537.36`,
    'Chrome 158 · Windows',
  ],
  [
    `Mozilla/5.0 (Windows NT 10.0; Win64; x64) ${WEBKIT} Chrome/158.0.0.0 Safari/537.36 Edg/158.0.0.0`,
    'Edge 158 · Windows',
  ],
  [
    'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15',
    'Safari 26 · macOS',
  ],
  [
    'Mozilla/5.0 (iPhone; CPU iPhone OS 26_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Mobile/15E148 MicroMessenger/8.0.60',
    '微信 8 · iPhone',
  ],
  [
    `Mozilla/5.0 (Linux; Android 16; K) ${WEBKIT} Chrome/158.0.0.0 Mobile Safari/537.36`,
    'Chrome 158 · Android',
  ],
  ['curl/8.17.0', 'curl/8.17.0'],
])('names %s', (userAgent, expected) => {
  expect(deviceText(userAgent)).toBe(expected)
})
