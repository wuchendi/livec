import type {
  LocalAudioTrack,
  LocalParticipant,
  LocalVideoTrack,
} from 'livekit-client'
import { toast } from 'sonner'
import type { Devices } from '@/features/effects/devices'
import {
  CAMERA_ENDED,
  openCamera,
  soundConstraints,
} from '@/features/effects/devices'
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
  /** Of the open device, or the chosen one; missing before. */
  readonly deviceId?: string
  /** Set while the person has to agree to show the room. */
  readonly proceed?: () => void
  /** Opens the device, or takes an open one. */
  start: (devices?: Devices) => Promise<void>
  /** Sends the outputs from now on, or to nobody. What cannot be sent is turned off, and the person is told. */
  publish: (me: LocalParticipant | undefined) => Promise<void>
  toggle: () => void
  /** Uses this device from now on, or another one while it is not there. */
  choose: (deviceId: string) => void
}

export interface OwnDevices {
  camera: OwnDevice
  microphone: OwnDevice
}

/** Enough for a place beside others. */
const SIZE = {
  width: { ideal: 1280 },
  height: { ideal: 720 },
  frameRate: { ideal: 30 },
}

async function open(kind: Kind, deviceId?: string): Promise<Devices> {
  const { sound } = readSettings()
  if (kind === 'camera')
    return { camera: await openCamera('user', deviceId), sound }
  const stream = await navigator.mediaDevices.getUserMedia({
    audio: soundConstraints(sound, deviceId),
  })
  return { microphone: stream.getAudioTracks()[0], sound }
}

/** It is turned off for good when the signal aborts. */
export function createOwnDevice(
  livekit: typeof import('livekit-client'),
  kind: Kind,
  stage: AbortSignal,
  onChange: () => void,
  chosenId?: string,
): OwnDevice {
  const { LocalAudioTrack, LocalVideoTrack, Track, TrackEvent } = livekit
  let session: AbortController | undefined
  let outputs: Outputs | undefined
  let proceed: (() => void) | undefined
  let me: LocalParticipant | undefined
  /** Belongs to this module, so LiveKit never opens a device itself, which would show the room. */
  let track: LocalAudioTrack | LocalVideoTrack | undefined
  let sent: MediaStreamTrack | undefined
  /** Who sends at the moment. */
  let sender: LocalParticipant | undefined
  let openedId: string | undefined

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
      const opened = devices ?? (await open(kind, chosenId))
      const device = opened[kind]!
      // Turned off while the browser opened it
      if (signal.aborted) return device.stop()
      openedId = device.getSettings().deviceId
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
    const to = me
    if (!to || sender === to || stage.aborted) return
    sender = to
    try {
      let next: MediaStreamTrack | undefined
      do {
        next = output()
        await put(next, to)
      } while (next !== output() && me === to && !stage.aborted)
      if (sender === to) sender = undefined
    } catch (error) {
      if (sender === to) sender = undefined
      // A connection that is given up is no failure of the device
      if (me !== to) return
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
      const created = (track =
        kind === 'camera'
          ? new LocalVideoTrack(next)
          : new LocalAudioTrack(next))
      // By the streamer or the host
      created.on(TrackEvent.Muted, () => {
        if (sent && created === track) turnOff()
      })
    }
    const own = track
    // After a lost connection, this waits until LiveKit has published it again
    if (!own.sender)
      await me.publishTrack(own, {
        source:
          kind === 'camera' ? Track.Source.Camera : Track.Source.Microphone,
      })
    await own.replaceTrack(next)
    await own.unmute()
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
    get deviceId() {
      return openedId ?? chosenId
    },
    start,
    publish(participant) {
      // A track belongs to one connection
      if (participant !== me) track = sent = undefined
      me = participant
      return send()
    },
    toggle: () => (session ? turnOff() : turnOn()),
    choose(id) {
      chosenId = id
      openedId = undefined
      if (session) {
        turnOff()
        turnOn()
      }
      onChange()
    },
  }
}
