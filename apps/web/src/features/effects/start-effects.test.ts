import { act, renderHook } from '@testing-library/react'
import { toast } from 'sonner'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import {
  FakeAudioContext,
  FakeAudioNode,
  FakePicture,
  FakeStream,
  FakeTrack,
} from '@/test/media'
import { startPicture } from './picture'
import type { Settings } from './settings'
import { DEFAULTS } from './settings'
import type { Outputs } from './start-effects'
import { startEffects } from './start-effects'
import { useSettings } from './storage'

vi.mock('./picture')

const asTrack = (track: FakeTrack) => track as unknown as MediaStreamTrack
const camera = asTrack(new FakeTrack('video'))
const microphone = asTrack(new FakeTrack('audio'))
const drawn = asTrack(new FakeTrack('video'))
const onChange = vi.fn<(outputs: Outputs) => void>()
const LOUD = { ...DEFAULTS.sound, volume: 2 }
const WARM: Settings = {
  ...DEFAULTS,
  picture: { ...DEFAULTS.picture, filter: 'warm' },
}
let session: AbortController

function choose(settings: Settings) {
  const { result } = renderHook(() => useSettings())
  act(() => result.current[1](settings))
}
const start = (some: Partial<Parameters<typeof startEffects>[0]> = {}) =>
  startEffects(
    { camera, microphone, sound: DEFAULTS.sound, ...some },
    session.signal,
    onChange,
  )

beforeEach(() => {
  session = new AbortController()
  onChange.mockReset()
  FakePicture.last = undefined
  FakeAudioContext.last = undefined
  vi.mocked(startPicture).mockImplementation(FakePicture.start)
  vi.stubGlobal('MediaStream', FakeStream)
  vi.stubGlobal('AudioContext', FakeAudioContext)
  for (const name of [
    'BiquadFilterNode',
    'DynamicsCompressorNode',
    'GainNode',
    'MediaStreamAudioSourceNode',
  ])
    vi.stubGlobal(name, FakeAudioNode)
  vi.stubGlobal(
    'MediaStreamAudioDestinationNode',
    class extends FakeAudioNode {
      stream = new FakeStream([new FakeTrack('audio')])
    },
  )
  choose(DEFAULTS)
})

afterEach(() => session.abort())

it('gives the plain devices without effects', async () => {
  const { outputs } = await start()
  expect(outputs).toEqual({
    picture: { track: camera, state: 'plain' },
    sound: microphone,
  })
  expect(FakeAudioContext.last).toBeUndefined()
})

it('follows the stored settings, each part only when it changed', async () => {
  const effects = await start()
  choose({ ...DEFAULTS, sound: LOUD })
  await vi.waitFor(() => expect(onChange).toHaveBeenCalledTimes(1))
  expect(effects.outputs.sound).not.toBe(microphone)
  expect(FakePicture.last!.settings).toHaveLength(1)
  choose({ ...WARM, sound: LOUD })
  expect(FakePicture.last!.settings.at(-1)).toBe(WARM.picture)
  session.abort()
  expect(FakeAudioContext.last!.state).toBe('closed')
  expect(FakePicture.last!.isStopped).toBe(true)
  choose(DEFAULTS)
  expect(FakePicture.last!.settings).toHaveLength(2)
})

it('applies what was chosen while the first picture was prepared', async () => {
  choose(WARM)
  const starting = start()
  await vi.waitFor(() => expect(FakePicture.last).toBeDefined())
  const next = { ...WARM.picture, smooth: 1 }
  choose({ ...WARM, picture: next })
  expect(FakePicture.last!.settings).toHaveLength(1)
  FakePicture.last!.show(drawn, 'full')
  await starting
  expect(FakePicture.last!.settings.at(-1)).toBe(next)
})

it('releases everything when it stops before the first picture', async () => {
  choose({ ...WARM, sound: LOUD })
  const starting = start({ sound: LOUD })
  await vi.waitFor(() => expect(FakeAudioContext.last).toBeDefined())
  session.abort()
  await expect(starting).rejects.toBe(session.signal.reason)
  expect(FakePicture.last!.isStopped).toBe(true)
  await vi.waitFor(() => expect(FakeAudioContext.last!.state).toBe('closed'))
  expect(onChange).not.toHaveBeenCalled()
})

it('starts nothing when it was stopped at once', async () => {
  const starting = start()
  session.abort()
  await expect(starting).rejects.toBe(session.signal.reason)
  expect(FakePicture.last).toBeUndefined()
})

it('says once when effects become simpler or stop', async () => {
  const warning = vi.spyOn(toast, 'warning')
  choose(WARM)
  const starting = start()
  await vi.waitFor(() => expect(FakePicture.last).toBeDefined())
  const picture = FakePicture.last!
  picture.show(drawn, 'full')
  await starting
  expect(warning).not.toHaveBeenCalled()
  picture.show(drawn, 'reduced')
  picture.show(drawn, 'reduced')
  picture.show(camera, 'failed')
  expect(warning.mock.calls).toEqual([
    ['设备速度不够，特效已简化'],
    ['特效已停止，现在是摄像头的原始画面'],
  ])
})
