import type { LocalTrack, Room } from 'livekit-client'
import { toast } from 'sonner'
import type { Chosen, Devices } from '@/features/effects/devices'
import {
  isMissing,
  openDevices,
  openMicrophone,
} from '@/features/effects/devices'
import { readSettings } from '@/features/effects/storage'
import type { OwnDevices } from '@/features/realtime/own-device'
import { createOwnDevice } from '@/features/realtime/own-device'
import { explain } from '@/shared/lib/explain'
import { HttpError, http } from '@/shared/lib/http'
import type { Session } from './api'

export type LiveKit = typeof import('livekit-client')

/** The way of one person through a meeting: devices, connection and why it ended. */
export interface Visit {
  readonly step: 'preparing' | 'joining' | 'joined' | 'over'
  /** Why it is over: `left`, `replaced` by another tab, `banned`, or the code of the service. */
  readonly end: string
  /** Missing while a lost connection is made again. */
  readonly room?: Room
  /** Missing until it is read. */
  readonly session?: Session
  readonly devices: OwnDevices
  /** While the browser asks for both devices. */
  readonly isOpening: boolean
  readonly chosen: Chosen
  readonly isSharing: boolean
  /** Prepares for joining, with the devices that were on before. */
  open: () => void
  choose: (kind: keyof Chosen, id: string) => void
  join: () => Promise<void>
  /** Closes everything. Who is in the meeting leaves it. */
  leave: () => void
  share: () => Promise<void>
  stopSharing: () => void
  /** Reads the session now. */
  read: () => void
}

const READ_MS = 2000
const FIRST_PAUSE_MS = 1000
/** Joining is limited to 10 times in 60 s. */
const MAX_PAUSE_MS = 10_000

const SCREEN = {
  width: { max: 1920 },
  height: { max: 1080 },
  frameRate: { max: 30 },
}
/** Without the voices of the others, who would hear themselves. */
const SCREEN_SOUND = { restrictOwnAudio: true } as MediaTrackConstraints

const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms))

/** The code of an answer that asking again does not change. */
const refusal = (error: unknown) =>
  error instanceof HttpError && error.status < 500 && error.status !== 429
    ? error.code
    : ''

export function createVisit(
  livekit: LiveKit,
  meetingId: string,
  myId: string,
  onChange: () => void,
): Visit {
  const { DisconnectReason, Room, RoomEvent, Track } = livekit
  const path = `/meetings/${meetingId}`
  let step: Visit['step'] = 'preparing'
  let end = ''
  const chosen: Chosen = {}
  const wanted = { camera: true, microphone: true }
  let isOpening = false
  /** Ends when the devices close. */
  let opened = new AbortController()
  let devices = createDevices()
  /** From joining until leaving, also while the connection is lost. */
  let stay: AbortController | undefined
  let room: Room | undefined
  let session: Session | undefined
  let timer: ReturnType<typeof setTimeout> | undefined
  let reads = 0
  let screen: { tracks: MediaStreamTrack[]; isSent: boolean } | undefined

  function createDevices(): OwnDevices {
    const { signal } = opened
    const create = (kind: 'camera' | 'microphone') =>
      createOwnDevice(livekit, kind, signal, onChange, chosen[kind])
    return { camera: create('camera'), microphone: create('microphone') }
  }

  function open() {
    if (opened.signal.aborted) {
      opened = new AbortController()
      devices = createDevices()
    }
    step = 'preparing'
    end = ''
    if (wanted.camera && wanted.microphone) void openBoth()
    else if (wanted.camera) devices.camera.toggle()
    else if (wanted.microphone) devices.microphone.toggle()
    onChange()
  }

  /** Asks once for both devices. Nobody needs one. */
  async function openBoth() {
    const { signal } = opened
    const { camera, microphone } = devices
    const tell = (error: unknown) => {
      if (!signal.aborted) toast.error(explain(error))
    }
    isOpening = true
    const found: Devices = await openDevices('user', chosen).catch(
      async (error) => {
        const isRefused =
          error instanceof DOMException && error.name === 'NotAllowedError'
        const others: Partial<Devices> = isRefused
          ? {}
          : await openMicrophone(chosen.microphone)
        if (!isMissing(error) || !others.microphone) tell(error)
        else if (!signal.aborted) toast.warning('没有找到摄像头，别人看不到你')
        return { sound: readSettings().sound, ...others }
      },
    )
    if (signal.aborted) {
      found.camera?.stop()
      found.microphone?.stop()
      return
    }
    isOpening = false
    if (found.camera && !found.microphone)
      toast.warning('没有找到麦克风，别人听不到你的声音')
    // Each device has effects of its own
    const { sound } = found
    if (found.camera) camera.start({ camera: found.camera, sound }).catch(tell)
    if (found.microphone)
      microphone.start({ microphone: found.microphone, sound }).catch(tell)
    onChange()
  }

  function closeDevices() {
    if (!isOpening) {
      wanted.camera = devices.camera.isOn
      wanted.microphone = devices.microphone.isOn
    }
    isOpening = false
    opened.abort()
  }

  async function join() {
    const { signal } = (stay = new AbortController())
    step = 'joining'
    onChange()
    try {
      await connect(signal)
    } catch (error) {
      if (signal.aborted) return
      disconnect()
      // The service may count this person already
      if (!(error instanceof HttpError)) leaveService()
      step = 'preparing'
      onChange()
      throw error
    }
  }

  async function connect(signal: AbortSignal) {
    const { url, token } = await http<{ url: string; token: string }>(
      'POST',
      `${path}/stay`,
    )
    if (signal.aborted) {
      // Left before the service knew about joining
      if (!stay) leaveService()
      return
    }
    const next = new Room({
      adaptiveStream: true,
      dynacast: true,
      // The devices go on in the next connection
      stopLocalTrackOnUnpublish: false,
      disconnectOnPageLeave: false,
      ...(chosen.speaker && { audioOutput: { deviceId: chosen.speaker } }),
    })
    const close = () => void next.disconnect(false)
    signal.addEventListener('abort', close)
    // A reload returns to the same place, so the stay goes on
    window.addEventListener('pagehide', close, { signal })
    for (const event of [
      RoomEvent.TrackSubscribed,
      RoomEvent.TrackUnsubscribed,
      RoomEvent.TrackMuted,
      RoomEvent.TrackUnmuted,
      RoomEvent.LocalTrackPublished,
      RoomEvent.LocalTrackUnpublished,
      RoomEvent.ActiveSpeakersChanged,
      RoomEvent.AudioPlaybackStatusChanged,
      RoomEvent.SignalReconnecting,
      RoomEvent.Reconnecting,
    ] as const)
      next.on(event, onChange)
    for (const event of [
      RoomEvent.ParticipantConnected,
      RoomEvent.ParticipantDisconnected,
      RoomEvent.Reconnected,
    ] as const)
      next.on(event, () => {
        onChange()
        read()
      })
    await next.connect(url, token)
    if (signal.aborted) return
    // Not before, because a failure to connect emits it, too
    next.on(RoomEvent.Disconnected, (reason) => {
      if (room !== next) return
      if (reason === DisconnectReason.DUPLICATE_IDENTITY) finish('replaced')
      else lose(reason === DisconnectReason.PARTICIPANT_REMOVED)
    })
    room = next
    step = 'joined'
    onChange()
    read()
    void devices.camera.publish(next.localParticipant)
    void devices.microphone.publish(next.localParticipant)
    void sendScreen()
  }

  /** Joins again, as long as the service allows it. */
  function lose(isRemoved: boolean) {
    const former = room
    room = undefined
    clearTimeout(timer)
    void former?.disconnect(false)
    void devices.camera.publish(undefined)
    void devices.microphone.publish(undefined)
    if (screen) screen.isSent = false
    onChange()
    void rejoin(stay!.signal, isRemoved)
  }

  async function rejoin(signal: AbortSignal, isRemoved: boolean) {
    for (
      let pause = FIRST_PAUSE_MS;
      ;
      pause = Math.min(pause * 2, MAX_PAUSE_MS)
    ) {
      try {
        // Tells why, when the service ended the connection
        await http<Session>('GET', `${path}/session`).catch((error) => {
          if (refusal(error) !== 'not_in_meeting') throw error
        })
        if (!signal.aborted) await connect(signal)
        return
      } catch (error) {
        if (signal.aborted) return
        const code = refusal(error)
        if (code)
          return finish(isRemoved && code === 'signed_out' ? 'banned' : code)
      }
      await sleep(pause)
      if (signal.aborted) return
    }
  }

  function read() {
    clearTimeout(timer)
    const target = room
    if (!target) return
    const number = ++reads
    const isLatest = () => room === target && number === reads
    const sent = screen?.isSent ? screen : undefined
    http<Session>('GET', `${path}/session`)
      .then(
        (next) => {
          if (!isLatest()) return
          tellHost(next)
          session = next
          if (sent && sent === screen && next.screen_id !== myId) {
            stopSharing()
            toast.error('屏幕共享中断了')
          }
          onChange()
        },
        (error) => {
          if (!isLatest()) return
          const code = refusal(error)
          if (code === 'not_in_meeting') lose(false)
          // LiveKit tells whether that is a ban
          else if (code && code !== 'signed_out') finish(code)
        },
      )
      .finally(() => {
        if (isLatest()) timer = setTimeout(read, READ_MS)
      })
  }

  function tellHost({ host_id, people }: Session) {
    if (!session || session.host_id === host_id) return
    const name = people.find(({ id }) => id === host_id)?.name
    if (host_id === myId) toast.info('你现在是主持人')
    else if (name) toast.info(`${name} 现在是主持人`)
  }

  /** Closes the connection for good. The service knows, or is told by the caller. */
  function disconnect() {
    stopSharing()
    const current = stay
    stay = room = session = undefined
    clearTimeout(timer)
    current?.abort()
  }

  const leaveService = () => void http('DELETE', `${path}/stay`).catch(() => {})

  function finish(reason: string) {
    disconnect()
    closeDevices()
    step = 'over'
    end = reason
    onChange()
  }

  function leave() {
    if (step === 'over') return
    const isThere = stay !== undefined
    finish('left')
    if (isThere) leaveService()
  }

  async function share() {
    try {
      // First, because browsers allow it only right after a click
      const stream = await navigator.mediaDevices.getDisplayMedia({
        video: SCREEN,
        audio: SCREEN_SOUND,
      })
      const mine = { tracks: stream.getTracks(), isSent: false }
      // Left while the browser asked
      if (!stay || screen)
        return mine.tracks.forEach((track) => void track.stop())
      screen = mine
      for (const track of mine.tracks)
        if (track.kind === 'video') {
          track.contentHint = 'text'
          track.addEventListener('ended', () => {
            if (screen === mine) stopSharing()
          })
        }
      onChange()
    } catch (error) {
      toast.error(explain(error))
      return
    }
    await sendScreen()
  }

  /** Claims the only place for a screen before each publishing. */
  async function sendScreen() {
    const target = room
    const mine = screen
    if (!target || !mine) return
    const isCurrent = () => room === target && screen === mine
    try {
      await http('PUT', `${path}/screen`)
      for (const track of mine.tracks) {
        if (!isCurrent()) break
        const isPicture = track.kind === 'video'
        const local: LocalTrack = isPicture
          ? new livekit.LocalVideoTrack(track)
          : new livekit.LocalAudioTrack(track)
        await target.localParticipant.publishTrack(local, {
          source: isPicture
            ? Track.Source.ScreenShare
            : Track.Source.ScreenShareAudio,
        })
      }
      if (isCurrent()) mine.isSent = true
      // Stopped before the service knew about the claim
      else if (!screen) releaseScreen()
    } catch (error) {
      if (!isCurrent()) return
      stopSharing()
      toast.error((await whoShares(error)) ?? explain(error))
    }
  }

  async function whoShares(error: unknown) {
    if (refusal(error) !== 'screen_taken') return
    const now = await http<Session>('GET', `${path}/session`).catch(() => null)
    const person = now?.people.find(({ id }) => id === now.screen_id)
    return person && `${person.name} 正在共享屏幕，对方停止后你才能共享`
  }

  const releaseScreen = () =>
    void http('DELETE', `${path}/screen`).catch(() => {})

  function stopSharing() {
    if (!screen) return
    const { tracks } = screen
    screen = undefined
    for (const track of tracks) {
      track.stop()
      void room?.localParticipant.unpublishTrack(track, false)
    }
    releaseScreen()
    onChange()
  }

  return {
    get step() {
      return step
    },
    get end() {
      return end
    },
    get room() {
      return room
    },
    get session() {
      return session
    },
    get devices() {
      return devices
    },
    get isOpening() {
      return isOpening
    },
    chosen,
    get isSharing() {
      return screen !== undefined
    },
    open,
    choose(kind, id) {
      chosen[kind] = id
      if (kind === 'speaker')
        room?.switchActiveDevice('audiooutput', id).catch((error) => {
          toast.error(explain(error))
        })
      else devices[kind].choose(id)
      onChange()
    },
    join,
    leave,
    share,
    stopSharing,
    read,
  }
}
