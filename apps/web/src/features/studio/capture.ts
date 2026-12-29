export type Source = 'camera' | 'screen'
export type Facing = 'user' | 'environment'

export interface Capture {
  /** What the audience gets: one picture and at most one sound. */
  stream: MediaStream
  source: Source
  /** What the audience misses. */
  notice?: string
  /** Closes all devices. */
  release: () => void
}

const CAMERA = {
  width: { ideal: 1920 },
  height: { ideal: 1080 },
  frameRate: { ideal: 30 },
}
/** Larger screens are scaled down, because the bitrate is too low for them. */
const SCREEN = {
  width: { max: 1920 },
  height: { max: 1080 },
  frameRate: { max: 30 },
}
const MICROPHONE = { audio: { echoCancellation: true } }

/** Phones and tablets. They stop the camera in the background, and iPads call themselves Macs. */
export const isPhone = () =>
  /Android|iPhone|iPad|iPod/.test(navigator.userAgent) ||
  (navigator.platform === 'MacIntel' && navigator.maxTouchPoints > 1)

const stop = (tracks: MediaStreamTrack[]) => {
  for (const track of tracks) track.stop()
}

const isMissing = (error: unknown) =>
  error instanceof DOMException && error.name === 'NotFoundError'

export async function captureCamera(facing: Facing): Promise<Capture> {
  const video = { ...CAMERA, facingMode: facing }
  // One request for both devices, so the browser asks once
  const stream = await navigator.mediaDevices
    .getUserMedia({ video, ...MICROPHONE })
    .catch((error) => {
      if (!isMissing(error)) throw error
      return navigator.mediaDevices.getUserMedia({ video })
    })
  return {
    stream,
    source: 'camera',
    notice: stream.getAudioTracks().length
      ? undefined
      : '没有找到麦克风，观众听不到声音。',
    release: () => stop(stream.getTracks()),
  }
}

export async function captureScreen(): Promise<Capture> {
  // First, because browsers allow it only right after a click
  const screen = await navigator.mediaDevices.getDisplayMedia({
    video: SCREEN,
    audio: true,
  })
  const microphone = await navigator.mediaDevices
    .getUserMedia(MICROPHONE)
    .catch(() => null)
  const sounds = [screen, microphone].flatMap((s) => s?.getAudioTracks() ?? [])
  const hasScreenSound = screen.getAudioTracks().length > 0
  const mix = sounds.length > 1 ? mixSounds(sounds) : undefined
  return {
    stream: new MediaStream([
      ...screen.getVideoTracks(),
      ...(mix?.tracks ?? sounds),
    ]),
    source: 'screen',
    notice: missingSound(hasScreenSound, microphone !== null),
    release: () => {
      stop([...screen.getTracks(), ...(microphone?.getTracks() ?? [])])
      mix?.close()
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
function mixSounds(sounds: MediaStreamTrack[]) {
  const context = new AudioContext()
  const output = context.createMediaStreamDestination()
  for (const sound of sounds)
    context.createMediaStreamSource(new MediaStream([sound])).connect(output)
  return {
    tracks: output.stream.getAudioTracks(),
    close: () => void context.close(),
  }
}

/**
 * Changes the picture of the stream to the other camera and tells which one it shows now: still the
 * old one when the other does not open. Rejects when neither opens.
 */
export async function switchCamera(
  stream: MediaStream,
  facing: Facing,
): Promise<Facing> {
  // Phones often allow only one open camera
  for (const track of stream.getVideoTracks()) {
    track.stop()
    stream.removeTrack(track)
  }
  const open = async (facingMode: ConstrainDOMString) => {
    const next = await navigator.mediaDevices.getUserMedia({
      video: { ...CAMERA, facingMode },
    })
    for (const track of next.getVideoTracks()) stream.addTrack(track)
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
