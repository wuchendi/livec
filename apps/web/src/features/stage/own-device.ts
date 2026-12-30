import type {
  LocalAudioTrack,
  LocalParticipant,
  LocalVideoTrack,
} from 'livekit-client'
import { toast } from 'sonner'
import type { Devices } from '@/features/effects/devices'
import { CAMERA_ENDED, openCamera } from '@/features/effects/devices'
import { microphoneConstraints } from '@/features/effects/sound'
import type { Outputs } from '@/features/effects/start-effects'
import { startEffects } from '@/features/effects/start-effects'
import { readSettings } from '@/features/effects/storage'
import { explain } from '@/shared/lib/explain'

type Kind = 'camera' | 'microphone'

/** The own camera or microphone. It is sent with effects while it is on, and closed while it is off. */
export interface OwnDevice {
  /** Also while it opens. */
  readonly isOn: boolean
  /** With effects; missing until the first ones are there. */
  readonly outputs?: Outputs
  /** Set while the person has to agree to show the room. */
  readonly proceed?: () => void
  /** Opens the device, or takes an open one. */
  start: (devices?: Devices) => Promise<void>
  /** Sends the outputs from now on. What cannot be sent is turned off, and the person is told. */
  publish: (me: LocalParticipant) => Promise<void>
  toggle: () => void
}

/** Enough for a place beside others. */
const SIZE = {
  width: { ideal: 1280 },
  height: { ideal: 720 },
  frameRate: { ideal: 30 },
}

async function open(kind: Kind): Promise<Devices> {
  const { sound } = readSettings()
  if (kind === 'camera') return { camera: await openCamera('user'), sound }
  const stream = await navigator.mediaDevices.getUserMedia({
    audio: microphoneConstraints(sound),
  })
  return { microphone: stream.getAudioTracks()[0], sound }
}

/** It is turned off for good when the signal aborts. */
export function createOwnDevice(
  livekit: typeof import('livekit-client'),
  kind: Kind,
  stage: AbortSignal,
  onChange: () => void,
): OwnDevice {
  const { LocalAudioTrack, LocalVideoTrack, Track, TrackEvent } = livekit
  let session: AbortController | undefined
  let outputs: Outputs | undefined
  let proceed: (() => void) | undefined
  let me: LocalParticipant | undefined
  /** Belongs to this module, so LiveKit never opens a device itself, which would show the room. */
  let track: LocalAudioTrack | LocalVideoTrack | undefined
  let sent: MediaStreamTrack | undefined
  let isSending = false

  const output = () =>
    kind === 'camera' ? outputs?.picture?.track : outputs?.sound

  function show(next: Outputs) {
    outputs = next
    proceed = undefined
    onChange()
  }

  async function start(devices?: Devices) {
    session = new AbortController()
    const { signal } = session
    onChange()
    try {
      const opened = devices ?? (await open(kind))
      const device = opened[kind]!
      // Turned off while the browser opened it
      if (signal.aborted) return device.stop()
      signal.addEventListener('abort', () => device.stop())
      device.addEventListener('ended', () => {
        if (!signal.aborted) lose()
      })
      if (kind === 'camera') await device.applyConstraints(SIZE).catch(() => {})
      const effects = await startEffects(
        opened,
        signal,
        (agree) => {
          proceed = agree
          onChange()
        },
        (next) => {
          show(next)
          void send()
        },
      )
      if (signal.aborted) return
      show(effects.outputs)
      await send()
    } catch (error) {
      // Turning it off meanwhile is no failure
      if (signal.aborted) return
      turnOff()
      throw error
    }
  }

  function turnOff() {
    session?.abort()
    session = outputs = proceed = undefined
    onChange()
    void send()
  }

  const turnOn = () => void start().catch(tell)

  function tell(error: unknown) {
    if (!stage.aborted) toast.error(explain(error))
  }

  /** A camera that was taken away stays off, because another one may show something else. */
  function lose() {
    turnOff()
    if (kind === 'camera') toast.error(CAMERA_ENDED)
    else turnOn()
  }

  /** Brings what the others get in line with the output, one step at a time. */
  async function send() {
    if (!me || isSending || stage.aborted) return
    isSending = true
    try {
      let next: MediaStreamTrack | undefined
      do {
        next = output()
        await put(next, me)
      } while (next !== output() && !stage.aborted)
      isSending = false
    } catch (error) {
      isSending = false
      turnOff()
      tell(error)
    }
  }

  async function put(next: MediaStreamTrack | undefined, me: LocalParticipant) {
    sent = next
    if (!next) {
      await track?.mute()
      return
    }
    if (!track) {
      track =
        kind === 'camera'
          ? new LocalVideoTrack(next)
          : new LocalAudioTrack(next)
      // By the streamer
      track.on(TrackEvent.Muted, () => {
        if (sent) turnOff()
      })
    }
    // After a lost connection, this waits until LiveKit has published it again
    if (!track.sender)
      await me.publishTrack(track, {
        source:
          kind === 'camera' ? Track.Source.Camera : Track.Source.Microphone,
      })
    await track.replaceTrack(next)
    await track.unmute()
  }

  stage.addEventListener('abort', turnOff)
  return {
    get isOn() {
      return session !== undefined
    },
    get outputs() {
      return outputs
    },
    get proceed() {
      return proceed
    },
    start,
    publish(participant) {
      me = participant
      return send()
    },
    toggle: () => (session ? turnOff() : turnOn()),
  }
}
