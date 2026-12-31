import type { Devices, Facing } from '@/features/effects/devices'
import {
  openCamera,
  openDevices,
  openMicrophone,
} from '@/features/effects/devices'
import type { Effects, Outputs } from '@/features/effects/start-effects'
import { startEffects } from '@/features/effects/start-effects'

export type Source = 'camera' | 'screen'

/** Open devices. */
export interface Capture {
  source: Source
  /** The camera or the screen itself, so its end can be noticed. */
  picture: MediaStreamTrack
  /** What gets effects. */
  devices: Devices
  screenSound?: MediaStreamTrack
  /** What the audience misses. */
  notice?: string
  /** Closes all devices. */
  release: () => void
}

/** Larger screens are scaled down, because the bitrate is too low for them. */
const SCREEN = {
  width: { max: 1920 },
  height: { max: 1080 },
  frameRate: { max: 30 },
}

export async function captureCamera(facing: Facing): Promise<Capture> {
  const devices = await openDevices(facing)
  const capture: Capture = {
    source: 'camera',
    picture: devices.camera,
    devices,
    notice: devices.microphone ? undefined : '没有找到麦克风，观众听不到声音。',
    release() {
      capture.picture.stop()
      devices.microphone?.stop()
    },
  }
  return capture
}

export async function captureScreen(): Promise<Capture> {
  // First, because browsers allow it only right after a click
  const screen = await navigator.mediaDevices.getDisplayMedia({
    video: SCREEN,
    audio: true,
  })
  const picture = screen.getVideoTracks()[0]!
  // Players over FLV stop again and again when a screen stands still and sends one picture per second. Not every browser can do more
  await picture
    .applyConstraints({ ...SCREEN, frameRate: { ...SCREEN.frameRate, min: 5 } })
    .catch(() => {})
  const devices = await openMicrophone()
  const screenSound = screen.getAudioTracks()[0]
  return {
    source: 'screen',
    picture,
    devices,
    screenSound,
    notice: missingSound(!!screenSound, !!devices.microphone),
    release() {
      for (const track of screen.getTracks()) track.stop()
      devices.microphone?.stop()
    },
  }
}

function missingSound(hasScreenSound: boolean, hasMicrophone: boolean) {
  if (!hasScreenSound && !hasMicrophone)
    return '没有麦克风和屏幕的声音，观众听不到声音。'
  if (!hasMicrophone) return '没有麦克风，观众只能听到屏幕的声音。'
  if (!hasScreenSound)
    return '观众听不到屏幕的声音。需要的话，请重新共享，并在选择窗口时打开音频共享。'
}

/** WHIP carries one sound. */
function mixSounds(screen: MediaStreamTrack, microphone: MediaStreamTrack) {
  const context = new AudioContext()
  const output = context.createMediaStreamDestination()
  const add = (sound: MediaStreamTrack) => {
    const source = context.createMediaStreamSource(new MediaStream([sound]))
    source.connect(output)
    return source
  }
  add(screen)
  let voice = { track: microphone, source: add(microphone) }
  return {
    track: output.stream.getAudioTracks()[0]!,
    setMicrophone(track: MediaStreamTrack) {
      if (track === voice.track) return
      const former = voice.source
      voice = { track, source: add(track) }
      former.disconnect()
    },
    close: () => void context.close(),
  }
}

/** Puts a track in the place of the one of its kind. */
function put(stream: MediaStream, track: MediaStreamTrack | undefined) {
  if (!track) return
  stream.addTrack(track)
  for (const other of stream.getTracks())
    if (other.kind === track.kind && other !== track) stream.removeTrack(other)
}

/**
 * Makes what the audience gets: one picture and at most one sound. The stream has them once the first ones with effects are there,
 * and always the current ones when `onChange` is called. Ends with the signal.
 */
export async function produce(
  { picture, devices, screenSound }: Capture,
  signal: AbortSignal,
  onConsentNeeded: (proceed: () => void) => void,
  onChange: (outputs: Outputs) => void,
): Promise<{ stream: MediaStream; effects: Effects }> {
  const stream = new MediaStream()
  let mix: ReturnType<typeof mixSounds> | undefined
  function update(outputs: Outputs) {
    put(stream, outputs.picture?.track ?? picture)
    if (mix) mix.setMicrophone(outputs.sound!)
    put(stream, mix?.track ?? outputs.sound ?? screenSound)
  }
  const effects = await startEffects(
    devices,
    signal,
    onConsentNeeded,
    (outputs) => {
      update(outputs)
      onChange(outputs)
    },
  )
  const { sound } = effects.outputs
  if (screenSound && sound) {
    mix = mixSounds(screenSound, sound)
    signal.addEventListener('abort', mix.close)
  }
  update(effects.outputs)
  return { stream, effects }
}

/**
 * Changes to the other camera and tells which one is open now: still the old one when the other does
 * not open. Rejects when neither opens.
 */
export async function switchCamera(
  capture: Capture,
  effects: Effects,
  facing: Facing,
): Promise<Facing> {
  // Phones often allow only one open camera
  capture.picture.stop()
  await effects.releaseCamera()
  const open = async (facingMode: ConstrainDOMString) => {
    capture.picture = await openCamera(facingMode)
    effects.setCamera(capture.picture)
  }
  const other = facing === 'user' ? 'environment' : 'user'
  try {
    await open({ exact: other })
    return other
  } catch {
    await open(facing)
    return facing
  }
}
