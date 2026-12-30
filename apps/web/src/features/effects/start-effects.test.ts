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
import type { PictureState } from './picture'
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
const onConsentNeeded = vi.fn<(proceed: () => void) => void>()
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
    onConsentNeeded,
    onChange,
  )

beforeEach(() => {
  session = new AbortController()
  onChange.mockReset()
  onConsentNeeded.mockReset()
  vi.restoreAllMocks()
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

const BLUR: Settings = {
  ...DEFAULTS,
  picture: { ...DEFAULTS.picture, background: 'blur' },
}
const ROOM_SHOWN = '背景特效已停止，现在画面里能看到你的房间'
const PLAIN_SHOWN = '特效已停止，现在是摄像头的原始画面'

/** Starts with an effect, up to its first picture. */
async function startWith(settings: Settings, state: PictureState) {
  const warning = vi.spyOn(toast, 'warning')
  choose(settings)
  const starting = start()
  await vi.waitFor(() => expect(FakePicture.last).toBeDefined())
  const picture = FakePicture.last!
  picture.show(state === 'failed' ? camera : drawn, state)
  return { starting, picture, warning }
}

it('asks before the first picture shows a room that should be hidden', async () => {
  const { starting, warning } = await startWith(BLUR, 'failed')
  const started = vi.fn()
  void starting.then(started)
  await vi.waitFor(() => expect(onConsentNeeded).toHaveBeenCalledTimes(1))
  expect(started).not.toHaveBeenCalled()
  onConsentNeeded.mock.lastCall![0]()
  const { outputs } = await starting
  expect(outputs).toMatchObject({
    picture: { track: camera, state: 'failed' },
    notice: ROOM_SHOWN,
  })
  // The question said it
  expect(warning).not.toHaveBeenCalled()
})

it('ends when it is stopped instead of the consent', async () => {
  const { starting, picture } = await startWith(BLUR, 'failed')
  await vi.waitFor(() => expect(onConsentNeeded).toHaveBeenCalled())
  session.abort()
  await expect(starting).rejects.toBe(session.signal.reason)
  expect(picture.isStopped).toBe(true)
})

it('starts with the plain camera when another effect fails, and says so', async () => {
  const { starting, warning } = await startWith(WARM, 'failed')
  expect((await starting).outputs.notice).toBe(PLAIN_SHOWN)
  expect(onConsentNeeded).not.toHaveBeenCalled()
  expect(warning.mock.calls).toEqual([[PLAIN_SHOWN]])
})

it.each([
  ['another effect', WARM, PLAIN_SHOWN],
  ['a background', BLUR, ROOM_SHOWN],
])(
  'goes on with the plain camera when %s fails later, and says so once',
  async (_, settings, text) => {
    const { starting, picture, warning } = await startWith(settings, 'full')
    await starting
    picture.show(drawn, 'reduced')
    picture.show(drawn, 'reduced')
    picture.show(camera, 'failed')
    expect(onConsentNeeded).not.toHaveBeenCalled()
    expect(onChange).toHaveBeenLastCalledWith({
      picture: { track: camera, state: 'failed' },
      sound: microphone,
      notice: text,
    })
    expect(warning.mock.calls).toEqual([['设备速度不够，特效已简化'], [text]])
  },
)

it('says that the room shows when a background is chosen after a failure', async () => {
  const { starting } = await startWith(WARM, 'failed')
  await starting
  choose(BLUR)
  expect(onChange.mock.lastCall![0].notice).toBe(ROOM_SHOWN)
})
