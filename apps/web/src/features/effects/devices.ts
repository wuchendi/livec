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

/** Ids of devices, where the user chose one. */
export interface Chosen {
  camera?: string
  microphone?: string
  speaker?: string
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

export const isMissing = (error: unknown) =>
  error instanceof DOMException && error.name === 'NotFoundError'

/** A chosen camera, or one that faces this way. Another one opens where it is missing. */
const cameraConstraints = (
  facingMode: ConstrainDOMString,
  deviceId?: string,
) => ({ ...CAMERA, ...(deviceId ? { deviceId } : { facingMode }) })

/** Opens the camera, and the microphone if there is one. */
export async function openDevices(facing: Facing, chosen: Chosen = {}) {
  const { sound } = readSettings()
  const video = cameraConstraints(facing, chosen.camera)
  // One request for both devices, so the browser asks once
  const stream = await navigator.mediaDevices
    .getUserMedia({ video, audio: soundConstraints(sound, chosen.microphone) })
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

/** Of a chosen microphone, or the usual one. */
export const soundConstraints = (sound: SoundSettings, deviceId?: string) => ({
  ...microphoneConstraints(sound),
  ...(deviceId && { deviceId }),
})

export async function openMicrophone(deviceId?: string): Promise<Devices> {
  const { sound } = readSettings()
  const stream = await navigator.mediaDevices
    .getUserMedia({ audio: soundConstraints(sound, deviceId) })
    .catch(() => null)
  return { microphone: stream?.getAudioTracks()[0], sound }
}

export async function openCamera(
  facingMode: ConstrainDOMString,
  deviceId?: string,
) {
  const stream = await navigator.mediaDevices.getUserMedia({
    video: cameraConstraints(facingMode, deviceId),
  })
  return stream.getVideoTracks()[0]!
}
