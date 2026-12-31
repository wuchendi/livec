import { expect, it } from 'vitest'
import {
  fileName,
  formatClock,
  formatCountdown,
  formatSpan,
  formatTime,
  parseDuration,
  toLocalInput,
} from './format'

it.each([
  ['0:05', 5000],
  ['1:05', 65_000],
  ['1：02：05', 3_725_000],
  ['75:00', 4_500_000],
])('reads %s', (text, ms) => expect(parseDuration(text)).toBe(ms))

it('names files without what file systems refuse', () => {
  const ms = new Date(2026, 11, 30, 20, 15).getTime()
  expect(fileName('晚间: a/b', ms)).toBe('晚间_ a_b 2026-12-30 20-15.mp4')
})

it.each([
  [1, '00:00:01'],
  [59_000, '00:00:59'],
  [3_600_000, '01:00:00'],
  [86_399_500, '1 天 00:00:00'],
  [2 * 86_400_000 + 11_045_000, '2 天 03:04:05'],
])('counts %i ms down', (ms, text) => expect(formatCountdown(ms)).toBe(text))

it.each([
  [0, '0 分钟'],
  [59_999, '不到 1 分钟'],
  [60_000, '1 分钟'],
  [3_600_000, '1 小时 0 分'],
  [90 * 3_600_000 + 125_000, '90 小时 2 分'],
])('writes a time of %i ms', (ms, text) => expect(formatSpan(ms)).toBe(text))

it('writes local times', () => {
  const ms = new Date(2026, 11, 30, 0, 5).getTime()
  expect(formatTime(ms)).toMatch(/^12\/30.*周三.*00:05$/)
  expect(formatClock(ms)).toBe('00:05')
  expect(toLocalInput(ms)).toBe('2026-12-30T00:05')
  expect(new Date(toLocalInput(ms)).getTime()).toBe(ms)
})
