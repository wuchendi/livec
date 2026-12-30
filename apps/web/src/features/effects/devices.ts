import type { SoundSettings } from './settings'
import { microphoneConstraints } from './sound'
import { readSettings } from './storage'

export type Facing = 'user' | 'environment'

export interface Devices {
  /** A shared screen has none. */
  camera?: MediaStreamTrack
  microphone?: MediaStreamTrack
  /** What the microphone was opened with. */
  sound: SoundSettings
}

const CAMERA = {
  width: { ideal: 1920 },
  height: { ideal: 1080 },
  frameRate: { ideal: 30 },
}

export const CAMERA_ENDED = '摄像头断开了，或者被其他程序占用'

/** Phones and tablets. They stop the camera in the background, and iPads call themselves Macs. */
export const isPhone = () =>
  /Android|iPhone|iPad|iPod/.test(navigator.userAgent) ||
  (navigator.platform === 'MacIntel' && navigator.maxTouchPoints > 1)

const isMissing = (error: unknown) =>
  error instanceof DOMException && error.name === 'NotFoundError'

/** Opens the camera, and the microphone if there is one. */
export async function openDevices(facing: Facing) {
  const { sound } = readSettings()
  const video = { ...CAMERA, facingMode: facing }
  // One request for both devices, so the browser asks once
  const stream = await navigator.mediaDevices
    .getUserMedia({ video, audio: microphoneConstraints(sound) })
    .catch((error) => {
      if (!isMissing(error)) throw error
      return navigator.mediaDevices.getUserMedia({ video })
    })
  return {
    camera: stream.getVideoTracks()[0]!,
    microphone: stream.getAudioTracks()[0],
    sound,
  } satisfies Devices
}

export async function openMicrophone(): Promise<Devices> {
  const { sound } = readSettings()
  const stream = await navigator.mediaDevices
    .getUserMedia({ audio: microphoneConstraints(sound) })
    .catch(() => null)
  return { microphone: stream?.getAudioTracks()[0], sound }
}

export async function openCamera(facingMode: ConstrainDOMString) {
  const stream = await navigator.mediaDevices.getUserMedia({
    video: { ...CAMERA, facingMode },
  })
  return stream.getVideoTracks()[0]!
}
