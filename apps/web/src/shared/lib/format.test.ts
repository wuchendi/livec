import { expect, it } from 'vitest'
import { fileName, parseDuration } from './format'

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
