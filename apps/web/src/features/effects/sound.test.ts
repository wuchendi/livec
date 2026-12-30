import { beforeEach, expect, it, vi } from 'vitest'
import {
  FakeAudioContext,
  FakeAudioNode,
  FakeStream,
  FakeTrack,
} from '@/test/media'
import type { SoundSettings } from './settings'
import { DEFAULTS } from './settings'
import { microphoneConstraints, startSound } from './sound'

const PLAIN = DEFAULTS.sound
const LOUD = { ...PLAIN, volume: 1.5 }

class Filter extends FakeAudioNode {}
class Compressor extends FakeAudioNode {}
class Gain extends FakeAudioNode {}
class Source extends FakeAudioNode {}
class Destination extends FakeAudioNode {
  stream = new FakeStream([new FakeTrack('audio')])
}

const getUserMedia =
  vi.fn<(constraints: MediaStreamConstraints) => Promise<FakeStream>>()
const microphone = (noiseSuppression = true) =>
  new FakeTrack('audio', { deviceId: 'm1', noiseSuppression })
const onChange = vi.fn()

const start = (track: FakeTrack, settings: SoundSettings) =>
  startSound(track as unknown as MediaStreamTrack, settings, onChange)
const context = () => FakeAudioContext.last!
const nodes = (type: typeof FakeAudioNode) =>
  context().nodes.filter((node) => node instanceof type)
const lastSource = () =>
  (nodes(Source).at(-1)!.options.mediaStream as FakeStream).getTracks()[0]
/** The nodes behind `node`, by the first connection. */
const path = (node: FakeAudioNode): FakeAudioNode[] =>
  node.outputs[0] ? [node, ...path(node.outputs[0])] : [node]

beforeEach(() => {
  getUserMedia.mockReset()
  onChange.mockReset()
  FakeAudioContext.last = undefined
  FakeAudioContext.next = 'running'
  vi.stubGlobal('MediaStream', FakeStream)
  vi.stubGlobal('AudioContext', FakeAudioContext)
  vi.stubGlobal('BiquadFilterNode', Filter)
  vi.stubGlobal('DynamicsCompressorNode', Compressor)
  vi.stubGlobal('GainNode', Gain)
  vi.stubGlobal('MediaStreamAudioSourceNode', Source)
  vi.stubGlobal('MediaStreamAudioDestinationNode', Destination)
  vi.stubGlobal('navigator', { mediaDevices: { getUserMedia } })
})

it('asks the browser for noise suppression and always for echo cancellation', () => {
  expect(microphoneConstraints({ ...PLAIN, denoise: false })).toEqual({
    echoCancellation: true,
    noiseSuppression: false,
  })
})

it('gives the microphone itself while nothing changes it', async () => {
  const input = microphone()
  const sound = await start(input, PLAIN)
  expect(sound.track).toBe(input)
  expect(context()).toBeUndefined()
  sound.stop()
  expect(input.isStopped).toBe(false)
})

it('filters the voice, sets the volume and limits', async () => {
  await start(microphone(), { ...LOUD, enhance: true })
  const [plain, voice] = nodes(Source)[0]!.outputs
  expect(plain!.gain.value).toBe(0)
  const enhanced = path(voice!)
  expect(enhanced.map((node) => node.constructor)).toEqual([
    Filter,
    Filter,
    Filter,
    Compressor,
    Gain,
    Gain,
    Compressor,
    Gain,
    Destination,
  ])
  expect(enhanced.slice(0, 3).map((n) => n.options.frequency)).toEqual([
    90, 250, 3200,
  ])
  expect(enhanced[4]!.gain.value).toBe(1)
  expect(enhanced[5]!.gain.value).toBe(1.5)
})

it('changes a running chain without a new track, and closes it when unused', async () => {
  const input = microphone()
  const sound = await start(input, LOUD)
  const { track } = sound
  expect(track).not.toBe(input)
  sound.change({ ...PLAIN, enhance: true, volume: 0 })
  expect(nodes(Gain).map((node) => node.gain.value)).toEqual([
    0,
    1,
    0,
    expect.closeTo(0.82, 2),
  ])
  expect(sound.track).toBe(track)
  expect(onChange).not.toHaveBeenCalled()
  await vi.waitFor(() => {
    sound.change(PLAIN)
    expect(onChange).toHaveBeenCalledExactlyOnceWith(input)
  })
  expect(sound.track).toBe(input)
  expect(context().state).toBe('closed')
})

it('keeps the output muted when the track changes', async () => {
  const input = microphone()
  const sound = await start(input, PLAIN)
  sound.track.enabled = false
  sound.change(LOUD)
  await vi.waitFor(() => expect(onChange).toHaveBeenCalledTimes(1))
  expect(sound.track.enabled).toBe(false)
  expect(input.enabled).toBe(true)
  sound.change(PLAIN)
  await vi.waitFor(() => expect(sound.track).toBe(input))
  expect(input.enabled).toBe(false)
})

it('gives the microphone while the audio context does not run', async () => {
  vi.useFakeTimers()
  FakeAudioContext.next = 'suspended'
  const input = microphone()
  const starting = start(input, LOUD)
  await vi.advanceTimersByTimeAsync(1000)
  const sound = await starting
  expect(sound.track).toBe(input)
  context().become('running')
  expect(sound.track).not.toBe(input)
  context().become('suspended')
  expect(sound.track).toBe(input)
  expect(onChange).toHaveBeenCalledTimes(2)
})

it('gives the microphone when the graph fails', async () => {
  vi.stubGlobal(
    'BiquadFilterNode',
    class {
      constructor() {
        throw new Error('broken')
      }
    },
  )
  const input = microphone()
  expect((await start(input, LOUD)).track).toBe(input)
  expect(context().state).toBe('closed')
  vi.stubGlobal('AudioContext', undefined)
  expect((await start(input, LOUD)).track).toBe(input)
})

it('is silent at volume 0 without a running audio context', async () => {
  vi.useFakeTimers()
  FakeAudioContext.next = 'suspended'
  const input = microphone()
  const starting = start(input, { ...PLAIN, volume: 0 })
  await vi.advanceTimersByTimeAsync(1000)
  const sound = await starting
  const silence = sound.track as unknown as FakeTrack
  expect(silence).not.toBe(input)
  expect(silence.isSilent()).toBe(true)
  // Receivers would lose the sound of a stopped track
  expect(silence.isStopped).toBe(false)
  expect(silence.enabled).toBe(true)
  expect(input.isSilent()).toBe(false)
  sound.change({ ...PLAIN, volume: 0.5 })
  expect(sound.track).toBe(input)
  sound.change({ ...PLAIN, volume: 0 })
  await vi.waitFor(() => expect(sound.track).toBe(silence))
  // Unmuting stays silent, and muting carries over
  sound.track.enabled = true
  expect(silence.isSilent()).toBe(true)
  sound.track.enabled = false
  sound.change(PLAIN)
  await vi.waitFor(() => expect(sound.track).toBe(input))
  expect(input.enabled).toBe(false)
  sound.stop()
  expect(silence.isStopped).toBe(true)
})

it('is silent at volume 0 when the graph fails', async () => {
  vi.stubGlobal('AudioContext', undefined)
  const input = microphone()
  const sound = await start(input, { ...PLAIN, volume: 0 })
  expect((sound.track as unknown as FakeTrack).isSilent()).toBe(true)
  sound.change(LOUD)
  await vi.waitFor(() => expect(sound.track).toBe(input))
  sound.change({ ...PLAIN, volume: 0 })
  await vi.waitFor(() => expect(sound.track).not.toBe(input))
})

it('keeps the microphone when the browser follows the noise suppression', async () => {
  const input = microphone()
  input.applyConstraints = async ({ noiseSuppression }) => {
    input.getSettings = () => ({
      noiseSuppression: noiseSuppression as boolean,
    })
  }
  const sound = await start(input, PLAIN)
  sound.change({ ...PLAIN, denoise: false })
  await vi.waitFor(() =>
    expect(input.getSettings().noiseSuppression).toBe(false),
  )
  expect(getUserMedia).not.toHaveBeenCalled()
  expect(sound.track).toBe(input)
})

it('opens the device again when the browser does not follow', async () => {
  const input = microphone()
  const second = microphone(false)
  const third = microphone(true)
  getUserMedia
    .mockResolvedValueOnce(new FakeStream([second]))
    .mockResolvedValueOnce(new FakeStream([third]))
  const sound = await start(input, LOUD)
  const { track } = sound
  sound.change({ ...LOUD, denoise: false })
  await vi.waitFor(() => expect(lastSource()).toBe(second))
  expect(getUserMedia).toHaveBeenCalledWith({
    audio: {
      deviceId: { exact: 'm1' },
      echoCancellation: true,
      noiseSuppression: { exact: false },
    },
  })
  sound.change(LOUD)
  await vi.waitFor(() => expect(lastSource()).toBe(third))
  expect(sound.track).toBe(track)
  expect(second.isStopped).toBe(true)
  sound.stop()
  expect(third.isStopped).toBe(true)
  expect(input.isStopped).toBe(false)
  expect((track as unknown as FakeTrack).isStopped).toBe(true)
})

it('goes on when the device does not open again', async () => {
  getUserMedia.mockRejectedValue(new DOMException('', 'NotReadableError'))
  const input = microphone()
  const sound = await start(input, PLAIN)
  sound.change({ ...LOUD, denoise: false })
  await vi.waitFor(() => expect(sound.track).not.toBe(input))
  expect(lastSource()).toBe(input)
})

it('closes a microphone that opens after the stop', async () => {
  const late = microphone(false)
  let open = (_: FakeStream) => {}
  getUserMedia.mockReturnValue(new Promise((resolve) => (open = resolve)))
  const sound = await start(microphone(), PLAIN)
  sound.change({ ...PLAIN, denoise: false })
  await vi.waitFor(() => expect(getUserMedia).toHaveBeenCalled())
  sound.stop()
  open(new FakeStream([late]))
  await vi.waitFor(() => expect(late.isStopped).toBe(true))
  expect(onChange).not.toHaveBeenCalled()
})
